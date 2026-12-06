//! Integration adapter for Mister Download Manager (https://github.com/anefzaoui/misterdownloadmanager).
//!
//! Supports two complementary integration modes documented in MDM's `docs/command-line.md`:
//! 1. **Headless CLI mode** (`misterdownloadmanager-cli --json get` / `resume`):
//!    Works without the MDM GUI running, streams real-time NDJSON progress every 500ms
//!    (`downloaded`, `size`, `speed`, `connections`, `segments`), verifies `--checksum`,
//!    and writes directly into Scoop's `cache\` directory.
//! 2. **Running App Automation IPC** (`%APPDATA%\misterdownloadmanager\ipc.json`):
//!    Connects over `127.0.0.1:<port>` with the session `token`, submits silent downloads
//!    with idempotent `id`s, queries live status, and pauses/resumes/removes tasks.

use scoop_view_logic::MdmEnvironmentStatus;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MdmError {
    #[error("misterdownloadmanager-cli not found")]
    CliNotFound,
    #[error("misterdownloadmanager ipc.json not found or app not running")]
    IpcNotAvailable,
    #[error("MDM IPC denied authentication token")]
    IpcDenied,
    #[error("MDM automation API is turned off (run `misterdownloadmanager-cli api on`)")]
    ApiOff,
    #[error("MDM reported error: {0}")]
    RemoteError(String),
    #[error("download cancelled by user")]
    Cancelled,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Default)]
pub struct MdmCliOptions {
    pub connections: u16,
    pub checksum: Option<String>,
    pub proxy: Option<String>,
    pub dns: Option<String>,
    pub adapter: Option<String>,
    pub user_agent: Option<String>,
}

/// NDJSON events emitted by `misterdownloadmanager-cli --json get` / `resume`.
#[derive(Debug, Clone, PartialEq)]
pub enum MdmCliEvent {
    Through {
        service: String,
    },
    Progress {
        downloaded: u64,
        size: Option<u64>,
        speed: u64,
        connections: u16,
        segments: u16,
    },
    Done {
        path: String,
        size: u64,
        seconds: f64,
        warning: Option<String>,
    },
    Paused {
        state: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Deserialize)]
struct RawCliLine {
    event: Option<String>,
    service: Option<String>,
    downloaded: Option<u64>,
    size: Option<u64>,
    speed: Option<u64>,
    connections: Option<u16>,
    segments: Option<u16>,
    path: Option<String>,
    seconds: Option<f64>,
    warning: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub fn parse_mdm_json_line(line: &str) -> Option<MdmCliEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let raw: RawCliLine = serde_json::from_str(trimmed).ok()?;
    if let Some(err) = raw.error {
        return Some(MdmCliEvent::Error { message: err });
    }
    match raw.event.as_deref()? {
        "through" => Some(MdmCliEvent::Through {
            service: raw.service.unwrap_or_default(),
        }),
        "progress" => Some(MdmCliEvent::Progress {
            downloaded: raw.downloaded.unwrap_or(0),
            size: raw.size,
            speed: raw.speed.unwrap_or(0),
            connections: raw.connections.unwrap_or(1),
            segments: raw.segments.unwrap_or(1),
        }),
        "done" => Some(MdmCliEvent::Done {
            path: raw.path.unwrap_or_default(),
            size: raw.size.unwrap_or(0),
            seconds: raw.seconds.unwrap_or(0.0),
            warning: raw.warning,
        }),
        "paused" => Some(MdmCliEvent::Paused {
            state: raw.state.unwrap_or_default(),
        }),
        _ => None,
    }
}

/// Detects local `misterdownloadmanager-cli` binary and running MDM IPC endpoint.
pub fn detect_mdm(cli_override: Option<&str>) -> MdmEnvironmentStatus {
    let cli_path = find_mdm_cli(cli_override);
    let cli_version = cli_path.as_deref().and_then(probe_cli_version);
    let ipc_endpoint = find_ipc_endpoint();
    let ipc_available = ipc_endpoint
        .as_ref()
        .map(|ep| TcpStream::connect_timeout(
            &format!("127.0.0.1:{}", ep.port).parse().unwrap(),
            Duration::from_millis(250),
        ).is_ok())
        .unwrap_or(false);

    MdmEnvironmentStatus {
        cli_path: cli_path.map(|p| p.to_string_lossy().into_owned()),
        cli_version,
        ipc_available,
        ipc_port: ipc_endpoint.map(|ep| ep.port),
    }
}

pub fn find_mdm_cli(cli_override: Option<&str>) -> Option<PathBuf> {
    if let Some(custom) = cli_override.filter(|s| !s.trim().is_empty()) {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = if cfg!(windows) {
        "misterdownloadmanager-cli.exe"
    } else {
        "misterdownloadmanager-cli"
    };

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    // Standard Windows install & Scoop shim locations.
    let mut candidates = Vec::new();
    if let Some(local_app) = env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_app);
        candidates.push(base.join("Programs").join("Mister Download Manager").join(bin_name));
        candidates.push(base.join("Mister Download Manager").join(bin_name));
    }
    if let Some(pf) = env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("Mister Download Manager").join(bin_name));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("scoop").join("shims").join(bin_name));
    }

    candidates.into_iter().find(|p| p.is_file())
}

