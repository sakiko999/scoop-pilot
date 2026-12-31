use crate::Environment;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

/// Input never becomes PowerShell text. Keep the array in an object so
/// ConvertFrom-Json cannot enumerate it differently on PowerShell 5.1 and 7.
const INVOKE: &str = r#"
$OutputEncoding = [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$ProgressPreference = 'SilentlyContinue'
$scriptPath = $env:PILOT_SCOOP_SCRIPT
$arguments = (ConvertFrom-Json -InputObject $env:PILOT_SCOOP_ARGS).arguments
Remove-Item Env:PILOT_SCOOP_ARGS,Env:PILOT_SCOOP_SCRIPT
& $scriptPath @arguments
$cmdOk = $?
if ($null -ne $LASTEXITCODE) { exit $LASTEXITCODE }
if (-not $cmdOk) { exit 1 }
"#;

pub(crate) fn scoop(env: &Environment, args: &[String]) -> Result<Command, String> {
    let shell = env.powershell.as_ref().ok_or("PowerShell is unavailable")?;
    let script = env
        .tool(crate::ManagerId::Scoop)
        .ok_or("Scoop is unavailable")?;
    let mut cmd = Command::new(shell);
    // A GUI started from pwsh inherits PS7 modules which the Windows
    // PowerShell 5.1 child cannot load (e.g. Get-FileHash). Put its built-in
    // modules first before startup. Leave custom paths and the parent alone.
    #[cfg(windows)]
    if shell.ends_with("powershell.exe")
        && let Some(inherited) = std::env::var_os("PSModulePath")
        && let Some(root) = std::env::var_os("SystemRoot")
    {
        let builtin =
            std::path::PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\Modules");
        if builtin.is_absolute() && builtin.is_dir() {
            let mut paths = builtin.into_os_string();
            paths.push(";");
            paths.push(inherited);
            cmd.env("PSModulePath", paths);
        }
    }
    cmd.current_dir(&env.root)
        .env("SCOOP", &env.root)
        .env("SCOOP_GLOBAL", &env.global)
        .env("SCOOP_CACHE", &env.cache)
        .env(
            "PILOT_SCOOP_ARGS",
            serde_json::json!({ "arguments": args }).to_string(),
        )
        .env("PILOT_SCOOP_SCRIPT", script)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            INVOKE,
        ]);
    Ok(cmd)
}

fn drain(stream: impl Read + Send + 'static, stderr: bool, tx: SyncSender<(Vec<u8>, bool)>) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let result = reader
                .by_ref()
                .take(64 * 1024)
                .read_until(b'\n', &mut bytes);
            if matches!(result, Ok(0) | Err(_)) {
                break;
            }
            if tx.send((std::mem::take(&mut bytes), stderr)).is_err() {
                break;
            }
        }
    });
}

pub(crate) fn checked(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}

/// Drain both pipes while polling for cancellation, including silent children.
pub(crate) fn run(
    cmd: Command,
    stop: &AtomicBool,
    line: impl FnMut(&str, bool),
) -> Result<(), String> {
    let label = cmd.get_program().to_string_lossy().into_owned();
    let status = monitor(cmd, stop, None, line, || {})?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label}: {status}"))
    }
}

/// WinGet exposes HRESULTs as process exit codes. Keep the raw status for
/// callers that can distinguish "no matches" from a broken package source.
pub(crate) fn monitor(
    cmd: Command,
    stop: &AtomicBool,
    timeout: Option<Duration>,
    mut line: impl FnMut(&str, bool),
    tick: impl FnMut(),
) -> Result<ExitStatus, String> {
    monitor_bytes(
        cmd,
        stop,
        timeout,
        |data, stderr| {
            let decoded = String::from_utf8_lossy(data);
            let text = decoded.trim_end();
            if !text.is_empty() {
                line(text, stderr)
            }
        },
        tick,
    )
}

