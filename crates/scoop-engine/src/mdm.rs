use crate::{Environment, Package, Settings, cache, process, settings::Mode, web_address};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};
use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

impl Endpoint {
    fn discover(env: &Environment) -> Option<Self> {
        Self::for_profile(env, std::env::var_os("MDM_DATA_DIR").map(PathBuf::from))
    }

    fn for_profile(env: &Environment, profile: Option<PathBuf>) -> Option<Self> {
        // An explicitly selected MDM profile must never fall back to a
        // different running instance. Portable builds keep data beside the
        // executable, while Scoop's shims live outside of that directory.
        if let Some(dir) = profile {
            return Self::from_dir(dir);
        }
        [
            env.mdm
                .as_ref()
                .and_then(|p| p.parent())
                .filter(|p| !p.ends_with("shims"))
                .map(|p| p.join("data")),
            Some(env.root.join("apps/misterdownloadmanager/current/data")),
            Some(env.global.join("apps/misterdownloadmanager/current/data")),
            dirs::data_dir().map(|p| p.join("misterdownloadmanager")),
        ]
        .into_iter()
        .flatten()
        .find_map(Self::from_dir)
    }

    fn from_dir(dir: PathBuf) -> Option<Self> {
        if !dir.is_absolute() {
            return None;
        }
        let endpoint: Self =
            serde_json::from_value(crate::read_json(&dir.join("ipc.json")).ok()?).ok()?;
        if endpoint.token.is_empty() || endpoint.port == 0 {
            return None;
        }
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
        TcpStream::connect_timeout(&address, Duration::from_millis(150)).ok()?;
        Some(endpoint)
    }

    fn request(&self, mut body: Value) -> Result<Value, String> {
        body["token"] = json!(self.token);
        // Only handovers with a unique id support retry after a lost reply.
        // Never replay an unacknowledged query or pause.
        let mut reply = self.exchange(&body)?;
        if reply.is_empty() && body["id"].is_string() {
            reply = self.exchange(&body)?;
        }
        match reply.trim() {
            "ok" => Ok(Value::Null),
            "denied" => Err("MDM rejected the local session".into()),
            "busy" => Err("MDM is busy".into()),
            "" => Err("MDM did not acknowledge the request".into()),
            _ => {
                let answer: Value =
                    serde_json::from_str(&reply).map_err(|_| "Invalid MDM reply".to_string())?;
                if let Some(error) = answer["error"].as_str() {
                    return Err(format!("MDM: {error}"));
                }
                Ok(answer)
            }
        }
    }

    fn exchange(&self, body: &Value) -> Result<String, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(500))
            .map_err(|e| e.to_string())?;
        let timeout = Some(Duration::from_secs(3));
        stream
            .set_read_timeout(timeout)
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(timeout)
            .map_err(|e| e.to_string())?;
        writeln!(stream, "{body}").map_err(|e| e.to_string())?;
        let mut reply = String::new();
        match BufReader::new(stream.take(8 * 1024 * 1024)).read_line(&mut reply) {
            Ok(_) => Ok(reply),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                Ok(String::new())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

pub(crate) fn ipc_available(env: &Environment) -> bool {
    Endpoint::discover(env).is_some()
}

#[derive(Clone, Default, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: Option<u64>,
    pub connections: Option<u64>,
}

impl Progress {
    fn parse(value: &Value) -> Self {
        Self {
            downloaded: value["downloaded"].as_u64().unwrap_or_default(),
            total: value["size"].as_u64(),
            speed: value["speed"]
                .as_f64()
                .filter(|speed| *speed >= 0.0)
                .map(|speed| speed as u64),
            connections: value["connections"].as_u64(),
        }
    }
}

pub(crate) enum Event {
    Log(String),
    Started {
        file: String,
        transport: &'static str,
        via_proxy: bool,
    },
    Transfer(Progress),
    Verifying(Option<u64>),
    Finished(bool),
    Executing,
}

