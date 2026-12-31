use crate::{
    CacheFile, Environment, cache, millis, modified, now, read_json, valid_name, version,
    web_address,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub version: String,
    pub held: bool,
    pub global: bool,
    pub updated: u64,
    pub location: PathBuf,
    pub previous: Vec<String>,
    pub broken: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub id: String,
    pub name: String,
    pub bucket: String,
    pub latest: Option<String>,
    pub arch: String,
    pub supported: bool,
    pub installed: Option<Installed>,
    pub updatable: bool,
    pub description: String,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub depends: Vec<String>,
    pub notes: Vec<String>,
    pub manifest: PathBuf,
    pub modified: u64,
    #[serde(skip)]
    pub(crate) downloads: Vec<(String, String)>,
}

impl Package {
    pub fn global(&self) -> bool {
        self.installed.as_ref().is_some_and(|i| i.global)
    }
    pub fn held(&self) -> bool {
        self.installed.as_ref().is_some_and(|i| i.held)
    }
    pub fn target(&self) -> String {
        format!("{}/{}", self.bucket, self.name)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    pub name: String,
    pub source: Option<String>,
    pub count: usize,
    pub updated: u64,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub environment: Environment,
    pub packages: Vec<Package>,
    pub buckets: Vec<Bucket>,
    pub cache: Vec<CacheFile>,
    pub warnings: Vec<String>,
    pub scanned_at: u64,
    pub elapsed_ms: u64,
}

impl Catalog {
    pub fn package(&self, id: &str) -> Option<&Package> {
        self.packages.iter().find(|p| p.id == id)
    }
}

struct Local {
    name: String,
    bucket: String,
    arch: String,
    meta: Installed,
    manifest: PathBuf,
    value: Value,
}

struct Cached {
    stamp: SystemTime,
    size: u64,
    manifest: Value,
    generation: u64,
}

#[derive(Default)]
pub struct Scanner {
    parsed: HashMap<PathBuf, Cached>,
    generation: u64,
}

fn field<'a>(value: &'a Value, key: &str, arch: &str) -> &'a Value {
    let specific = &value["architecture"][arch][key];
    if specific.is_null() {
        &value[key]
    } else {
        specific
    }
}

fn strings(value: &Value) -> Vec<String> {
    match value {
        Value::String(value) => vec![value.clone()],
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn package(
    name: &str,
    bucket: &str,
    path: &Path,
    value: &Value,
    timestamp: u64,
    local: Option<&Local>,
    env: &Environment,
) -> Package {
    let requested = local.map_or(&env.arch, |i| &i.arch).as_str();
    // Scoop also applies its Windows 10/11 emulation fallback to manifests
    // with a single generic URL (and no architecture object).
    let arch = if requested == "arm64" && value["architecture"]["arm64"].is_null() {
        env.arm_fallback
    } else {
        requested
    };
    let urls = strings(field(value, "url", arch));
    let hashes = strings(field(value, "hash", arch));
    let supported = urls.iter().any(|url| !url.is_empty());
    // A cookie, script-resolved address or uneven hash list requires Scoop itself.
    let downloads = if hashes.len() == urls.len() && value["cookie"].is_null() {
        urls.into_iter().zip(hashes).collect()
    } else {
        Vec::new()
    };
    let latest = text(&value["version"]);
    let installed = local.map(|local| local.meta.clone());
    let updatable = installed
        .as_ref()
        .zip(latest.as_ref())
        .is_some_and(|(i, v)| {
            supported && !i.broken && version::updatable(&i.version, v, env.force, env.nightly)
        });
    let suffix = if installed.as_ref().is_some_and(|i| i.global) {
        "@global"
    } else {
        ""
    };
    let license = &value["license"];
    Package {
        id: format!("{bucket}/{name}{suffix}").to_ascii_lowercase(),
        name: name.into(),
        bucket: bucket.into(),
        latest,
        arch: arch.into(),
        supported,
        installed,
        updatable,
        description: text(&value["description"]).unwrap_or_default(),
        homepage: text(&value["homepage"]).filter(|s| web_address(s).is_some()),
        license: text(license).or_else(|| text(&license["identifier"])),
        notes: strings(field(value, "notes", arch)),
        depends: strings(field(value, "depends", arch)),
        manifest: path.to_owned(),
        modified: timestamp,
        downloads,
    }
}

fn entries(path: &Path, warnings: &mut Vec<String>) -> Vec<fs::DirEntry> {
    match fs::read_dir(path) {
        Ok(entries) => {
            let mut items: Vec<_> = entries.filter_map(Result::ok).collect();
            items.sort_unstable_by_key(|e| e.file_name());
            items
        }
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                warnings.push(format!("{}: {err}", path.display()));
            }
            Vec::new()
        }
    }
}