/// Machine-readable JSON can be a single long line. Do not inject newlines
/// or decode half a UTF-8 character at a 64 KiB pipe boundary.
pub(crate) fn monitor_bytes(
    mut cmd: Command,
    stop: &AtomicBool,
    timeout: Option<Duration>,
    mut line: impl FnMut(&[u8], bool),
    mut tick: impl FnMut(),
) -> Result<ExitStatus, String> {
    checked(stop)?;
    let started = Instant::now();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", cmd.get_program().to_string_lossy()))?;
    #[cfg(windows)]
    let group = win::ProcessGroup::new(&child);
    let (tx, rx) = mpsc::sync_channel(128);
    drain(
        child.stdout.take().expect("piped stdout"),
        false,
        tx.clone(),
    );
    drain(child.stderr.take().expect("piped stderr"), true, tx);
    let interval = Duration::from_millis(60);
    let mut disconnected = false;
    loop {
        let timed_out = timeout.is_some_and(|limit| started.elapsed() >= limit);
        if stop.load(Ordering::Acquire) || timed_out {
            #[cfg(windows)]
            if let Some(job) = &group {
                job.terminate();
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(if timed_out {
                "Command timed out"
            } else {
                "Cancelled"
            }
            .into());
        }
        if disconnected {
            thread::sleep(interval);
        } else {
            match rx.recv_timeout(interval) {
                Ok((s, err)) => line(&s, err),
                Err(mpsc::RecvTimeoutError::Disconnected) => disconnected = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        tick();
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            // Detached helpers can keep an inherited pipe open.
            let until = Instant::now() + Duration::from_secs(2);
            while Instant::now() < until {
                let Ok((s, err)) = rx.recv_timeout(interval) else {
                    break;
                };
                line(&s, err);
            }
            return Ok(status);
        }
    }
}

#[cfg(windows)]
mod win {
    use std::{os::windows::io::AsRawHandle, process::Child};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject},
    };
    pub struct ProcessGroup(HANDLE);

    impl ProcessGroup {
        pub fn new(child: &Child) -> Option<Self> {
            // SAFETY: a private unnamed job and the process handle owned by child.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let job = Self(handle);
                (AssignProcessToJobObject(handle, child.as_raw_handle()) != 0).then_some(job)
            }
        }
        pub fn terminate(&self) {
            // SAFETY: this job handle stays valid until Drop.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }
    impl Drop for ProcessGroup {
        fn drop(&mut self) {
            // SAFETY: exactly one owner for this handle.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn pipe_chunks_keep_unicode_and_long_json_intact() {
        let raw = format!("{}界\"\n\n  \n", "x".repeat(64 * 1024 - 1));
        let (tx, rx) = mpsc::sync_channel(2);
        drain(std::io::Cursor::new(raw.clone()), false, tx);
        let bytes = rx.into_iter().flat_map(|(b, _)| b).collect::<Vec<_>>();
        assert_eq!(String::from_utf8(bytes).unwrap(), raw);
    }

    #[test]
    fn powershell_receives_literal_arguments_and_utf8() {
        if cfg!(windows) {
            for shell in ["powershell.exe", "pwsh.exe"] {
                if Command::new(shell)
                    .arg("-NoProfile")
                    .arg("-Command")
                    .arg("exit 0")
                    .output()
                    .is_ok()
                {
                    check_arguments(shell);
                }
            }
        } else if Command::new("pwsh").arg("-Version").output().is_ok() {
            check_arguments("pwsh");
        }
    }

    fn check_arguments(pwsh: &str) {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("可移植 scoop.ps1");
        fs::write(
            &script,
            r#"
$ErrorActionPreference = 'Stop'
$hash = (Get-FileHash -LiteralPath $PSCommandPath -Algorithm SHA256).Hash
if ($hash.Length -ne 64) { exit 1 }
[Console]::WriteLine(($args -join '|'))
exit 0
"#,
        )
        .unwrap();
        let mut env = Environment::at(folder.path());
        env.tools.insert(crate::ManagerId::Scoop, script);
        env.powershell = Some(pwsh.into());
        let args = vec![
            "bucket".to_string(),
            "add".into(),
            "中文".into(),
            "https://example.org/a?x=1&y=$env:HOME;echo 'not-a-command'".into(),
        ];
        let mut lines = Vec::new();
        run(
            scoop(&env, &args).unwrap(),
            &AtomicBool::new(false),
            |s, _| lines.push(s.to_owned()),
        )
        .unwrap();
        assert_eq!(lines, vec![args.join("|")]);
    }

    #[cfg(unix)]
    #[test]
    fn cancels_a_silent_child() {
        let mut cmd = Command::new("sleep");
        cmd.arg("10");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            flag.store(true, Ordering::Release);
        });
        let start = Instant::now();
        assert!(run(cmd, &stop, |_, _| {}).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn drains_stderr_and_preserves_failure() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "i=0; while [ $i -lt 4000 ]; do echo 'diagnostic 1234567890' >&2; i=$((i+1)); done; echo done; exit 7"]);
        let mut errors = 0;
        let mut done = false;
        let result = run(cmd, &AtomicBool::new(false), |s, err| {
            if err {
                errors += 1;
            } else {
                done = s == "done";
            }
        });
        assert!(result.is_err());
        assert_eq!(errors, 4000);
        assert!(done);
    }
}