fn checksum(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_lowercase();
    let (algorithm, hash) = value.split_once(':').unwrap_or(("sha256", &value));
    let len = match algorithm {
        "sha256" => 64,
        "sha512" => 128,
        "sha1" => 40,
        "md5" => 32,
        _ => return None,
    };
    (hash.len() == len && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("{algorithm}:{hash}"))
}

fn digest<D: Digest + Default>(path: &Path, stop: &AtomicBool) -> Result<String, String> {
    let mut reader = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut digest = D::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        process::checked(stop)?;
        let size = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if size == 0 {
            break;
        }
        digest.update(&buf[..size]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub(crate) fn verify(path: &Path, checksum: &str, stop: &AtomicBool) -> Result<(), String> {
    let (algorithm, expected) = checksum.split_once(':').ok_or("Missing checksum")?;
    if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return Err("Download output missing".into());
    }
    let actual = match algorithm {
        "sha256" => digest::<Sha256>(path, stop)?,
        "sha512" => digest::<Sha512>(path, stop)?,
        "sha1" => digest::<sha1::Sha1>(path, stop)?,
        "md5" => digest::<md5::Md5>(path, stop)?,
        _ => return Err("Unsupported checksum".into()),
    };
    if actual == expected {
        Ok(())
    } else {
        Err(format!("Checksum mismatch ({algorithm})"))
    }
}

struct Transfer<'a> {
    url: &'a str,
    file: &'a Path,
    checksum: &'a str,
    stop: &'a AtomicBool,
}

impl Transfer<'_> {
    fn cli(
        &self,
        cli: &Path,
        settings: &Settings,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        settings.validate_network()?;
        let mut cmd = Command::new(cli);
        cmd.args(["--json", "get", self.url, "-o"])
            .arg(self.file)
            .args([
                "-c",
                &settings.connections.clamp(1, 128).to_string(),
                "--checksum",
                self.checksum,
            ]);
        for (option, value) in [
            ("--proxy", &settings.proxy),
            ("--dns", &settings.dns),
            ("--adapter", &settings.adapter),
        ] {
            if let Some(value) = value {
                cmd.arg(option).arg(value);
            }
        }
        let mut error = None;
        let result = process::run(cmd, self.stop, |line, _| {
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                emit(Event::Log(line.into()));
                return;
            };
            match record["event"].as_str() {
                Some("progress") => emit(Event::Transfer(Progress::parse(&record))),
                Some("paused") => error = Some("MDM download paused".into()),
                Some("done") => {
                    if let Some(size) = record["size"].as_u64() {
                        emit(Event::Transfer(Progress {
                            downloaded: size,
                            total: Some(size),
                            ..Progress::default()
                        }));
                    }
                }
                _ => {
                    if let Some(message) = record["error"]
                        .as_str()
                        .or_else(|| record["message"].as_str())
                    {
                        error = Some(message.into());
                    }
                }
            }
        });
        if let Some(error) = error {
            Err(error)
        } else {
            result
        }
    }

    fn ipc(&self, endpoint: &Endpoint, emit: &mut dyn FnMut(Event)) -> Result<(), String> {
        // Ensure progress is observable before adding anything. Never enable
        // another application's automation API on the user's behalf.
        let list = endpoint.request(json!({"query":"list"}))?;
        if !list["downloads"].is_array() {
            return Err("MDM automation API unavailable".into());
        }
        let name = self
            .file
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid MDM file name")?;
        // Each prefetch owns a randomly named staging directory. Derive
        // the handover id from it without disclosing any path in the id.
        // MDM 0.6.1 treats a checksum-bearing add as a query (no duplicate
        // suppression). Send a plain handover and verify the staged file in
        // prefetch before it can enter Scoop's cache.
        let handover = format!(
            "{:x}",
            Sha256::digest(self.file.as_os_str().as_encoded_bytes())
        );
        let reply = endpoint.request(json!({
            "id": handover,
            "url": self.url, "dir": self.file.parent(), "name": name, "silent":true
        }))?;
        let mut id = reply["id"].as_u64();
        let start = Instant::now();
        let result = loop {
            if let Err(err) = process::checked(self.stop) {
                break Err(err);
            }
            if start.elapsed() > Duration::from_secs(6 * 60 * 60) {
                break Err("MDM timeout".into());
            }
            let list = match endpoint.request(json!({"query":"list"})) {
                Ok(list) => list,
                Err(err) => break Err(err),
            };
            let item = list["downloads"].as_array().and_then(|items| {
                items.iter().find(|item| {
                    if let Some(id) = id {
                        return item["id"].as_u64() == Some(id);
                    }
                    item["path"]
                        .as_str()
                        .is_some_and(|p| Path::new(p) == self.file)
                })
            });
            if let Some(item) = item {
                id = item["id"].as_u64();
                emit(Event::Transfer(Progress::parse(item)));
                match item["status"].as_str() {
                    Some("Complete") => break Ok(()),
                    Some("Stopped" | "Error") => {
                        break Err(item["error"].as_str().unwrap_or("MDM stopped").into());
                    }
                    _ => {}
                }
            } else if start.elapsed() > Duration::from_secs(15) {
                break Err("MDM did not report the requested path. Use the desktop app for IPC or switch to CLI.".into());
            }
            thread::sleep(Duration::from_millis(500));
        };
        if result.is_err()
            && let Some(id) = id
        {
            let _ = endpoint.request(json!({"action":"pause","ids":[id]}));
        }
        result
    }
}