fn probe_cli_version(cli_path: &Path) -> Option<String> {
    let output = Command::new(cli_path)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

/// Runs `misterdownloadmanager-cli --json get <url> -o <target_path>` and streams NDJSON events.
pub fn run_mdm_cli_download<F>(
    cli_path: &Path,
    url: &str,
    target_path: &Path,
    opts: &MdmCliOptions,
    cancel_flag: &Arc<AtomicBool>,
    mut on_event: F,
) -> Result<MdmCliEvent, MdmError>
where
    F: FnMut(MdmCliEvent),
{
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut cmd = Command::new(cli_path);
    cmd.arg("--json")
        .arg("get")
        .arg(url)
        .arg("-o")
        .arg(target_path)
        .arg("-c")
        .arg(opts.connections.clamp(1, 128).to_string());

    if let Some(checksum) = opts.checksum.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--checksum").arg(checksum);
    }
    if let Some(proxy) = opts.proxy.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--proxy").arg(proxy);
    }
    if let Some(dns) = opts.dns.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--dns").arg(dns);
    }
    if let Some(adapter) = opts.adapter.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--adapter").arg(adapter);
    }
    if let Some(ua) = opts.user_agent.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--user-agent").arg(ua);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    run_streaming_mdm_command(cmd, cancel_flag, &mut on_event)
}

/// Resumes a paused MDM download from its `.mdm.json` state file.
pub fn run_mdm_cli_resume<F>(
    cli_path: &Path,
    state_file: &Path,
    opts: &MdmCliOptions,
    cancel_flag: &Arc<AtomicBool>,
    mut on_event: F,
) -> Result<MdmCliEvent, MdmError>
where
    F: FnMut(MdmCliEvent),
{
    let mut cmd = Command::new(cli_path);
    cmd.arg("--json")
        .arg("resume")
        .arg(state_file)
        .arg("-c")
        .arg(opts.connections.clamp(1, 128).to_string());

    if let Some(checksum) = opts.checksum.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--checksum").arg(checksum);
    }
    if let Some(proxy) = opts.proxy.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--proxy").arg(proxy);
    }
    if let Some(dns) = opts.dns.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--dns").arg(dns);
    }
    if let Some(adapter) = opts.adapter.as_deref().filter(|s| !s.is_empty()) {
        cmd.arg("--adapter").arg(adapter);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    run_streaming_mdm_command(cmd, cancel_flag, &mut on_event)
}

fn run_streaming_mdm_command<F>(
    mut cmd: Command,
    cancel_flag: &Arc<AtomicBool>,
    on_event: &mut F,
) -> Result<MdmCliEvent, MdmError>
where
    F: FnMut(MdmCliEvent),
{
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdout = child.stdout.take().ok_or_else(|| {
        MdmError::RemoteError("failed to capture misterdownloadmanager-cli stdout".to_owned())
    })?;
    let reader = BufReader::new(stdout);

    let mut terminal_event: Option<MdmCliEvent> = None;

    for line_res in reader.lines() {
        if cancel_flag.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(MdmError::Cancelled);
        }
        let line = line_res?;
        if let Some(ev) = parse_mdm_json_line(&line) {
            match &ev {
                MdmCliEvent::Done { .. } | MdmCliEvent::Paused { .. } => {
                    terminal_event = Some(ev.clone());
                }
                MdmCliEvent::Error { message } => {
                    let msg = message.clone();
                    on_event(ev);
                    let _ = child.wait();
                    return Err(MdmError::RemoteError(msg));
                }
                _ => {}
            }
            on_event(ev);
        }
    }

    let status = child.wait()?;
    if let Some(ev) = terminal_event {
        return Ok(ev);
    }
    if status.success() {
        Ok(MdmCliEvent::Done {
            path: String::new(),
            size: 0,
            seconds: 0.0,
            warning: None,
        })
    } else {
        Err(MdmError::RemoteError(format!(
            "misterdownloadmanager-cli exited with status {status}"
        )))
    }
}

