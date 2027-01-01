//! The preview uses the same projection, controls, download sampler and action
//! types as Windows. It never constructs an Engine or runs any package command.
use crate::{
    catalog::{Inventories, command, global_tools},
    millis,
};
use scoop_engine::{
    Action, Backend, Bucket, CacheFile, Catalog, Download, DownloadState, Environment, Installed,
    Instance, Inventory, ManagerId, Mode, Package, Phase, Progress, Record, Request, Settings,
    Task,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
};

#[derive(Deserialize)]
struct Examples {
    scoop: Vec<App>,
    other: BTreeMap<ManagerId, Registry>,
}
#[derive(Deserialize)]
struct App {
    name: String,
    latest: String,
    current: Option<String>,
    bucket: String,
    description: String,
    homepage: Option<String>,
    license: Option<String>,
    cache: u64,
}
#[derive(Deserialize)]
struct Registry {
    version: String,
    root: Option<PathBuf>,
    bin: Option<PathBuf>,
    packages: Vec<Tool>,
}
#[derive(Deserialize)]
struct Tool {
    id: String,
    name: String,
    latest: String,
    description: String,
    current: Option<String>,
}

#[derive(Default)]
pub struct Demo {
    pub offers: Inventories,
    next: u64,
    transfer: Option<PreviewTransfer>,
}

/// The engine snapshots the effective downloader when it dequeues a task.
/// A settings change applies to the next job, even during verification.
struct PreviewTransfer {
    transport: &'static str,
    via_proxy: bool,
    mdm_connections: Option<u64>,
    next_chunk: usize,
}

impl PreviewTransfer {
    fn plan(request: &Request, settings: &Settings) -> Option<Self> {
        if !matches!(request.manager, ManagerId::Scoop | ManagerId::Winget)
            || !matches!(
                request.action,
                Action::Download { .. } | Action::Install { .. } | Action::Update { .. }
            )
        {
            return None;
        }
        let id = request.action.package_id()?.to_ascii_lowercase();
        let via_proxy = settings.ghproxy_enabled
            && ["git", "powertoys", "hexyl", "githubdesktop", "ripgrep"]
                .iter()
                .any(|v| id.ends_with(v));
        let transport = match settings.backend {
            Backend::Native if via_proxy => "curl",
            Backend::Native => return None,
            _ if settings.mode == Mode::Ipc => "MDM IPC",
            _ => "MDM CLI",
        };
        Some(Self {
            transport,
            via_proxy,
            mdm_connections: (settings.backend != Backend::Native)
                .then_some(settings.connections.into()),
            next_chunk: 0,
        })
    }

    fn advance(&mut self, job: &mut Task, now: u64) -> bool {
        const CHUNKS: &[u64] = &[1, 2, 4, 3, 5, 2, 1, 3, 3, 5, 4, 2, 1, 3, 4, 5];
        let total = CHUNKS.iter().sum::<u64>() * 1_048_576;
        let Some(file) = job.downloads.front_mut() else {
            job.logs.push_back(format!(
                "Downloader · {}{}",
                self.transport,
                if self.via_proxy { " · GHProxy" } else { "" }
            ));
            let id = job.request.action.package_id().unwrap_or_default();
            let name = format!("{}-x64.zip", id.rsplit('/').next().unwrap_or(id));
            job.downloads
                .push_front(Download::new(1, name, self.transport, self.via_proxy));
            job.phase = Phase::Downloading;
            return false;
        };
        if let Some(&value) = CHUNKS.get(self.next_chunk) {
            self.next_chunk += 1;
            let chunk = value * 1_048_576;
            let elapsed = now.saturating_sub(file.started + file.elapsed).max(1);
            file.record(Progress {
                // The curl preview only learns the file length at verification.
                total: self.mdm_connections.map(|_| total),
                downloaded: file.progress.as_ref().map_or(0, |p| p.downloaded) + chunk,
                speed: Some(chunk * 1000 / elapsed),
                connections: self.mdm_connections,
            });
        } else if file.state == DownloadState::Downloading {
            file.verifying(Some(total));
            job.phase = Phase::Running;
        } else {
            file.transition(DownloadState::Verified);
            return true;
        }
        job.progress.clone_from(&file.progress);
        false
    }
}

fn path(instance: &Instance, id: &str, manager: ManagerId) -> PathBuf {
    if manager == ManagerId::Cargo {
        return instance.bin.clone();
    }
    let extra = if manager == ManagerId::Pnpm {
        "ab12\\node_modules\\"
    } else {
        ""
    };
    format!(
        "{}\\{}{}",
        instance.root.display(),
        extra,
        id.replace('/', "\\")
    )
    .into()
}