fn metadata_file(dir: &Path, kind: &str) -> PathBuf {
    let current = dir.join(format!("scoop-{kind}.json"));
    if current.is_file() {
        current
    } else {
        dir.join(format!("{kind}.json"))
    }
}

fn installed(
    env: &Environment,
    warnings: &mut Vec<String>,
) -> BTreeMap<(String, String), Vec<Local>> {
    let mut records = BTreeMap::new();
    for (root, global) in [(&env.root, false), (&env.global, true)] {
        if global && env.root == env.global {
            continue;
        }
        for app in entries(&root.join("apps"), warnings) {
            let name = app.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("scoop") || !valid_name(&name) || !app.path().is_dir() {
                continue;
            }
            let current = app.path().join("current");
            let mut versions: Vec<_> = entries(&app.path(), warnings)
                .into_iter()
                .filter_map(|entry| {
                    let dir = entry.path();
                    let v = entry.file_name().into_string().ok()?;
                    if v == "current" || v.starts_with('_') && v.contains(".old") || !dir.is_dir() {
                        return None;
                    }
                    let date = modified(&metadata_file(&dir, "install"));
                    (date > 0).then_some((date, v))
                })
                .collect();
            versions.sort_unstable_by(|a, b| b.cmp(a));
            let location = if !env.no_junction && metadata_file(&current, "manifest").is_file() {
                current.clone()
            } else if let Some((_, v)) = versions.first() {
                app.path().join(v)
            } else if current.is_dir() {
                current.clone()
            } else {
                warnings.push(format!(
                    "{}: installation metadata unavailable",
                    app.path().display()
                ));
                continue;
            };
            let manifest = metadata_file(&location, "manifest");
            let install = metadata_file(&location, "install");
            let value = read_json(&manifest).unwrap_or_default();
            let info = read_json(&install).unwrap_or_default();
            let broken = value["version"].as_str().is_none() || !info.is_object();
            let mut version = text(&value["version"]).unwrap_or_else(|| "?".into());
            if version == "nightly" {
                let target = fs::read_link(&location).unwrap_or_else(|_| location.clone());
                if let Some(v) = target
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|v| v.starts_with("nightly-"))
                {
                    version = v.into();
                }
            }
            let bucket = text(&info["bucket"]).unwrap_or_else(|| {
                if info["url"].is_string() {
                    "local".into()
                } else {
                    "main".into()
                }
            });
            let arch = text(&info["architecture"]).unwrap_or_else(|| env.arch.clone());
            let previous = versions
                .into_iter()
                .map(|(_, v)| v)
                .filter(|v| v != &version)
                .collect();
            let meta = Installed {
                global,
                held: info["hold"].as_bool().unwrap_or(false),
                updated: modified(&install).max(modified(&manifest)),
                version,
                location,
                previous,
                broken,
            };
            let key = (bucket.to_ascii_lowercase(), name.to_ascii_lowercase());
            records.entry(key).or_insert_with(Vec::new).push(Local {
                name,
                bucket,
                arch,
                meta,
                manifest,
                value,
            });
        }
    }
    records
}

fn origin(path: &Path) -> Option<String> {
    let data = fs::read_to_string(path.join(".git/config")).ok()?;
    let mut origin = false;
    for line in data.lines().map(str::trim) {
        if line.starts_with('[') {
            origin = line.eq_ignore_ascii_case("[remote \"origin\"]");
        } else if origin
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            // No embedded private Git credentials in the desktop UI or export.
            let mut url = url::Url::parse(value.trim()).ok()?;
            if !matches!(url.scheme(), "http" | "https") {
                return None;
            }
            url.set_password(None).ok()?;
            url.set_username("").ok()?;
            url.set_query(None);
            url.set_fragment(None);
            return Some(url.into());
        }
    }
    None
}

fn manifests(dir: &Path, warnings: &mut Vec<String>, result: &mut Vec<fs::DirEntry>) {
    for item in entries(dir, warnings) {
        let Ok(kind) = item.file_type() else { continue };
        let path = item.path();
        if kind.is_dir() && !item.file_name().to_string_lossy().starts_with('.') {
            manifests(&path, warnings, result);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            result.push(item);
        }
    }
}

