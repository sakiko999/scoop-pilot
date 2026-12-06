use scoop_view_logic::CacheEntry;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Strips Scoop's `#/rename.ext` URL fragment before handing the URL to an HTTP downloader.
/// Returns `(clean_download_url, optional_fragment)`.
pub fn strip_scoop_url_fragment(raw_url: &str) -> (&str, Option<&str>) {
    match raw_url.split_once('#') {
        Some((base, frag)) => (base, Some(frag)),
        None => (raw_url, None),
    }
}

/// Computes Scoop's exact `cache_path` filename convention from `Scoop/lib/core.ps1`:
/// `$underscoredUrl = $url -replace '[^\w\.\-]+', '_'`
/// `"$app#$version#$underscoredUrl"`
///
/// Scoop checks this legacy-compatible filename first before hash-shortened names,
/// so pre-fetching files to this path guarantees a 100% cache hit on `scoop install` / `scoop update`.
pub fn cache_filename(app: &str, version: &str, raw_url: &str) -> String {
    let mut sanitized = String::with_capacity(raw_url.len());
    let mut prev_was_underscore = false;

    for ch in raw_url.chars() {
        let is_word_or_safe = ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-';
        if is_word_or_safe {
            sanitized.push(ch);
            prev_was_underscore = false;
        } else if !prev_was_underscore {
            sanitized.push('_');
            prev_was_underscore = true;
        }
    }

    format!("{app}#{version}#{sanitized}")
}

pub fn cache_path_for(cache_dir: &Path, app: &str, version: &str, raw_url: &str) -> PathBuf {
    cache_dir.join(cache_filename(app, version, raw_url))
}

/// Normalizes a Scoop manifest hash into MDM `--checksum` format (`algo:hex`).
/// Scoop omits the prefix for SHA-256; MDM accepts `sha256:...`, `sha512:...`, `sha1:...`, `md5:...`.
pub fn normalize_scoop_checksum(hash: &str) -> Option<String> {
    let trimmed = hash.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((algo, digest)) = trimmed.split_once(':') {
        let algo_lower = algo.trim().to_ascii_lowercase();
        let digest_lower = digest.trim().to_ascii_lowercase();
        if matches!(algo_lower.as_str(), "sha256" | "sha512" | "sha1" | "md5" | "crc32")
            && !digest_lower.is_empty()
        {
            return Some(format!("{algo_lower}:{digest_lower}"));
        }
        return None;
    }
    // Unprefixed Scoop hash defaults to SHA-256 (64 hex chars).
    let lower = trimmed.to_ascii_lowercase();
    if lower.len() == 64 && lower.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("sha256:{lower}"))
    } else {
        None
    }
}

pub fn scan_cache(cache_dir: &Path) -> Vec<CacheEntry> {
    let Ok(rd) = fs::read_dir(cache_dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let path = item.path();
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        let file_name = item.file_name().to_string_lossy().into_owned();
        let mut parts = file_name.splitn(3, '#');
        let app = parts.next().unwrap_or("unknown").to_owned();
        let version = parts.next().unwrap_or("-").to_owned();
        entries.push(CacheEntry {
            file_name,
            app,
            version,
            size_bytes: meta.len(),
            full_path: path.to_string_lossy().into_owned(),
        });
    }
    entries.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    entries
}

pub fn clear_cache(cache_dir: &Path, filter_app: Option<&str>) -> io::Result<(usize, u64)> {
    let entries = scan_cache(cache_dir);
    let mut removed_count = 0usize;
    let mut freed_bytes = 0u64;
    for entry in entries {
        if let Some(target_app) = filter_app {
            if !entry.app.eq_ignore_ascii_case(target_app) {
                continue;
            }
        }
        if fs::remove_file(&entry.full_path).is_ok() {
            removed_count += 1;
            freed_bytes += entry.size_bytes;
        }
    }
    Ok((removed_count, freed_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_filename_matches_scoop_core_ps1() {
        let name = cache_filename(
            "argus",
            "0.7.0",
            "https://github.com/sakiko999/Argus/releases/download/v0.7.0/argus-x64.zip",
        );
        assert_eq!(
            name,
            "argus#0.7.0#https_github.com_sakiko999_Argus_releases_download_v0.7.0_argus-x64.zip"
        );
    }

    #[test]
    fn strips_scoop_rename_fragment() {
        let (clean, frag) =
            strip_scoop_url_fragment("https://example.com/setup.exe#/dl.7z");
        assert_eq!(clean, "https://example.com/setup.exe");
        assert_eq!(frag, Some("/dl.7z"));
    }

    #[test]
    fn normalizes_scoop_hashes_for_mdm() {
        let sha256 = "a".repeat(64);
        assert_eq!(
            normalize_scoop_checksum(&sha256),
            Some(format!("sha256:{sha256}"))
        );
        assert_eq!(
            normalize_scoop_checksum("SHA512:ABCDEF"),
            Some("sha512:abcdef".to_owned())
        );
        assert_eq!(normalize_scoop_checksum("bad"), None);
    }
}
