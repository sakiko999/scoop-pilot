use crate::env::ScoopPaths;
use scoop_view_logic::{BucketSummary, PackageRow};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct InstallMeta {
    bucket: Option<String>,
    architecture: Option<String>,
    hold: Option<bool>,
}

#[derive(Debug, Clone)]
struct InstalledRecord {
    version: String,
    bucket: Option<String>,
    architecture: String,
    is_held: bool,
    is_global: bool,
    description: String,
    homepage: Option<String>,
    license: Option<String>,
    manifest_path: String,
}

pub fn preferred_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "32bit"
    } else {
        "64bit"
    }
}

pub fn load_buckets(paths: &ScoopPaths) -> Vec<BucketSummary> {
    let Ok(rd) = fs::read_dir(&paths.buckets_dir) else {
        return Vec::new();
    };
    let mut buckets = Vec::new();
    for entry in rd.flatten() {
        let bucket_root = entry.path();
        if !bucket_root.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let manifest_dir = if bucket_root.join("bucket").is_dir() {
            bucket_root.join("bucket")
        } else {
            bucket_root.clone()
        };
        let manifest_count = fs::read_dir(&manifest_dir)
            .map(|iter| {
                iter.flatten()
                    .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
                    .count()
            })
            .unwrap_or(0);
        let remote_url = read_git_origin_url(&bucket_root);
        buckets.push(BucketSummary {
            name,
            path: bucket_root.to_string_lossy().into_owned(),
            remote_url,
            manifest_count,
            last_updated: None,
        });
    }
    buckets.sort_by(|a, b| a.name.cmp(&b.name));
    buckets
}

/// Scans installed apps and all local bucket manifests directly in Rust (no PowerShell overhead).
pub fn scan_workspace_packages(paths: &ScoopPaths) -> (Vec<PackageRow>, Vec<BucketSummary>) {
    let installed = scan_installed_apps(&paths.apps_dir, false);
    let buckets = load_buckets(paths);

    // Keyed by (bucket_lower, name_lower) to deduplicate cleanly.
    let mut rows: BTreeMap<(String, String), PackageRow> = BTreeMap::new();
    let arch = preferred_arch();

    for bucket in &buckets {
        let bucket_root = PathBuf::from(&bucket.path);
        let manifest_dir = if bucket_root.join("bucket").is_dir() {
            bucket_root.join("bucket")
        } else {
            bucket_root
        };
        let Ok(rd) = fs::read_dir(&manifest_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(mut row) = parse_manifest_value(stem, &bucket.name, &path, &val, arch) else {
                continue;
            };

            if let Some(inst) = installed.get(&stem.to_ascii_lowercase()) {
                let bucket_matches = inst
                    .bucket
                    .as_deref()
                    .map(|b| b.eq_ignore_ascii_case(&bucket.name))
                    .unwrap_or(true);
                if bucket_matches {
                    row.installed_version = Some(inst.version.clone());
                    row.is_held = inst.is_held;
                    row.is_global = inst.is_global;
                }
            }

            rows.insert(
                (bucket.name.to_ascii_lowercase(), stem.to_ascii_lowercase()),
                row,
            );
        }
    }

    // Include installed apps whose bucket is no longer present locally.
    for (name_lower, inst) in installed {
        let bucket_name = inst
            .bucket
            .clone()
            .unwrap_or_else(|| "installed".to_owned());
        let key = (bucket_name.to_ascii_lowercase(), name_lower.clone());
        let already_linked = rows.values().any(|r| {
            r.name.eq_ignore_ascii_case(&name_lower) && r.installed_version.is_some()
        });
        if !already_linked {
            rows.entry(key).or_insert_with(|| PackageRow {
                name: name_lower,
                bucket: bucket_name,
                latest_version: inst.version.clone(),
                installed_version: Some(inst.version),
                description: inst.description,
                homepage: inst.homepage,
                license: inst.license,
                architecture: inst.architecture,
                download_urls: Vec::new(),
                hashes: Vec::new(),
                notes: Vec::new(),
                is_held: inst.is_held,
                is_global: inst.is_global,
                manifest_path: inst.manifest_path,
            });
        }
    }

    (rows.into_values().collect(), buckets)
}

