use crate::{millis, valid_name};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct CacheFile {
    pub file: String,
    pub app: String,
    pub version: String,
    pub size: u64,
    pub modified: u64,
}

fn record(entry: fs::DirEntry) -> Option<CacheFile> {
    if !entry.file_type().ok()?.is_file() {
        return None;
    }
    let file = entry.file_name().into_string().ok()?;
    let mut parts = file.splitn(3, '#');
    let app = parts.next()?.to_owned();
    let version = parts.next()?.to_owned();
    let tail = parts.next()?;
    if !valid_name(&app)
        || version.is_empty()
        || tail.is_empty()
        || [".download", ".aria2", ".mdm.json", ".part"]
            .iter()
            .any(|suffix| tail.ends_with(suffix))
    {
        return None;
    }
    let meta = entry.metadata().ok()?;
    Some(CacheFile {
        app,
        version,
        file,
        size: meta.len(),
        modified: meta.modified().map(millis).unwrap_or_default(),
    })
}

pub(crate) fn scan(path: &Path) -> Vec<CacheFile> {
    let mut files: Vec<_> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(record)
        .collect();
    files.sort_unstable_by(|a, b| b.size.cmp(&a.size).then(a.file.cmp(&b.file)));
    files
}

pub(crate) fn matches(actual: &[CacheFile], selected: &[CacheFile]) -> bool {
    let mut records: HashSet<_> = actual.iter().collect();
    selected.iter().all(|item| records.remove(item))
}

/// Match names to a fresh enumeration. Never append a caller-provided path
/// or turn a single-file request into a wildcard or an app-wide deletion.
pub(crate) fn remove(path: &Path, selected: &[CacheFile]) -> Result<(), String> {
    if selected.is_empty() {
        return Err("No cache files selected".into());
    }
    let actual = scan(path);
    if !matches(&actual, selected) {
        return Err("Cache changed. Refresh before removing files".into());
    }
    let names: HashSet<_> = selected.iter().map(|item| item.file.as_str()).collect();
    for item in actual
        .into_iter()
        .filter(|item| names.contains(item.file.as_str()))
    {
        fs::remove_file(path.join(&item.file)).map_err(|err| format!("{}: {err}", item.file))?;
    }
    Ok(())
}

/// Scoop checks older sanitized names first, then uses the first seven
/// lowercase SHA-256 digits of the original URL (including #/rename.ext).
pub(crate) fn destination(
    dir: &Path,
    app: &str,
    version: &str,
    url: &str,
) -> Result<PathBuf, String> {
    if !valid_name(app)
        || version.is_empty()
        || version.len() > 100
        || version.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '\0'])
    {
        return Err("Unsupported cache name".into());
    }
    let mut legacy = String::new();
    let mut separator = false;
    for ch in url.chars() {
        if ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            legacy.push(ch);
            separator = false;
        } else if !separator {
            separator = true;
            legacy.push('_');
        }
    }
    let old = dir.join(format!("{app}#{version}#{legacy}"));
    if old.is_file() {
        return Ok(old);
    }
    let tail = url.rsplit(['/', '\\']).next().unwrap_or("");
    let extension = tail
        .rsplit_once('.')
        .filter(|(_, s)| !s.is_empty())
        .map(|(_, s)| format!(".{s}"))
        .unwrap_or_default();
    if extension.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0'])
        || extension.len() > 60
    {
        return Err("Scoop must resolve this download name".into());
    }
    let digest = format!("{:x}", Sha256::digest(url.as_bytes()));
    Ok(dir.join(format!("{app}#{version}#{}{extension}", &digest[..7])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_cache_hits_and_fragment_names() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let url = "https://example.org/tool.zip#/dl.7z";
        let new = destination(dir, "tool", "1", url).unwrap();
        assert_eq!(
            new,
            dir.join(format!(
                "tool#1#{}.7z",
                &format!("{:x}", Sha256::digest(url))[..7]
            ))
        );
        let old = dir.join("tool#1#https_example.org_tool.zip_dl.7z");
        fs::write(&old, b"ok").unwrap();
        assert_eq!(destination(dir, "tool", "1", url).unwrap(), old);
        assert!(destination(dir, "tool", "../tmp", url).is_err());
    }

    #[test]
    fn only_deletes_exact_unchanged_entries() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for name in [
            "a#1#file.zip",
            "a#2#file.zip",
            "other.txt",
            "b#3#file.zip.aria2",
        ] {
            fs::write(dir.join(name), b"test").unwrap();
        }
        let files = scan(dir);
        assert_eq!(files.len(), 2);
        assert!(remove(dir, &[files[0].clone(), files[0].clone()]).is_err());
        assert!(dir.join("a#1#file.zip").exists());
        remove(dir, &files[..1]).unwrap();
        assert!(dir.join("a#2#file.zip").exists());
        assert!(dir.join("other.txt").exists());
        fs::write(dir.join("a#2#file.zip"), b"changed").unwrap();
        assert!(remove(dir, &files[1..]).is_err());
        assert!(dir.join("a#2#file.zip").exists());
    }
}