/// Both CLI-backed and manifest-backed providers use the same download policy.
/// Forced MDM must report an unavailable downloader instead of silently falling back.
pub(crate) fn enabled(env: &Environment, settings: &Settings) -> bool {
    match settings.backend {
        crate::Backend::Native => false,
        crate::Backend::Mdm => true,
        crate::Backend::Auto => match settings.mode {
            Mode::Cli => env.mdm.is_some(),
            Mode::Ipc => env.ipc,
        },
    }
}

/// An attempt owns its staging directory. Retrying a rejected mirror must
/// never resume the previous bytes, even for the same nominal filename.
pub(crate) struct Source<'a> {
    pub url: &'a str,
    pub mirror: Option<&'a str>,
}

impl Source<'_> {
    // Never put the URL, query parameters or a local directory in the chart.
    fn filename(&self, target: &Path) -> String {
        web_address(self.url)
            .and_then(|url| {
                url.path_segments()?
                    .next_back()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| {
                target
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .chars()
            .take(255)
            .collect()
    }
}

pub(crate) fn fetch_verified(
    env: &Environment,
    settings: &Settings,
    source: Source<'_>,
    target: &Path,
    checksum: &str,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<(), String> {
    process::checked(stop)?;
    let parent = target.parent().ok_or("Missing download directory")?;
    let temp = tempfile::Builder::new()
        .prefix(".pilot-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let file = temp
        .path()
        .join(target.file_name().ok_or("Missing cache name")?);
    let url = source.mirror.unwrap_or(source.url);
    let transfer = Transfer {
        url,
        file: &file,
        checksum,
        stop,
    };
    let mdm = enabled(env, settings);
    let transport = match (mdm, settings.mode) {
        (false, _) => "curl",
        (true, Mode::Cli) => "MDM CLI",
        (true, Mode::Ipc) => "MDM IPC",
    };
    emit(Event::Log(format!("Downloader · {transport}")));
    emit(Event::Started {
        file: source.filename(target),
        transport,
        via_proxy: source.mirror.is_some(),
    });
    let result = (|| {
        if !mdm {
            crate::ghproxy::download(url, &file, stop, emit)?;
        } else {
            match settings.mode {
                Mode::Cli => transfer.cli(
                    env.mdm.as_deref().ok_or("MDM CLI unavailable")?,
                    settings,
                    emit,
                )?,
                Mode::Ipc => {
                    transfer.ipc(&Endpoint::discover(env).ok_or("MDM IPC unavailable")?, emit)?
                }
            }
        }
        emit(Event::Verifying(fs::metadata(&file).ok().map(|m| m.len())));
        verify(&file, checksum, stop)?;
        process::checked(stop)?;
        if target.exists() {
            verify(target, checksum, stop)?;
        } else {
            fs::rename(&file, target).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    emit(Event::Finished(result.is_ok()));
    result
}

pub(crate) fn prefetch(
    env: &Environment,
    settings: &Settings,
    package: &Package,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<(), String> {
    use crate::{Backend, ghproxy};
    if package.downloads.is_empty() || package.latest.as_deref() == Some("nightly") {
        return Err("No static, checksummed downloads".into());
    }
    let version = package.latest.as_deref().ok_or("Missing version")?;
    fs::create_dir_all(&env.cache).map_err(|e| e.to_string())?;
    let mdm = enabled(env, settings);
    let mut native_needed = false;
    for (index, (raw, hash)) in package.downloads.iter().enumerate() {
        process::checked(stop)?;
        let Some(checksum) = checksum(hash) else {
            if settings.backend == Backend::Mdm {
                return Err("Unsupported or missing checksum".into());
            }
            native_needed = true;
            continue;
        };
        let mirror = ghproxy::mirror(settings, raw, &checksum);
        if mirror.is_none() && !mdm {
            native_needed = true;
            continue;
        }
        // Scoop derives the cache key from the entire original URL, including
        // any #/rename.ext fragment. Only the network request uses the mirror.
        let target = cache::destination(&env.cache, &package.name, version, raw)?;
        if target.exists() {
            verify(&target, &checksum, stop)?;
            emit(Event::Log(format!("Verified cache · {}", target.display())));
            continue;
        }
        let url = raw.split('#').next().ok_or("Missing URL")?;
        web_address(url).ok_or("Unsupported download URL")?;
        let label = format!(
            "{}/{} · {}",
            index + 1,
            package.downloads.len(),
            package.name
        );
        if let Some(proxy) = mirror {
            emit(Event::Log(format!(
                "GHProxy · {} · {label}",
                ghproxy::origin(&proxy)
            )));
            match fetch_verified(
                env,
                settings,
                Source {
                    url,
                    mirror: Some(&proxy),
                },
                &target,
                &checksum,
                stop,
                emit,
            ) {
                Ok(()) => {
                    emit(Event::Log("GHProxy · checksum verified".into()));
                    continue;
                }
                Err(err) => {
                    process::checked(stop)?;
                    emit(Event::Log(format!(
                        "GHProxy → {} · {err}",
                        if mdm { "MDM" } else { "Scoop" }
                    )));
                }
            }
        }
        if mdm {
            emit(Event::Log(format!("MDM · {label}")));
            fetch_verified(
                env,
                settings,
                Source { url, mirror: None },
                &target,
                &checksum,
                stop,
                emit,
            )?;
        } else {
            native_needed = true;
        }
    }
    if native_needed {
        Err("Use Scoop for remaining files".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn verifies_before_promoting_cache_entries() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("sample");
        fs::write(&path, b"valid").unwrap();
        let expected = format!("{:x}", Sha256::digest(b"valid"));
        let normalized = checksum(&expected).unwrap();
        assert_eq!(normalized, format!("sha256:{expected}"));
        assert!(checksum("sha512:0011").is_none());
        let stop = AtomicBool::new(false);
        verify(&path, &normalized, &stop).unwrap();
        fs::write(&path, b"partial").unwrap();
        assert!(verify(&path, &normalized, &stop).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn cli_download_uses_selected_arch_and_promotes_only_verified_bytes() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Scoop 试用");
        let bucket = root.join("buckets/main/bucket");
        fs::create_dir_all(&bucket).unwrap();
        let cli = root.join("misterdownloadmanager-cli.exe");
        fs::write(
            &cli,
            r#"#!/bin/sh
set -eu
test "$1" = "--json"
test "$2" = "get"
test "$3" = "https://example.org/arm"
test "$4" = "-o"
test "$6" = "-c"
test "$7" = "11"
test "$8" = "--checksum"
test "$9" = "sha256:$(cat "$0.sha256")"
printf '%s\n' '{"event":"progress","size":4,"downloaded":2,"speed":64,"connections":2}'
printf '%s' "test" > "$5"
printf '%s\n' '{"event":"done","size":4}'
"#,
        )
        .unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        let url = "https://example.org/arm#/tool.zip";
        let expected = format!("{:x}", Sha256::digest(b"test"));
        let wrong = format!("{:x}", Sha256::digest(b"unexpected"));
        let mut env = Environment::at(&root);
        env.arch = "arm64".into();
        env.mdm = Some(cli.clone());
        let settings = Settings {
            connections: 11,
            ..Settings::default()
        };
        let stop = AtomicBool::new(false);
        let target = cache::destination(&env.cache, "tool", "1", url).unwrap();
        for hash in [&wrong, &expected] {
            fs::write(cli.with_extension("exe.sha256"), hash).unwrap();
            let data = json!({"version":"1","architecture":{
                "arm64":{"url":url, "hash":hash},
                "64bit":{"url":"https://example.org/win64", "hash":expected}
            }});
            fs::write(bucket.join("tool.json"), data.to_string()).unwrap();
            let catalog = crate::Scanner::default().scan(env.clone());
            let pkg = catalog.package("main/tool").unwrap();
            let mut speeds = vec![];
            let mut lifecycle = Vec::new();
            let result = prefetch(&env, &settings, pkg, &stop, &mut |event| match event {
                Event::Started {
                    transport,
                    via_proxy,
                    ..
                } => {
                    assert!(!via_proxy);
                    lifecycle.push(transport);
                }
                Event::Transfer(p) => speeds.push(p.speed),
                Event::Verifying(Some(4)) => lifecycle.push("verifying"),
                Event::Finished(ok) => lifecycle.push(if ok { "verified" } else { "failed" }),
                _ => {}
            });
            assert_eq!(speeds, [Some(64), None]);
            assert_eq!(
                lifecycle,
                [
                    "MDM CLI",
                    "verifying",
                    if hash == &wrong { "failed" } else { "verified" }
                ]
            );
            if hash == &wrong {
                assert!(result.unwrap_err().contains("Checksum mismatch"));
                assert_eq!(fs::read_dir(&env.cache).unwrap().count(), 0);
            } else {
                result.unwrap();
                assert_eq!(fs::read(&target).unwrap(), b"test");
                fs::remove_file(&cli).unwrap();
                prefetch(&env, &settings, pkg, &stop, &mut |event| {
                    assert!(matches!(event, Event::Log(_)))
                })
                .unwrap();
                stop.store(true, std::sync::atomic::Ordering::Release);
                assert_eq!(
                    prefetch(&env, &settings, pkg, &stop, &mut |_| {}).unwrap_err(),
                    "Cancelled"
                );
                assert_eq!(fs::read(&target).unwrap(), b"test");
            }
        }
    }

    #[test]
    fn chart_names_exclude_mirrors_and_url_parameters() {
        let source = Source {
            url: "https://example.org/a/tool.zip?secret=test#hash",
            mirror: Some("https://proxy.example.org/"),
        };
        assert_eq!(source.filename(Path::new("/cache/opaque")), "tool.zip");
        assert_eq!(Progress::parse(&json!({"downloaded":3})).speed, None);
        assert_eq!(Progress::parse(&json!({"speed":0})).speed, Some(0));
    }

    #[test]
    fn ipc_resolves_portable_profiles_without_leaking_the_token() {
        let temp = tempfile::tempdir().unwrap();
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let mut env = Environment::at(temp.path());
        let portable = env.root.join("apps/misterdownloadmanager/current/data");
        let blank = temp.path().join("empty");
        fs::create_dir_all(&portable).unwrap();
        fs::write(
            portable.join("ipc.json"),
            json!({"port":port,"token":"session-secret"}).to_string(),
        )
        .unwrap();
        env.mdm = Some(env.root.join("shims/misterdownloadmanager-cli.exe"));
        assert_eq!(Endpoint::for_profile(&env, None).unwrap().port, port);
        assert!(Endpoint::for_profile(&env, Some(blank)).is_none());
        assert!(
            !serde_json::to_string(&env)
                .unwrap()
                .contains("session-secret")
        );
        let other = temp.path().join("便携版/data");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        fs::rename(portable, &other).unwrap();
        env.mdm = Some(temp.path().join("便携版/misterdownloadmanager-cli.exe"));
        assert_eq!(Endpoint::for_profile(&env, None).unwrap().port, port);
        env.mdm = None;
        assert_eq!(
            Endpoint::for_profile(&env, Some(other.clone()))
                .unwrap()
                .port,
            port
        );
        fs::write(
            other.join("ipc.json"),
            json!({"port":port,"token":""}).to_string(),
        )
        .unwrap();
        assert!(Endpoint::from_dir(other).is_none());
    }

    #[test]
    fn lost_handover_ack_is_retried_once_with_the_same_id() {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = Endpoint {
            token: "test".into(),
            port: server.local_addr().unwrap().port(),
        };
        let worker = thread::spawn(move || {
            let mut previous = String::new();
            for index in 0..2 {
                let (mut stream, _) = server.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                if index == 0 {
                    previous = line;
                    continue;
                }
                assert_eq!(previous, line);
                writeln!(stream, "ok").unwrap();
            }
        });
        assert_eq!(
            endpoint
                .request(json!({"url":"https://example.org","id":"test-1"}))
                .unwrap(),
            Value::Null
        );
        worker.join().unwrap();
    }

    #[test]
    fn ipc_waits_for_only_its_own_download() {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = Endpoint {
            token: "test".into(),
            port: server.local_addr().unwrap().port(),
        };
        let worker = thread::spawn(move || {
            for index in 0..4 {
                let (mut stream, _) = server.accept().unwrap();
                let mut request = String::new();
                BufReader::new(&stream).read_line(&mut request).unwrap();
                let value: Value = serde_json::from_str(&request).unwrap();
                assert_eq!(value["token"], "test");
                let answer = match index {
                    0 => json!({"downloads":[]}),
                    1 => {
                        assert_eq!(value["name"], "item.zip");
                        assert_eq!(value["id"].as_str().unwrap().len(), 64);
                        assert!(value.get("checksum").is_none());
                        json!({"id":7})
                    }
                    2 => {
                        json!({"downloads":[{"id":6,"status":"Complete"},{"id":7,"status":"Downloading","downloaded":1,"size":4}]})
                    }
                    _ => {
                        json!({"downloads":[{"id":7,"status":"Complete","downloaded":4,"size":4}]})
                    }
                };
                writeln!(stream, "{answer}").unwrap();
            }
        });
        let stop = AtomicBool::new(false);
        let transfer = Transfer {
            url: "https://example.org/item",
            file: Path::new("temp/item.zip"),
            checksum: "sha256:example",
            stop: &stop,
        };
        let mut seen = Vec::new();
        transfer
            .ipc(&endpoint, &mut |e| {
                if let Event::Transfer(p) = e {
                    seen.push(p.downloaded);
                }
            })
            .unwrap();
        worker.join().unwrap();
        assert_eq!(seen, [1, 4]);
    }
}