fn scan_installed_apps(apps_dir: &Path, is_global: bool) -> HashMap<String, InstalledRecord> {
    let mut map = HashMap::new();
    let Ok(rd) = fs::read_dir(apps_dir) else {
        return map;
    };
    for entry in rd.flatten() {
        let app_dir = entry.path();
        if !app_dir.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("scoop") {
            continue;
        }
        let current_dir = app_dir.join("current");
        let manifest_path = current_dir.join("manifest.json");
        let Ok(manifest_text) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&manifest_text) else {
            continue;
        };
        let version = val
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let install_meta = fs::read_to_string(current_dir.join("install.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<InstallMeta>(&s).ok());

        map.insert(
            name.to_ascii_lowercase(),
            InstalledRecord {
                version,
                bucket: install_meta.as_ref().and_then(|m| m.bucket.clone()),
                architecture: install_meta
                    .as_ref()
                    .and_then(|m| m.architecture.clone())
                    .unwrap_or_else(|| preferred_arch().to_owned()),
                is_held: install_meta
                    .as_ref()
                    .and_then(|m| m.hold)
                    .unwrap_or(false),
                is_global,
                description: val
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                homepage: val.get("homepage").and_then(Value::as_str).map(str::to_owned),
                license: extract_license(&val),
                manifest_path: manifest_path.to_string_lossy().into_owned(),
            },
        );
    }
    map
}

pub fn parse_manifest_value(
    name: &str,
    bucket: &str,
    path: &Path,
    val: &Value,
    arch: &str,
) -> Option<PackageRow> {
    let version = val.get("version").and_then(Value::as_str)?.to_owned();
    let description = val
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let homepage = val.get("homepage").and_then(Value::as_str).map(str::to_owned);
    let license = extract_license(val);
    let notes = extract_string_or_array(val.get("notes"));

    let (resolved_arch, download_urls, hashes) = extract_arch_downloads(val, arch);

    Some(PackageRow {
        name: name.to_owned(),
        bucket: bucket.to_owned(),
        latest_version: version,
        installed_version: None,
        description,
        homepage,
        license,
        architecture: resolved_arch,
        download_urls,
        hashes,
        notes,
        is_held: false,
        is_global: false,
        manifest_path: path.to_string_lossy().into_owned(),
    })
}

fn extract_arch_downloads(val: &Value, preferred: &str) -> (String, Vec<String>, Vec<String>) {
    if let Some(arch_obj) = val.get("architecture").and_then(Value::as_object) {
        let fallback_order = match preferred {
            "arm64" => ["arm64", "64bit", "32bit"],
            "32bit" => ["32bit", "64bit", "arm64"],
            _ => ["64bit", "32bit", "arm64"],
        };
        for candidate in fallback_order {
            if let Some(section) = arch_obj.get(candidate) {
                let urls = extract_string_or_array(section.get("url"));
                if !urls.is_empty() {
                    let hashes = extract_string_or_array(section.get("hash"));
                    return (candidate.to_owned(), urls, hashes);
                }
            }
        }
    }
    let urls = extract_string_or_array(val.get("url"));
    let hashes = extract_string_or_array(val.get("hash"));
    (preferred.to_owned(), urls, hashes)
}

fn extract_license(val: &Value) -> Option<String> {
    let lic = val.get("license")?;
    if let Some(s) = lic.as_str() {
        return Some(s.to_owned());
    }
    lic.get("identifier")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn extract_string_or_array(val: Option<&Value>) -> Vec<String> {
    let Some(v) = val else {
        return Vec::new();
    };
    if let Some(s) = v.as_str() {
        return vec![s.to_owned()];
    }
    if let Some(arr) = v.as_array() {
        return arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    Vec::new()
}

fn read_git_origin_url(bucket_root: &Path) -> Option<String> {
    let config = fs::read_to_string(bucket_root.join(".git").join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_origin = trimmed.eq_ignore_ascii_case("[remote \"origin\"]");
        } else if in_origin {
            if let Some(rest) = trimmed.strip_prefix("url") {
                if let Some((_, url)) = rest.split_once('=') {
                    return Some(url.trim().to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_architecture_manifest_urls_and_hashes() {
        let json = r#"{
            "version": "0.7.0",
            "description": "Windows native system monitor",
            "homepage": "https://github.com/sakiko999/Argus",
            "license": { "identifier": "MIT" },
            "architecture": {
                "64bit": {
                    "url": "https://github.com/sakiko999/Argus/releases/download/v0.7.0/argus-x64.zip",
                    "hash": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                },
                "arm64": {
                    "url": "https://github.com/sakiko999/Argus/releases/download/v0.7.0/argus-arm64.zip",
                    "hash": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            }
        }"#;
        let val: Value = serde_json::from_str(json).unwrap();
        let row =
            parse_manifest_value("argus", "scoop-overlay", Path::new("argus.json"), &val, "64bit")
                .unwrap();
        assert_eq!(row.latest_version, "0.7.0");
        assert_eq!(row.license.as_deref(), Some("MIT"));
        assert_eq!(row.download_urls.len(), 1);
        assert!(row.download_urls[0].ends_with("argus-x64.zip"));
        assert_eq!(row.hashes.len(), 1);
    }
}