impl Demo {
    pub fn load(&mut self) -> (Catalog, Inventories) {
        let fixtures: Examples =
            serde_json::from_str(include_str!("../fixtures/demo.json")).expect("valid demo data");
        let mut env = Environment::default();
        let root = r"C:\Users\Pilot\scoop";
        env.root = root.into();
        env.cache = format!(r"{root}\cache").into();
        env.config = r"C:\Users\Pilot\.config\scoop\config.json".into();
        env.global = r"C:\ProgramData\scoop".into();
        env.arch = "64bit".into();
        env.powershell = Some(r"C:\Program Files\PowerShell\7\pwsh.exe".into());
        env.mdm = Some(format!(r"{root}\shims\misterdownloadmanager-cli.exe").into());
        env.scoop_version = Some("0.5.3".into());
        env.windows = true;
        env.tools = [
            (
                ManagerId::Scoop,
                format!(r"{root}\apps\scoop\current\bin\scoop.ps1").into(),
            ),
            (
                ManagerId::Winget,
                r"C:\Users\Pilot\AppData\Local\Microsoft\WindowsApps\winget.exe".into(),
            ),
            (
                ManagerId::Windows,
                r"C:\Windows\System32\msiexec.exe".into(),
            ),
            (ManagerId::Npm, r"C:\Program Files\nodejs\npm.cmd".into()),
            (
                ManagerId::Pnpm,
                r"C:\Users\Pilot\AppData\Local\pnpm\pnpm.exe".into(),
            ),
            (ManagerId::Bun, r"C:\Users\Pilot\.bun\bin\bun.exe".into()),
            (
                ManagerId::Cargo,
                r"C:\Users\Pilot\.cargo\bin\cargo.exe".into(),
            ),
        ]
        .into();
        let mut cache = vec![];
        let now = millis();
        let mut packages = vec![];
        for (i, app) in fixtures.scoop.into_iter().enumerate() {
            let App {
                name,
                bucket,
                current,
                latest,
                cache: bytes,
                description,
                homepage,
                license,
            } = app;
            let global = name == "sudo";
            let mut p = Package::default();
            p.id = format!("{bucket}/{name}{}", if global { "@global" } else { "" });
            p.arch = if global { "32bit" } else { "64bit" }.into();
            p.supported = true;
            p.description = description;
            p.homepage = homepage;
            p.license = license;
            p.modified = now.saturating_sub((i as u64 * 7 % 31) * 86400000);
            p.manifest = format!(r"{root}\buckets\{bucket}\bucket\{name}.json").into();
            if matches!(name.as_str(), "git" | "nodejs-lts" | "python") {
                p.depends.push("7zip".into())
            }
            if name == "git" {
                p.notes
                    .push("git config --global user.name \"Your Name\"".into());
            }
            if let Some(version) = current {
                let previous = match name.as_str() {
                    "git" => vec!["2.50.1".into(), "2.49.0".into()],
                    "vscode" => vec!["1.103.1".into()],
                    _ => vec![],
                };
                for (j, v) in std::iter::once(&version).chain(&previous).enumerate() {
                    if bytes > 0 {
                        cache.push(CacheFile {
                            file: format!("{name}#{v}#{i:04x}{j:02}.zip"),
                            app: name.clone(),
                            version: v.to_owned(),
                            size: bytes,
                            modified: p.modified,
                        });
                    }
                }
                p.updatable = version != latest;
                let base = if global {
                    r"C:\ProgramData\scoop"
                } else {
                    root
                };
                p.installed = Some(Installed {
                    version,
                    updated: p.modified,
                    held: bucket == "versions",
                    global,
                    location: format!(r"{base}\apps\{name}\current").into(),
                    previous,
                    broken: false,
                });
            }
            p.bucket = bucket;
            p.name = name;
            p.latest = Some(latest);
            packages.push(p)
        }
        let buckets = ["main", "extras", "versions", "java"]
            .into_iter()
            .map(|name| Bucket {
                name: name.into(),
                source: Some(format!("https://github.com/ScoopInstaller/{name}.git")),
                count: packages.iter().filter(|p| p.bucket == name).count(),
                path: format!(r"{root}\buckets\{name}").into(),
                updated: now,
            })
            .collect();
        let catalog = Catalog {
            environment: env,
            packages,
            buckets,
            cache,
            warnings: vec![],
            scanned_at: now,
            elapsed_ms: 18,
        };
        let mut inventories = Inventories::new();
        for (manager, registry) in fixtures.other {
            let instance = registry.root.zip(registry.bin).map(|(root, bin)| Instance {
                key: format!("preview-{}", manager.id()),
                root_key: root.display().to_string(),
                bin_key: bin.display().to_string(),
                root,
                bin,
                registry: Some(
                    if manager == ManagerId::Cargo {
                        "crates.io"
                    } else {
                        "https://registry.npmjs.org/"
                    }
                    .into(),
                ),
            });
            let mut inv = Inventory {
                instance,
                version: registry.version,
                supports_pins: manager == ManagerId::Winget,
                checked_at: now,
                ..Inventory::default()
            };
            let mut offers = inv.clone();
            for app in registry.packages {
                let info = Record {
                    id: app.id,
                    name: app.name,
                    version: app.latest,
                    description: app.description,
                    ..Record::default()
                };
                if let Some(version) = app.current {
                    let available = (!global_tools(manager) && info.version != version)
                        .then(|| info.version.clone());
                    let location = inv
                        .instance
                        .as_ref()
                        .map(|inst| path(inst, &info.id, manager));
                    inv.packages.push(Record {
                        version,
                        available,
                        location,
                        ..info.clone()
                    });
                }
                offers.packages.push(info);
            }
            self.offers.insert(manager, offers);
            inventories.insert(manager, inv);
        }
        let desktop = Inventory {
            checked_at: now,
            packages: [("Willow Notes", false), ("Willow Reader", true)]
                .into_iter()
                .map(|(name, broken)| Record {
                    name: name.into(),
                    id: name.into(),
                    version: "3.2.1".into(),
                    description: "Willow Studio".into(),
                    location: Some(format!(r"C:\Users\Pilot\AppData\Local\Programs\{name}").into()),
                    program: Some(scoop_engine::WindowsProgram::example(name, broken)),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        self.offers.insert(ManagerId::Windows, desktop.clone());
        inventories.insert(ManagerId::Windows, desktop);
        (catalog, inventories)
    }
    pub fn check(&self, inventories: &mut Inventories, manager: ManagerId) {
        if let Some(inv) = inventories.get_mut(&manager) {
            for p in &mut inv.packages {
                if let Some(other) = self.offer(manager, &p.id) {
                    p.available = (other.version != p.version && p.pin.is_none())
                        .then(|| other.version.clone());
                    p.version_checked = true;
                }
            }
            inv.checked_at = millis();
        }
    }
    fn offer(&self, m: ManagerId, id: &str) -> Option<&Record> {
        self.offers
            .get(&m)?
            .packages
            .iter()
            .find(|row| row.id == id)
    }
    pub fn search(&self, m: ManagerId, term: &str) -> Inventory {
        let mut items = self.offers.get(&m).cloned().unwrap_or_default();
        let needle = term.to_lowercase();
        items.packages.retain(|p| {
            if m == ManagerId::Bun {
                p.id.to_lowercase() == needle
            } else {
                [&p.id, &p.name, &p.description]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&needle))
            }
        });
        items
    }
    pub fn enqueue(&mut self, jobs: &mut VecDeque<Task>, batch: Vec<Request>) {
        for req in batch {
            self.next += 1;
            let mut job = Task::new(self.next, req);
            job.logs.push_back(format!("> {}", command(&job.request)));
            jobs.push_front(job);
        }
    }
    pub fn cancel(&mut self, job: &mut Task) {
        if job.phase.active() {
            if job.phase != Phase::Queued {
                self.transfer = None;
            }
            job.phase = Phase::Cancelled;
            job.finished = Some(millis());
            if let Some(d) = job.downloads.front_mut() {
                d.transition(DownloadState::Cancelled);
                job.progress.clone_from(&d.progress);
            }
        }
    }
    /// Advance one simulated job. The native queue remains serial even when
    /// checking a batch with several independent global package installations.
    pub fn advance(&mut self, job: &mut Task, settings: &Settings) -> bool {
        if !job.phase.active() {
            return false;
        }
        let now = millis();
        if job.phase == Phase::Queued {
            self.transfer = PreviewTransfer::plan(&job.request, settings);
            job.phase = Phase::Running;
            job.started = Some(now);
            job.logs.push_front(
                if settings.language == scoop_engine::Language::Zh {
                    "交互预览 · 不会修改本机"
                } else {
                    "Preview · No changes to this computer"
                }
                .into(),
            );
            return false;
        }
        if let Some(transfer) = &mut self.transfer
            && !transfer.advance(job, now)
        {
            return false;
        }
        self.transfer = None;
        job.phase = Phase::Succeeded;
        job.finished = Some(now);
        job.logs.push_back(
            if settings.language == scoop_engine::Language::Zh {
                "预览操作已完成"
            } else {
                "Preview operation completed"
            }
            .into(),
        );
        true
    }

    pub fn apply(&self, req: &Request, catalog: &mut Catalog, inventories: &mut Inventories) {
        let now = millis();
        catalog.scanned_at = now;
        let manager = req.manager;
        let action = &req.action;
        if manager != ManagerId::Scoop {
            let Some(id) = action.package_id() else {
                return;
            };
            let Some(inv) = inventories.get_mut(&manager) else {
                return;
            };
            let Some(item) = self.offer(manager, id) else {
                return;
            };
            match action {
                Action::Uninstall { .. } => inv.packages.retain(|p| p.id != id),
                Action::Install { .. } | Action::Update { .. } => {
                    inv.packages.retain(|p| p.id != id);
                    let location = inv.instance.as_ref().map(|inst| path(inst, id, manager));
                    inv.packages.push(Record {
                        location,
                        ..item.clone()
                    });
                }
                Action::Hold { .. } | Action::Unhold { .. } => {
                    if let Some(record) = inv.packages.iter_mut().find(|p| p.id == id) {
                        record.pin =
                            matches!(action, Action::Hold { .. }).then(|| "Blocking".into());
                        record.available = (record.pin.is_none() && record.version != item.version)
                            .then(|| item.version.clone());
                    }
                }
                _ => {}
            }
            return;
        }
        match action {
            Action::AddBucket { name, url } => catalog.buckets.push(Bucket {
                name: name.clone(),
                source: url.clone(),
                updated: now,
                path: catalog.environment.root.join("buckets").join(name),
                count: 0,
            }),
            Action::RemoveBucket { name } => {
                catalog.buckets.retain(|b| &b.name != name);
                catalog.packages.retain_mut(|p| {
                    if &p.bucket != name {
                        return true;
                    }
                    p.updatable = false;
                    p.latest = None;
                    p.installed.is_some()
                });
            }
            Action::ClearCache { files } => catalog.cache.retain(|f| !files.contains(f)),
            Action::Sync => catalog.buckets.iter_mut().for_each(|b| b.updated = now),
            _ => {
                let Some(id) = action.package_id() else {
                    return;
                };
                let Some(p) = catalog.packages.iter_mut().find(|p| p.id == id) else {
                    return;
                };
                let latest = p.latest.clone().unwrap_or_default();
                match action {
                    Action::Install { .. } => {
                        p.installed = Some(Installed {
                            version: latest,
                            held: false,
                            global: false,
                            updated: now,
                            location: format!(
                                r"{}\apps\{}\current",
                                catalog.environment.root.display(),
                                p.name
                            )
                            .into(),
                            previous: vec![],
                            broken: false,
                        });
                    }
                    Action::Uninstall { .. } => p.installed = None,
                    Action::Download { .. } => {
                        let file = format!("{}#{latest}#demo.zip", p.name);
                        if !catalog.cache.iter().any(|f| f.file == file) {
                            catalog.cache.push(CacheFile {
                                file,
                                app: p.name.clone(),
                                version: latest,
                                modified: now,
                                size: 48 * 1_048_576,
                            });
                        }
                    }
                    _ => {
                        if let Some(i) = &mut p.installed {
                            match action {
                                Action::Hold { .. } => i.held = true,
                                Action::Unhold { .. } => i.held = false,
                                Action::Cleanup { .. } => i.previous.clear(),
                                Action::Update { .. } | Action::Reset { .. } => {
                                    let next = if let Action::Reset { version, .. } = action {
                                        version.clone().unwrap_or_else(|| i.version.clone())
                                    } else {
                                        latest
                                    };
                                    i.previous.retain(|v| v != &next);
                                    if i.version != next {
                                        i.previous
                                            .insert(0, std::mem::replace(&mut i.version, next))
                                    }
                                    i.updated = now;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                p.updatable = p
                    .installed
                    .as_ref()
                    .is_some_and(|i| p.latest.as_ref().is_some_and(|v| &i.version != v));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(id: &str) -> Request {
        Action::Install { id: id.into() }.on(ManagerId::Scoop)
    }

    #[test]
    fn changing_backend_preserves_the_current_download_and_affects_the_next_job() {
        let mut demo = Demo::default();
        let mdm = Settings {
            backend: Backend::Mdm,
            mode: Mode::Ipc,
            connections: 23,
            ..Default::default()
        };
        let native = Settings {
            backend: Backend::Native,
            ghproxy_enabled: false,
            ..Default::default()
        };
        let mut job = Task::new(1, install("extras/blender"));
        for _ in 0..3 {
            assert!(!demo.advance(&mut job, &mdm));
        }
        assert_eq!(job.phase, Phase::Downloading);
        let mut verified_size = None;
        for _ in 0..24 {
            if demo.advance(&mut job, &native) {
                break;
            }
            let file = &job.downloads[0];
            assert_eq!(file.transport, "MDM IPC");
            let p = file.progress.as_ref().unwrap();
            assert_eq!(p.total, Some(48 * 1_048_576));
            if file.state == DownloadState::Downloading {
                assert_eq!(p.connections, Some(23));
            } else if file.state == DownloadState::Verifying {
                verified_size = Some(p.downloaded);
            }
        }
        assert_eq!(verified_size, Some(48 * 1_048_576));
        assert_eq!(job.phase, Phase::Succeeded);
        assert_eq!(job.downloads[0].state, DownloadState::Verified);
        let mut next = Task::new(2, install("extras/blender"));
        assert!(!demo.advance(&mut next, &native));
        assert!(demo.advance(&mut next, &mdm));
        assert!(next.downloads.is_empty());
    }

    #[test]
    fn switching_off_ghproxy_keeps_curl_indeterminate_until_verification() {
        let mut demo = Demo::default();
        let proxy = Settings {
            backend: Backend::Native,
            ghproxy_enabled: true,
            ..Default::default()
        };
        let mut job = Task::new(1, install("main/git"));
        assert!(!demo.advance(&mut job, &proxy));
        assert!(!demo.advance(&mut job, &proxy));
        let changed = Settings {
            ghproxy_enabled: false,
            ..Default::default()
        };
        assert!(!demo.advance(&mut job, &changed));
        let file = &job.downloads[0];
        assert!(file.via_proxy);
        assert_eq!(file.transport, "curl");
        let p = file.progress.as_ref().unwrap();
        assert_eq!((p.total, p.connections), (None, None));
        for _ in 0..24 {
            if demo.advance(&mut job, &changed) {
                break;
            }
        }
        let p = job.progress.unwrap();
        assert_eq!(p.total, Some(p.downloaded));
        assert_eq!(job.downloads[0].state, DownloadState::Verified);
    }

    #[test]
    fn cancellation_only_stops_the_selected_job_and_clears_its_live_speed() {
        let mut demo = Demo::default();
        let settings = Settings::default();
        let mut running = Task::new(1, install("main/git"));
        let mut waiting = Task::new(2, install("extras/blender"));
        for _ in 0..3 {
            assert!(!demo.advance(&mut running, &settings));
        }
        demo.cancel(&mut waiting);
        assert_eq!(waiting.phase, Phase::Cancelled);
        assert!(!demo.advance(&mut running, &settings));
        assert!(running.progress.as_ref().unwrap().speed.is_some());
        let before = running.progress.as_ref().unwrap().downloaded;
        demo.cancel(&mut running);
        assert!(!demo.advance(&mut running, &settings));
        assert_eq!(running.phase, Phase::Cancelled);
        assert_eq!(running.downloads[0].state, DownloadState::Cancelled);
        let p = running.progress.unwrap();
        assert_eq!((p.speed, p.downloaded), (None, before));
        assert!(!running.downloads[0].samples().is_empty());
    }

    #[test]
    fn independent_global_tools_and_sequential_transfers() {
        let mut demo = Demo::default();
        let (mut catalog, mut inv) = demo.load();
        let mut jobs = VecDeque::new();
        let git = Action::Update {
            id: "main/git".into(),
        }
        .on(ManagerId::Scoop);
        let remove = Action::Uninstall {
            id: "typescript".into(),
        }
        .on(ManagerId::Pnpm);
        demo.enqueue(&mut jobs, vec![git, remove]);
        for _ in 0..32 {
            let Some(job) = jobs.iter_mut().rev().find(|j| j.phase.active()) else {
                break;
            };
            if demo.advance(job, &Settings::default()) {
                demo.apply(&job.request, &mut catalog, &mut inv)
            }
        }
        assert!(jobs.iter().all(|j| j.phase == Phase::Succeeded));
        assert_eq!(jobs[1].downloads[0].state, DownloadState::Verified);
        assert!(!catalog.package("main/git").unwrap().updatable);
        for (id, exists) in [
            (ManagerId::Npm, true),
            (ManagerId::Bun, true),
            (ManagerId::Pnpm, false),
        ] {
            assert_eq!(
                inv[&id].packages.iter().any(|r| r.id == "typescript"),
                exists
            )
        }
    }
}