impl Scanner {
    fn parse(&mut self, path: &Path, meta: &fs::Metadata) -> std::io::Result<&Value> {
        let stamp = meta.modified()?;
        let size = meta.len();
        let slot = self
            .parsed
            .entry(path.to_owned())
            .or_insert_with(|| Cached {
                size: 0,
                stamp: SystemTime::UNIX_EPOCH,
                manifest: Value::Null,
                generation: 0,
            });
        if slot.stamp != stamp || slot.size != size {
            let mut manifest = read_json(path)?;
            // Discard autoupdate patterns and installer scripts between scans.
            if let Some(fields) = manifest.as_object_mut() {
                fields.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "version"
                            | "architecture"
                            | "description"
                            | "license"
                            | "homepage"
                            | "url"
                            | "hash"
                            | "depends"
                            | "notes"
                            | "cookie"
                    )
                });
            }
            slot.stamp = stamp;
            slot.size = size;
            slot.manifest = manifest;
        }
        slot.generation = self.generation;
        Ok(&slot.manifest)
    }

    pub(crate) fn discover(&mut self, settings: &crate::Settings) -> Catalog {
        let environment = Environment::discover(settings);
        if settings.enabled(crate::ManagerId::Scoop) {
            return self.scan(environment);
        }
        // Keep environment detection available so the user can re-enable Scoop
        // without enumerating its manifests, installations, or cache.
        self.parsed.clear();
        Catalog {
            environment,
            packages: Vec::new(),
            buckets: Vec::new(),
            cache: Vec::new(),
            warnings: Vec::new(),
            scanned_at: now(),
            elapsed_ms: 0,
        }
    }

    pub fn scan(&mut self, environment: Environment) -> Catalog {
        let started = Instant::now();
        self.generation += 1;
        let mut warnings = Vec::new();
        let mut locals = installed(&environment, &mut warnings);
        let mut buckets = Vec::new();
        let mut packages = Vec::new();
        for entry in entries(&environment.root.join("buckets"), &mut warnings) {
            let path = entry.path();
            let bucket = entry.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || !valid_name(&bucket) {
                continue;
            }
            let root = if path.join("bucket").is_dir() {
                path.join("bucket")
            } else {
                path.clone()
            };
            let mut files = Vec::new();
            manifests(&root, &mut warnings, &mut files);
            let mut count = 0;
            let mut seen = std::collections::HashSet::new();
            for file in files {
                let file_path = file.path();
                let Some(name) = file_path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .filter(|s| valid_name(s))
                else {
                    continue;
                };
                let Ok(meta) = file.metadata() else {
                    continue;
                };
                let stamp = meta.modified().map(millis).unwrap_or_default();
                let data = match self.parse(&file_path, &meta) {
                    Ok(data) if data["version"].is_string() => data,
                    Ok(_) => {
                        warnings.push(format!("{}: missing version", file_path.display()));
                        continue;
                    }
                    Err(err) => {
                        warnings.push(format!("{}: {err}", file_path.display()));
                        continue;
                    }
                };
                let key = (bucket.to_ascii_lowercase(), name.to_ascii_lowercase());
                if !seen.insert(key.1.clone()) {
                    warnings.push(format!("{}: duplicate package", file_path.display()));
                    continue;
                }
                count += 1;
                if let Some(installs) = locals.remove(&key) {
                    for install in installs {
                        packages.push(package(
                            name,
                            &bucket,
                            &file_path,
                            data,
                            stamp,
                            Some(&install),
                            &environment,
                        ));
                    }
                } else {
                    packages.push(package(
                        name,
                        &bucket,
                        &file_path,
                        data,
                        stamp,
                        None,
                        &environment,
                    ));
                }
            }
            let updated = modified(&path.join(".git/FETCH_HEAD"))
                .max(modified(&path.join(".git/index")))
                .max(modified(&root));
            buckets.push(Bucket {
                name: bucket,
                source: origin(&path),
                count,
                updated,
                path,
            });
        }
        // Deleted buckets, local manifests and manually installed packages still
        // belong to the inventory even if no update candidate can be trusted.
        for local in locals.into_values().flatten() {
            let mut item = package(
                &local.name,
                &local.bucket,
                &local.manifest,
                &local.value,
                local.meta.updated,
                Some(&local),
                &environment,
            );
            item.latest = None;
            item.updatable = false;
            packages.push(item);
        }
        self.parsed
            .retain(|_, entry| entry.generation == self.generation);
        let cache = cache::scan(&environment.cache);
        Catalog {
            environment,
            packages,
            buckets,
            cache,
            warnings,
            scanned_at: now(),
            elapsed_ms: started.elapsed().as_millis() as u64,
        }
    }
}
