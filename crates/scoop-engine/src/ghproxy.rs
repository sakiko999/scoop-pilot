//! GHProxy prefixes a public GitHub asset URL. This is deliberately separate
//! from a network proxy. Only the transfer URL changes, never cache keys,
//! installer metadata, scopes, hash policies, or Git remotes.
use crate::{
    Settings,
    mdm::{Event, Progress},
    process, web_address,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use url::{Host, Url};

pub(crate) fn base(input: &str) -> Result<String, String> {
    const INVALID: &str = "GHProxy requires an HTTPS prefix without credentials, query or fragment. HTTP is allowed for loopback only.";
    let raw = input.trim();
    let url = web_address(raw).ok_or(INVALID)?;
    let local = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    if (url.scheme() != "https" && !local)
        || !(raw.starts_with("https://") || raw.starts_with("http://"))
        || raw.len() > 512
        || raw.contains(['\\', '@', '?', '#', '%'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || raw.split('/').any(|segment| matches!(segment, ".." | "."))
        || raw
            .split_once("://")
            .is_none_or(|(_, tail)| tail.starts_with('/') || tail.contains("://"))
        || !url
            .path()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._~".contains(&b))
    {
        return Err(INVALID.into());
    }
    Ok(format!("{}/", url.as_str().trim_end_matches('/')))
}

pub(crate) fn mirror(settings: &Settings, raw: &str, checksum: &str) -> Option<String> {
    if !settings.ghproxy_enabled
        || !(checksum.starts_with("sha256:") || checksum.starts_with("sha512:"))
    {
        return None;
    }
    let prefix = base(settings.ghproxy_url.as_deref()?).ok()?;
    let asset = raw.split('#').next()?;
    let url = web_address(asset)?;
    if !asset.starts_with("https://")
        || url.scheme() != "https"
        || url.port().is_some()
        || asset.contains(['@', '\\', '?'])
        || asset.chars().any(|c| c.is_whitespace() || c.is_control())
        || url.query().is_some()
        || asset.len() > 4096
    {
        return None;
    }
    let host = url.host_str()?;
    // Never forward the original authority verbatim. Reject alternate
    // authority spellings that two URL parsers might interpret differently.
    if !asset.starts_with(&format!("https://{host}/")) || asset != url.as_str() {
        return None;
    }
    let path = url.path_segments()?.collect::<Vec<_>>();
    let public_asset = matches!(
        (host, path.as_slice()),
        (
            "github.com",
            [_, _, "releases", "download", _, _, ..]
                | [_, _, "releases", "latest", "download", _, ..]
                | [_, _, "archive" | "raw", _, ..],
        ) | ("raw.githubusercontent.com", [_, _, _, _, ..])
            | (
                "codeload.github.com",
                [
                    _,
                    _,
                    "zip" | "tar.gz" | "legacy.zip" | "legacy.tar.gz",
                    _,
                    ..,
                ],
            )
    );
    (public_asset && path.iter().all(|part| !part.is_empty())).then(|| format!("{prefix}{asset}"))
}

fn curl() -> Result<PathBuf, String> {
    // Use the inbox binary, never a script, an alias or a program in the
    // current working directory. macOS/Linux use this in local tests only.
    #[cfg(windows)]
    let path = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or("SystemRoot unavailable")?
        .join("System32/curl.exe");
    #[cfg(not(windows))]
    let path = PathBuf::from("/usr/bin/curl");
    if !path.is_absolute() || !path.is_file() {
        return Err("System curl unavailable".into());
    }
    Ok(path)
}

pub(crate) fn request(url: &str, file: &Path) -> Result<Command, String> {
    let mut cmd = Command::new(curl()?);
    let protocols = if url.starts_with("http://") {
        "=http,https"
    } else {
        "=https"
    };
    cmd.args([
        "-q",
        "--fail",
        "--globoff",
        "--silent",
        "--show-error",
        "--location",
        "--max-redirs",
        "7",
        "--proto",
        protocols,
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "12",
        "--output",
    ])
    .arg(file)
    .arg("--url")
    .arg(url);
    Ok(cmd)
}

/// A user-initiated check of one fixed, public, 174-byte text file.
/// Never executes the response, returns its contents or changes settings.
pub fn test_ghproxy(prefix: &str) -> Result<u64, String> {
    const FILE: &str =
        "https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt";
    const DIGEST: &str = "sha256:c6b5ed20387b8bcfe3ce59f9c817ef4fa6cf8429dc672a6813ee4ac220630b1b";
    let url = format!("{}{FILE}", base(prefix)?);
    let dir = tempfile::Builder::new()
        .prefix("pilot-test-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let file = dir.path().join("sums.txt");
    let mut cmd = request(&url, &file)?;
    cmd.args(["--max-time", "15", "--max-filesize", "4096"]);
    let stop = AtomicBool::new(false);
    let mut message = None;
    let started = Instant::now();
    let status = process::monitor(
        cmd,
        &stop,
        Some(Duration::from_secs(18)),
        |s, err| {
            if err {
                message = Some(s.chars().take(256).collect::<String>())
            }
        },
        || {},
    )?;
    if !status.success() {
        return Err(message.unwrap_or_else(|| format!("curl: {status}")));
    }
    crate::mdm::verify(&file, DIGEST, &stop)?;
    Ok(started.elapsed().as_millis() as u64)
}

/// Always download to a private file. The caller checks its digest before
/// it can reach either package manager's installation flow.
pub(crate) fn download(
    url: &str,
    file: &Path,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<(), String> {
    let mut cmd = request(url, file)?;
    cmd.args([
        "--speed-limit",
        "512",
        "--speed-time",
        "40",
        "--max-time",
        "21600",
    ]);
    let mut last = Instant::now();
    let mut count = 0;
    let mut message = None;
    let status = process::monitor(
        cmd,
        stop,
        None,
        |s, err| {
            if err {
                message = Some(s.chars().take(360).collect::<String>())
            }
        },
        || {
            let elapsed = last.elapsed();
            if elapsed < Duration::from_millis(400) {
                return;
            }
            let size = fs::metadata(file).map_or(0, |f| f.len());
            emit(Event::Transfer(Progress {
                downloaded: size,
                total: None,
                speed: Some((size.saturating_sub(count) as f64 / elapsed.as_secs_f64()) as u64),
                connections: None,
            }));
            count = size;
            last = Instant::now();
        },
    )?;
    if !status.success() {
        return Err(message.unwrap_or_else(|| format!("curl: {status}")));
    }
    let size = fs::metadata(file).map_err(|e| e.to_string())?.len();
    emit(Event::Transfer(Progress {
        downloaded: size,
        total: Some(size),
        ..Progress::default()
    }));
    Ok(())
}

pub(crate) fn origin(mirror: &str) -> String {
    Url::parse(mirror)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Backend, Environment, Scanner, cache, mdm};
    use sha2::{Digest, Sha256};
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn prefix_and_origin_are_explicit() {
        assert_eq!(
            base("https://proxy.example/gh").unwrap(),
            "https://proxy.example/gh/"
        );
        for invalid in [
            "",
            "http://proxy.example",
            "https://user@proxy.example",
            "https://u:p@proxy.example",
            "https://proxy.example/?token=x",
            "https://proxy.example/#fragment",
            "file:///tmp",
            "https://proxy.example/https://github.com/",
            "https://proxy.example/../dir",
            "https:///host",
            "https://proxy.example/\nother",
            "http://localhost.example:80",
        ] {
            assert!(base(invalid).is_err(), "{invalid}")
        }
        let mut settings = Settings {
            ghproxy_url: Some("https://proxy.example/gh".into()),
            ..Settings::default()
        };
        let hash = format!("sha256:{}", "ff".repeat(32));
        let release = "https://github.com/Org/App/releases/download/v1.0/a.zip";
        assert!(mirror(&settings, release, &hash).is_none());
        settings.ghproxy_enabled = true;
        for url in [
            release,
            "https://github.com/Org/App/archive/refs/tags/v1.zip",
            "https://github.com/Org/App/releases/latest/download/a%20b.exe",
            "https://raw.githubusercontent.com/Org/App/main/one.txt",
            "https://codeload.github.com/Org/App/zip/refs/tags/v1",
        ] {
            assert_eq!(
                mirror(&settings, &format!("{url}#/new.zip"), &hash),
                Some(format!("https://proxy.example/gh/{url}"))
            )
        }
        assert!(mirror(&settings, release, "sha1:abc").is_none());
        for url in [
            "https://github.com.evil.test/Org/App/archive/one.zip",
            "https://evil@github.com/Org/App/archive/one.zip",
            "http://github.com/Org/App/archive/one.zip",
            "https://github.com:8080/Org/App/archive/one.zip",
            "https://github.com/Org/App/archive/one.zip?token=abc",
            "https://api.github.com/repos/org/app",
            "https://github.com/Org/App.git",
            "https://github.com/Org/App/issues/5",
            "https://objects.githubusercontent.com/a?sig=x",
            "https://github.com/Org/App/archive/../issues/0",
            "https://github.com/Org/App/releases/download/v1/u.zip?x=1#/name.zip",
        ] {
            assert_eq!(mirror(&settings, url, &hash), None, "{url}")
        }
    }

    fn mirror_server(asset: &'static str, expected: String) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let prefix = format!("http://{}/gh", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            for body in ["rejected", &expected] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                assert_eq!(
                    lines.next().unwrap().unwrap(),
                    format!("GET /gh/{asset} HTTP/1.1")
                );
                for h in lines {
                    if h.unwrap().is_empty() {
                        break;
                    }
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (prefix, handle)
    }

    #[test]
    fn mirror_test_rejects_a_success_page_with_the_wrong_digest() {
        let expected = include_str!("../tests/data/sums-v0.1.0.txt").replace("\r\n", "\n");
        let (prefix, handle) = mirror_server(
            "https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt",
            expected,
        );
        assert!(test_ghproxy("http://not-local.example.org").is_err());
        assert!(
            test_ghproxy(&prefix)
                .unwrap_err()
                .contains("Checksum mismatch")
        );
        test_ghproxy(&prefix).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn native_mirror_preserves_original_cache_key_and_rejects_wrong_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let env = Environment::at(tmp.path());
        let bucket = tmp.path().join("buckets/main/bucket");
        fs::create_dir_all(&bucket).unwrap();
        let raw = "https://github.com/Test/Fixture/releases/download/v1/tool.zip#/item.bin";
        let good = b"expected";
        let digest = format!("{:x}", Sha256::digest(good));
        fs::write(
            bucket.join("fixture.json"),
            serde_json::json!({"url":raw,"version":"1","hash":digest}).to_string(),
        )
        .unwrap();
        let catalog = Scanner::default().scan(env.clone());
        let pkg = catalog.package("main/fixture").unwrap();
        let target = cache::destination(&env.cache, "fixture", "1", raw).unwrap();
        let (prefix, handle) = mirror_server(
            "https://github.com/Test/Fixture/releases/download/v1/tool.zip",
            "expected".into(),
        );
        let settings = Settings {
            backend: Backend::Native,
            ghproxy_url: Some(prefix),
            ghproxy_enabled: true,
            ..Settings::default()
        };
        let stop = AtomicBool::new(false);
        let mut log = Vec::new();
        assert!(
            mdm::prefetch(
                &env,
                &settings,
                pkg,
                &stop,
                &mut |e| if let Event::Log(s) = e {
                    log.push(s)
                }
            )
            .is_err()
        );
        assert!(log.iter().any(|s| s.contains("Checksum mismatch")));
        assert!(!target.exists());
        assert_eq!(fs::read_dir(&env.cache).unwrap().count(), 0);
        mdm::prefetch(&env, &settings, pkg, &stop, &mut |_| {}).unwrap();
        handle.join().unwrap();
        assert_eq!(fs::read(&target).unwrap(), good);
        mdm::prefetch(&env, &settings, pkg, &stop, &mut |_| {}).unwrap();
        assert_eq!(cache::scan(&env.cache).len(), 1);
    }
}
