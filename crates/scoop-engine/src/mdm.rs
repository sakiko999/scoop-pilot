use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

#[derive(Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

impl Endpoint {
    fn discover() -> Option<Self> {
        let path = dirs::data_dir()?.join("misterdownloadmanager/ipc.json");
        let endpoint: Self = serde_json::from_value(crate::read_json(&path).ok()?).ok()?;
        (!endpoint.token.is_empty() && endpoint.port != 0).then_some(endpoint)
    }

    fn request(&self, mut body: Value) -> Result<Value, String> {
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
        body["token"] = json!(self.token);
        writeln!(stream, "{body}").map_err(|e| e.to_string())?;
        let mut reply = String::new();
        BufReader::new(stream.take(8 * 1024 * 1024))
            .read_line(&mut reply)
            .map_err(|e| e.to_string())?;
        match reply.trim() {
            "ok" => Ok(Value::Null),
            "denied" => Err("MDM rejected the local session".into()),
            "busy" => Err("MDM is busy".into()),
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
}

pub(crate) fn ipc_available() -> bool {
    Endpoint::discover().is_some_and(|e| {
        TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, e.port)),
            Duration::from_millis(150),
        )
        .is_ok()
    })
}
use crate::{Environment, Package, Settings, cache, process, settings::Mode, web_address};
use sha2::{Digest, Sha256, Sha512};
use std::{fs, path::Path, process::Command, sync::atomic::AtomicBool, thread, time::Instant};

#[derive(Clone, Default, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: u64,
    pub connections: Option<u64>,
}

impl Progress {
    fn parse(value: &Value) -> Self {
        Self {
            downloaded: value["downloaded"].as_u64().unwrap_or_default(),
            total: value["size"].as_u64(),
            speed: value["speed"].as_f64().unwrap_or_default() as u64,
            connections: value["connections"].as_u64(),
        }
    }
}

pub(crate) enum Event {
    Log(String),
    Transfer(Progress),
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

fn verify(path: &Path, checksum: &str, stop: &AtomicBool) -> Result<(), String> {
    let (algorithm, expected) = checksum.split_once(':').ok_or("Missing checksum")?;
    if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return Err("MDM output missing".into());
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
        let reply = endpoint.request(json!({
            "url": self.url, "dir": self.file.parent(), "name": name, "checksum": self.checksum, "silent":true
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
                break Err("MDM job unavailable".into());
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

pub(crate) fn prefetch(
    env: &Environment,
    settings: &Settings,
    package: &Package,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<(), String> {
    if package.downloads.is_empty() || package.latest.as_deref() == Some("nightly") {
        return Err("No static, checksummed downloads".into());
    }
    let version = package.latest.as_deref().ok_or("Missing version")?;
    fs::create_dir_all(&env.cache).map_err(|e| e.to_string())?;
    for (index, (raw, hash)) in package.downloads.iter().enumerate() {
        process::checked(stop)?;
        let target = cache::destination(&env.cache, &package.name, version, raw)?;
        let checksum = checksum(hash).ok_or("Unsupported or missing checksum")?;
        if target.exists() {
            verify(&target, &checksum, stop)?;
            emit(Event::Log(format!(
                "MDM · verified cache · {}",
                target.display()
            )));
            continue;
        }
        let url = raw.split('#').next().ok_or("Missing URL")?;
        web_address(url).ok_or("Unsupported download URL")?;
        // Use an isolated sibling directory. No partial or unverified bytes
        // are visible under the filename Scoop will use.
        let temp = tempfile::Builder::new()
            .prefix(".pilot-")
            .tempdir_in(&env.cache)
            .map_err(|e| e.to_string())?;
        let file = temp
            .path()
            .join(target.file_name().ok_or("Missing cache name")?);
        let transfer = Transfer {
            url,
            file: &file,
            checksum: &checksum,
            stop,
        };
        emit(Event::Log(format!(
            "MDM · {}/{} · {}",
            index + 1,
            package.downloads.len(),
            package.name
        )));
        emit(Event::Transfer(Progress::default()));
        match settings.mode {
            Mode::Cli => transfer.cli(
                env.mdm.as_deref().ok_or("MDM CLI unavailable")?,
                settings,
                emit,
            )?,
            Mode::Ipc => transfer.ipc(&Endpoint::discover().ok_or("MDM IPC unavailable")?, emit)?,
        }
        verify(&file, &checksum, stop)?;
        process::checked(stop)?;
        if target.exists() {
            verify(&target, &checksum, stop)?;
        } else {
            fs::rename(&file, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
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
            let result = prefetch(&env, &settings, pkg, &stop, &mut |event| {
                if let Event::Transfer(p) = event {
                    speeds.push(p.speed);
                }
            });
            assert_eq!(speeds, [0, 64, 0]);
            if hash == &wrong {
                assert!(result.unwrap_err().contains("Checksum mismatch"));
                assert_eq!(fs::read_dir(&env.cache).unwrap().count(), 0);
            } else {
                result.unwrap();
                assert_eq!(fs::read(&target).unwrap(), b"test");
                fs::remove_file(&cli).unwrap();
                prefetch(&env, &settings, pkg, &stop, &mut |_| {}).unwrap();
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
