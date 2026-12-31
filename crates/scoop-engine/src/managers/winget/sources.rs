//! WinGet owns the source list. Pilot may select an existing HTTPS index
//! for its own calls, but never adds, edits or resets a system-wide source.
use super::{PackageSource, read};
use crate::{ghproxy, process, valid_name, web_address};
use serde_json::Value;
use std::{
    collections::HashSet,
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

pub(super) const DEFAULT: &str = "winget";

fn candidate(item: &Value) -> Option<PackageSource> {
    let name = item["Name"].as_str()?;
    let raw = item["Arg"].as_str()?;
    let url = web_address(raw)?;
    if item["Type"].as_str()? != "Microsoft.PreIndexed.Package"
        || !valid_name(name)
        || name.eq_ignore_ascii_case("winget-font")
        || name.eq_ignore_ascii_case("msstore")
        || !raw.starts_with("https://")
        || raw.len() > 2048
        || raw.chars().any(char::is_whitespace)
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(PackageSource {
        name: name.to_string(),
        url: url.as_str().trim_end_matches('/').into(),
    })
}

// source export emits one JSON object per source. Accept JSON arrays as well.
// Never forward opaque "Data", identifiers, credentials or custom headers.
fn parse(text: &str) -> Result<Vec<PackageSource>, String> {
    let mut result = Vec::new();
    let mut names = HashSet::new();
    let records = serde_json::Deserializer::from_str(text.trim_start_matches('\u{feff}'))
        .into_iter::<Value>();
    for record in records {
        let record = record.map_err(|_| "Invalid WinGet source export")?;
        let values = record
            .as_array()
            .map_or(std::slice::from_ref(&record), Vec::as_slice);
        for source in values.iter().filter_map(candidate) {
            if !names.insert(source.name.to_ascii_lowercase()) {
                return Err("Ambiguous WinGet source name".into());
            }
            result.push(source)
        }
    }
    result.sort_by_key(|source| {
        (
            !source.name.eq_ignore_ascii_case(DEFAULT),
            source.name.to_lowercase(),
        )
    });
    Ok(result)
}

pub(super) fn configured(exe: &Path, stop: &AtomicBool) -> Result<Vec<PackageSource>, String> {
    parse(&read(exe, DEFAULT, &["source", "export"], stop)?)
}

pub(super) fn resolve<'a>(
    exe: &Path,
    selected: Option<&'a PackageSource>,
    stop: &AtomicBool,
) -> Result<&'a str, String> {
    let Some(source) = selected else {
        return Ok(DEFAULT);
    };
    // A CLI alias can be repointed between search, review and installation.
    if !configured(exe, stop)?.contains(source) {
        return Err("Configured WinGet source changed. Choose a source in Settings.".into());
    }
    Ok(&source.name)
}

pub(super) fn probe(source: &PackageSource) -> Result<u64, String> {
    let sink = Path::new(if cfg!(windows) { "NUL" } else { "/dev/null" });
    // Read headers only. Some mirrors host just the legacy source.msix.
    for file in ["source2.msix", "source.msix"] {
        let url = format!("{}/{file}", source.url);
        let mut cmd = ghproxy::request(&url, sink)?;
        cmd.args(["--head", "--max-time", "6", "--write-out", "%{http_code}"]);
        let started = Instant::now();
        let mut success = false;
        let status = process::monitor(
            cmd,
            &AtomicBool::new(false),
            Some(Duration::from_secs(8)),
            |line, err| {
                if !err {
                    success = line
                        .trim()
                        .parse::<u16>()
                        .is_ok_and(|code| (200..300).contains(&code));
                }
            },
            || {},
        )?;
        if status.success() && success {
            return Ok(started.elapsed().as_millis() as u64);
        }
    }
    Err("WinGet index unavailable (source2.msix, source.msix)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_unique_public_preindexed_sources() {
        let fixture = |name: &str, url: &str| {
            serde_json::json!({
                "Name":name,"Type":"Microsoft.PreIndexed.Package","Arg":url,"Data":"never expose"
            })
        };
        let valid = fixture("lab-mirror", "https://mirror.invalid/cache/");
        let default = fixture("winget", "https://cdn.winget.microsoft.com/cache");
        let items = parse(&format!("{valid}\n{default}\n")).unwrap();
        assert_eq!(items[0].name, "winget");
        assert_eq!(items[1].url, "https://mirror.invalid/cache");
        assert!(
            !serde_json::to_string(&items)
                .unwrap()
                .contains("never expose")
        );
        assert!(parse(&format!("{valid}\n{valid}")).is_err());
        let filtered = serde_json::json!([
            fixture("winget-font","https://example.org/a"),
            fixture("--all","https://example.org/a"),
            fixture("secret","https://name:pass@mirror.invalid/"),
            fixture("signed","https://mirror.invalid/?secret=1"),
            fixture("plain","http://mirror.invalid/a"),
            {"Name":"rest","Type":"Microsoft.Rest","Arg":"https://example.org/"},
            valid, default
        ]);
        assert_eq!(parse(&filtered.to_string()).unwrap(), items);
    }
}