// ---------------------------------------------------------------------------
// Running MDM GUI Automation IPC (`ipc.json` over 127.0.0.1 TCP)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MdmIpcEndpoint {
    pub port: u16,
    pub token: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MdmIpcDownload {
    pub id: u64,
    pub file: String,
    pub url: String,
    pub path: Option<String>,
    pub status: String,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub speed: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MdmIpcListResponse {
    pub downloads: Vec<MdmIpcDownload>,
    pub speed: u64,
    pub free: Option<u64>,
}

pub fn find_ipc_endpoint() -> Option<MdmIpcEndpoint> {
    let mut paths = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA") {
        paths.push(PathBuf::from(appdata).join("misterdownloadmanager").join("ipc.json"));
    }
    if let Some(data_dir) = dirs::data_dir() {
        paths.push(data_dir.join("misterdownloadmanager").join("ipc.json"));
    }
    for path in paths {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(ep) = serde_json::from_str::<MdmIpcEndpoint>(&text) {
                return Some(ep);
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct MdmIpcClient {
    endpoint: MdmIpcEndpoint,
}

impl MdmIpcClient {
    pub fn discover() -> Result<Self, MdmError> {
        let endpoint = find_ipc_endpoint().ok_or(MdmError::IpcNotAvailable)?;
        Ok(Self { endpoint })
    }

    pub fn new(endpoint: MdmIpcEndpoint) -> Self {
        Self { endpoint }
    }

    fn send_line(&self, payload: &serde_json::Value) -> Result<String, MdmError> {
        let addr = format!("127.0.0.1:{}", self.endpoint.port);
        let mut stream = TcpStream::connect_timeout(
            &addr.parse().expect("valid loopback addr"),
            Duration::from_secs(3),
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;

        let serialized = serde_json::to_string(payload)?;
        stream.write_all(serialized.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut reply = String::new();
        reader.read_line(&mut reply)?;
        let trimmed = reply.trim().to_owned();
        if trimmed == "denied" {
            return Err(MdmError::IpcDenied);
        }
        if trimmed.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&trimmed) {
                if v.get("code").and_then(|c| c.as_str()) == Some("api-off") {
                    return Err(MdmError::ApiOff);
                }
                if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
                    return Err(MdmError::RemoteError(err.to_owned()));
                }
            }
        }
        Ok(trimmed)
    }

    /// Adds a silent download to the running MDM GUI (works even when the automation API is off).
    pub fn add_download(
        &self,
        url: &str,
        dir: &Path,
        file_name: &str,
        idempotency_id: Option<&str>,
    ) -> Result<(), MdmError> {
        let mut obj = serde_json::json!({
            "token": self.endpoint.token,
            "url": url,
            "dir": dir.to_string_lossy(),
            "name": file_name,
            "silent": true
        });
        if let Some(id) = idempotency_id {
            obj["id"] = serde_json::Value::String(id.to_owned());
        }
        let reply = self.send_line(&obj)?;
        if reply == "ok" {
            Ok(())
        } else {
            Err(MdmError::RemoteError(format!("unexpected IPC reply: {reply}")))
        }
    }

    pub fn list_downloads(&self) -> Result<MdmIpcListResponse, MdmError> {
        let payload = serde_json::json!({
            "token": self.endpoint.token,
            "query": "list"
        });
        let reply = self.send_line(&payload)?;
        Ok(serde_json::from_str(&reply)?)
    }

    pub fn control_downloads(&self, action: &str, ids: &[u64]) -> Result<(), MdmError> {
        let payload = serde_json::json!({
            "token": self.endpoint.token,
            "action": action,
            "ids": ids
        });
        let _ = self.send_line(&payload)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn parses_mdm_cli_ndjson_events() {
        let prog = parse_mdm_json_line(
            r#"{"event":"progress","downloaded":4194304,"size":1073741824,"speed":52428800,"connections":16,"segments":16}"#,
        )
        .unwrap();
        assert_eq!(
            prog,
            MdmCliEvent::Progress {
                downloaded: 4_194_304,
                size: Some(1_073_741_824),
                speed: 52_428_800,
                connections: 16,
                segments: 16,
            }
        );

        let done = parse_mdm_json_line(
            r#"{"event":"done","path":"C:\\Users\\Yalla\\scoop\\cache\\rg.zip","size":2048,"seconds":0.4}"#,
        )
        .unwrap();
        assert!(matches!(done, MdmCliEvent::Done { size: 2048, .. }));

        let err = parse_mdm_json_line(r#"{"error":"checksum mismatch"}"#).unwrap();
        assert_eq!(
            err,
            MdmCliEvent::Error {
                message: "checksum mismatch".to_owned()
            }
        );
    }

    #[test]
    fn ipc_client_talks_to_local_tcp_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let handle = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(req["token"], "secret-token");
                if req.get("url").is_some() {
                    stream.write_all(b"ok\n").unwrap();
                } else if req.get("query") == Some(&serde_json::json!("list")) {
                    stream
                        .write_all(
                            br#"{"downloads":[{"id":7,"file":"argus.zip","url":"https://example.com/argus.zip","status":"Downloading","size":1000,"downloaded":500,"speed":250}],"speed":250,"free":99999}"#,
                        )
                        .unwrap();
                    stream.write_all(b"\n").unwrap();
                }
            }
        });

        let client = MdmIpcClient::new(MdmIpcEndpoint {
            port,
            token: "secret-token".to_owned(),
        });
        client
            .add_download(
                "https://example.com/argus.zip",
                Path::new("C:\\scoop\\cache"),
                "argus#0.7.0#https_example.com_argus.zip",
                Some("scoop-pilot-1"),
            )
            .unwrap();
        let list = client.list_downloads().unwrap();
        assert_eq!(list.downloads.len(), 1);
        assert_eq!(list.downloads[0].id, 7);
        assert_eq!(list.speed, 250);
        handle.join().unwrap();
    }
}
