mod cleanup;
use crate::{
    Catalog, Download, DownloadState, Inventory, ManagerId, Request, Scanner, Settings, SpeedPoint,
    leftovers::{self, Report, Subject},
    managers::{self, Index, PackageSource, ReadScope},
    mdm::{Event, Progress},
    now,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Queued,
    Running,
    Downloading,
    Cancelling,
    Succeeded,
    Failed,
    Cancelled,
}

impl Phase {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Running | Self::Downloading | Self::Cancelling
        )
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: u64,
    pub request: Request,
    pub phase: Phase,
    pub created: u64,
    pub started: Option<u64>,
    pub finished: Option<u64>,
    pub progress: Option<Progress>,
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub downloads: VecDeque<Download>,
    pub error: Option<String>,
    pub logs: VecDeque<String>,
    #[serde(skip)]
    pub leftovers: Option<Arc<Report>>,
    #[serde(skip)]
    removal: Option<Subject>,
    #[serde(skip)]
    pub scan_after_uninstall: bool,
}

impl Task {
    pub fn new(id: u64, request: Request) -> Self {
        Self {
            id,
            request,
            phase: Phase::Queued,
            created: now(),
            started: None,
            finished: None,
            progress: None,
            downloads: VecDeque::new(),
            error: None,
            logs: VecDeque::new(),
            leftovers: None,
            removal: None,
            scan_after_uninstall: true,
        }
    }
    fn record(&mut self, event: Event) {
        match event {
            Event::Log(text) => self.log(text),
            Event::Started {
                file,
                transport,
                via_proxy,
            } => {
                let id = self.downloads.front().map_or(1, |d| d.id + 1);
                self.downloads.truncate(19);
                self.downloads
                    .push_front(Download::new(id, file, transport, via_proxy));
                self.phase = Phase::Downloading;
                self.progress = None;
            }
            Event::Transfer(progress) => {
                self.phase = Phase::Downloading;
                if let Some(download) = self.downloads.front_mut() {
                    download.record(progress.clone());
                }
                self.progress = Some(progress);
            }
            Event::Verifying(size) => {
                if let Some(download) = self.downloads.front_mut() {
                    download.verifying(size);
                    self.progress.clone_from(&download.progress);
                }
                self.phase = Phase::Running;
            }
            Event::Finished(ok) => {
                self.end_download(if ok {
                    DownloadState::Verified
                } else {
                    DownloadState::Failed
                });
                self.phase = Phase::Running;
            }
            Event::Executing => {
                self.phase = Phase::Running;
                if let Some(progress) = &mut self.progress {
                    progress.speed = None;
                }
            }
        }
    }
    fn end_download(&mut self, state: DownloadState) {
        if let Some(download) = self.downloads.front_mut() {
            download.transition(state);
            self.progress.clone_from(&download.progress);
        }
    }
    fn log(&mut self, text: String) {
        if self.logs.len() >= 300 {
            self.logs.pop_front();
        }
        self.logs.push_back(text);
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Notice {
    Catalog,
    Tasks,
}

enum Work {
    Refresh,
    Execute(u64),
}

struct Scan {
    check_updates: bool,
    result: OnceLock<Result<Inventory, String>>,
}

#[derive(Default)]
struct Session {
    index: Index,
    generation: u64,
    scan: Option<Arc<Scan>>,
    sources: Vec<PackageSource>,
}

impl Session {
    fn begin_scan(&mut self, check_updates: bool) -> Arc<Scan> {
        // Share concurrent reads, including a local refresh arriving during an
        // explicit update check. A local refresh must never start a remote check.
        if let Some(scan) = &self.scan
            && (scan.check_updates || !check_updates)
        {
            return scan.clone();
        }
        let scan = Arc::new(Scan {
            check_updates,
            result: OnceLock::new(),
        });
        self.index.ready = false;
        self.scan = Some(scan.clone());
        scan
    }

    fn complete_scan(
        &mut self,
        scan: &Arc<Scan>,
        result: Result<Inventory, String>,
    ) -> Result<Inventory, String> {
        if !self
            .scan
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, scan))
        {
            return Err("Superseded package scan".into());
        }
        self.scan = None;
        let mut list = result?;
        if !scan.check_updates {
            self.index.retain_checks(&mut list)
        }
        if self.index.instance != list.instance {
            self.generation += 1;
        }
        self.index.update(&list);
        Ok(list)
    }

    fn invalidate(&mut self) {
        self.scan = None;
        self.generation += 1;
        self.index = Index::default();
    }
}

struct State {
    next_id: u64,
    settings: Settings,
    catalog: Arc<Catalog>,
    tasks: VecDeque<Task>,
    stops: HashMap<u64, Arc<AtomicBool>>,
    refreshing: bool,
    sessions: HashMap<ManagerId, Session>,
    cleaning: bool,
}

impl State {
    fn replace_catalog(&mut self, catalog: Arc<Catalog>) {
        let before = &self.catalog.environment;
        let after = &catalog.environment;
        for (id, session) in &mut self.sessions {
            if before.tool(*id) != after.tool(*id)
                || (id.provider().uses_catalog()
                    && (before.root != after.root || before.global != after.global))
            {
                // A slow response from the previous executable must not be
                // shared with readers of a newly discovered installation.
                session.invalidate();
                session.sources.clear();
            }
        }
        self.catalog = catalog;
    }

    fn scope(&self, manager: ManagerId) -> ReadScope {
        ReadScope {
            catalog: self.catalog.clone(),
            source: self.settings.manager_sources.get(&manager).cloned(),
        }
    }
    fn session(&self, manager: ManagerId) -> &Session {
        &self.sessions[&manager]
    }
    fn session_mut(&mut self, manager: ManagerId) -> &mut Session {
        self.sessions.get_mut(&manager).expect("registered manager")
    }
}

struct Shared {
    state: Mutex<State>,
    notify: Box<dyn Fn(Notice) + Send + Sync>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn scan(&self, scanner: &mut Scanner) -> Arc<Catalog> {
        let settings = self.lock().settings.clone();
        Arc::new(scanner.discover(&settings))
    }

    fn progress(&self, id: u64, event: Event, last: &mut Instant) {
        let mut state = self.lock();
        let Some(task) = state.tasks.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if task.phase == Phase::Cancelling {
            return;
        }
        let boundary = matches!(
            event,
            Event::Started { .. } | Event::Verifying(_) | Event::Finished(_)
        );
        task.record(event);
        drop(state);
        if boundary || last.elapsed() >= Duration::from_millis(100) {
            (self.notify)(Notice::Tasks);
            *last = Instant::now();
        }
    }

    fn execute(&self, scanner: &mut Scanner, id: u64) {
        let (request, removal, settings, cancel, before) = {
            let mut state = self.lock();
            let Some(cancel) = state.stops.get(&id).cloned() else {
                return;
            };
            let Some(task) = state.tasks.iter_mut().find(|t| t.id == id) else {
                return;
            };
            if task.phase != Phase::Queued {
                return;
            }
            task.phase = Phase::Running;
            task.started = Some(now());
            (
                task.request.clone(),
                task.removal.clone().filter(|_| task.scan_after_uninstall),
                state.settings.clone(),
                cancel,
                state.catalog.clone(),
            )
        };
        (self.notify)(Notice::Tasks);
        let mut last = Instant::now() - Duration::from_secs(1);
        let manager = request.manager;
        let provider = manager.provider();
        let result = settings.require_manager(manager).and_then(|()| {
            provider.execute(&request, &before, &settings, &cancel, &mut |event| {
                self.progress(id, event, &mut last)
            })
        });
        // Global CLI operations inspect their own installation after mutation.
        // A registry update should not force a full rescan of Scoop manifests.
        let after = if provider.requires_instance() {
            before.clone()
        } else {
            self.scan(scanner)
        };
        let result = result.and_then(|()| provider.verify(&request, &before, &after));
        // Inspection cannot undo a successful uninstall or mutate any data.
        let leftovers = removal
            .filter(|_| result.is_ok() && !cancel.load(Ordering::Acquire))
            .map(|subject| Arc::new(leftovers::scan(&subject, &after)));
        let mut state = self.lock();
        if !provider.requires_instance() {
            state.replace_catalog(after);
        }
        let session = state.session_mut(manager);
        session.scan = None;
        // A successful exit or an interrupted operation can both change files.
        // Reject fresh mutations until the next authoritative scan finishes.
        session.index.ready = false;
        if let Some(id) = request.action.package_id() {
            session.index.forget(id);
        }
        state.stops.remove(&id);
        if let Some(task) = state.tasks.iter_mut().find(|t| t.id == id) {
            task.finished = Some(now());
            if let Some(report) = leftovers {
                task.log(format!(
                    "Leftover scan: {} found, {} skipped. Nothing removed.",
                    report.items.len(),
                    report.skipped
                ));
                task.leftovers = Some(report);
            }
            if let Some(progress) = &mut task.progress {
                progress.speed = None;
            }
            task.phase = match result {
                Err(_) if cancel.load(Ordering::Acquire) => Phase::Cancelled,
                Err(err) => {
                    task.log(err.clone());
                    task.error = Some(err);
                    Phase::Failed
                }
                Ok(()) => Phase::Succeeded,
            };
        }
        let mut completed = 0;
        state.tasks.retain(|t| {
            if t.phase.active() {
                return true;
            }
            completed += 1;
            completed <= 100
        });
        drop(state);
        (self.notify)(Notice::Tasks);
        (self.notify)(Notice::Catalog);
    }
}

/// Captured under one queue lock. Catalog notices also follow individual tasks,
/// so a caller cannot infer refresh completion from the type of notice alone.
pub struct EngineSnapshot {
    pub catalog: Arc<Catalog>,
    pub tasks: VecDeque<Task>,
    pub refreshing: bool,
}

/// One worker owns the catalog cache and serializes package mutations. The UI
/// can inspect or cancel pending work without acquiring that worker's lock.
#[derive(Clone)]
pub struct Engine {
    shared: Arc<Shared>,
    tx: mpsc::Sender<Work>,
    dir: PathBuf,
}

impl Engine {
    pub fn new(
        dir: PathBuf,
        settings: Settings,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let mut scanner = Scanner::default();
        let mut catalog = scanner.discover(&settings);
        if let Err(err) = Settings::load(&dir) {
            catalog.warnings.push(format!("preferences.json: {err}"));
        }
        let state = State {
            next_id: 1,
            settings,
            catalog: Arc::new(catalog),
            tasks: VecDeque::new(),
            stops: HashMap::new(),
            refreshing: false,
            cleaning: false,
            sessions: ManagerId::ALL
                .into_iter()
                .map(|manager| (manager, Session::default()))
                .collect(),
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            notify: Box::new(notify),
        });
        let worker = shared.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("package-operations".into())
            .spawn(move || {
                while let Ok(work) = rx.recv() {
                    match work {
                        Work::Refresh => {
                            let catalog = worker.scan(&mut scanner);
                            let mut state = worker.lock();
                            state.replace_catalog(catalog);
                            state.refreshing = false;
                            drop(state);
                            (worker.notify)(Notice::Catalog);
                        }
                        Work::Execute(id) => worker.execute(&mut scanner, id),
                    }
                }
            })?;
        Ok(Self { shared, tx, dir })
    }

    pub fn catalog(&self) -> Arc<Catalog> {
        self.shared.lock().catalog.clone()
    }
    pub fn snapshot(&self) -> EngineSnapshot {
        let state = self.shared.lock();
        EngineSnapshot {
            catalog: state.catalog.clone(),
            tasks: state.tasks.clone(),
            refreshing: state.refreshing,
        }
    }
    pub fn tasks(&self) -> VecDeque<Task> {
        self.shared.lock().tasks.clone()
    }
    pub fn download_samples(&self, task_id: u64, download_id: u64) -> Vec<SpeedPoint> {
        self.shared
            .lock()
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .and_then(|task| task.downloads.iter().find(|d| d.id == download_id))
            .map(Download::samples)
            .unwrap_or_default()
    }

    pub fn settings(&self) -> Settings {
        self.shared.lock().settings.clone()
    }
    pub fn busy(&self) -> bool {
        let state = self.shared.lock();
        state.cleaning || !state.stops.is_empty()
    }

    // Keep the CLI's allowlist server-side. A client cannot probe an arbitrary
    // URL or change the system's sources via the settings bridge.
    pub fn sources(&self, manager: ManagerId) -> Result<Vec<PackageSource>, String> {
        let (catalog, generation) = {
            let state = self.shared.lock();
            state.settings.require_manager(manager)?;
            (state.catalog.clone(), state.session(manager).generation)
        };
        let options = manager.provider().sources(&catalog)?;
        let mut state = self.shared.lock();
        let session = state.session_mut(manager);
        if generation != session.generation {
            return Err("Source list changed. Refresh sources.".into());
        }
        session.sources = options.clone();
        Ok(options)
    }

    pub fn test_source(&self, manager: ManagerId, source: &PackageSource) -> Result<u64, String> {
        {
            let state = self.shared.lock();
            state.settings.require_manager(manager)?;
            if !state.session(manager).sources.contains(source) {
                return Err("Select a configured source first".into());
            }
        }
        manager.provider().test_source(source)
    }

    // No CLI or network work while holding the queue lock. A stale result must
    // not change the authority of a different installation or a new session.
    pub fn inventory(&self, manager: ManagerId, check_updates: bool) -> Result<Inventory, String> {
        let (scope, scan) = {
            let mut state = self.shared.lock();
            state.settings.require_manager(manager)?;
            let scan = state.session_mut(manager).begin_scan(check_updates);
            (state.scope(manager), scan)
        };
        scan.result
            .get_or_init(|| {
                let result = manager.provider().inventory(&scope, scan.check_updates);
                self.shared
                    .lock()
                    .session_mut(manager)
                    .complete_scan(&scan, result)
            })
            .clone()
    }

    pub fn search(
        &self,
        manager: ManagerId,
        query: &str,
        instance: Option<&str>,
    ) -> Result<Inventory, String> {
        let (scope, generation) = {
            let state = self.shared.lock();
            state.settings.require_manager(manager)?;
            let session = state.session(manager);
            session.index.check_instance(instance)?;
            if manager.provider().requires_instance() && instance.is_none() {
                return Err("Scan the global installation first".into());
            }
            (state.scope(manager), session.generation)
        };
        let mut hits = manager.provider().search(&scope, query)?;
        let mut state = self.shared.lock();
        let session = state.session_mut(manager);
        if session.generation != generation {
            return Err("Superseded package query".into());
        }
        session.index.check_instance(instance)?;
        hits.instance = session.index.instance.clone();
        session.index.remember(&hits);
        Ok(hits)
    }

    pub fn details(
        &self,
        manager: ManagerId,
        id: &str,
        instance: Option<&str>,
    ) -> Result<String, String> {
        let (scope, generation) = {
            let state = self.shared.lock();
            state.settings.require_manager(manager)?;
            let index = &state.session(manager).index;
            index.check_instance(instance)?;
            if !manager.provider().uses_catalog() && !index.contains(id) {
                return Err("Unknown package ID".into());
            }
            (state.scope(manager), state.session(manager).generation)
        };
        let result = manager.provider().details(&scope, id)?;
        if self.shared.lock().session(manager).generation != generation {
            return Err("The package source or installation changed.".into());
        }
        Ok(result)
    }

    pub fn installed_path(
        &self,
        manager: ManagerId,
        id: &str,
        instance: Option<&str>,
    ) -> Result<PathBuf, String> {
        let state = self.shared.lock();
        state.settings.require_manager(manager)?;
        let index = &state.session(manager).index;
        index.check_instance(instance)?;
        manager
            .provider()
            .installed_path(&state.catalog, index, id)
            .map(|p| p.to_owned())
            .ok_or_else(|| "No installation directory".into())
    }

    pub fn homepage(
        &self,
        manager: ManagerId,
        id: &str,
        instance: Option<&str>,
    ) -> Result<String, String> {
        let state = self.shared.lock();
        state.settings.require_manager(manager)?;
        let index = &state.session(manager).index;
        index.check_instance(instance)?;
        manager
            .provider()
            .homepage(&state.catalog, id)
            .map(str::to_owned)
            .ok_or_else(|| "No homepage".into())
    }

    /// Check local availability without running a CLI or rebuilding package
    /// indexes. Never replace state produced by a newer settings change or scan.
    pub fn refresh_downloader(&self) {
        let (before, settings) = {
            let state = self.shared.lock();
            if state.refreshing || state.cleaning || !state.stops.is_empty() {
                return;
            }
            (state.catalog.clone(), state.settings.clone())
        };
        let mut env = before.environment.clone();
        env.refresh_downloader(&settings);
        if env.mdm == before.environment.mdm && env.ipc == before.environment.ipc {
            return;
        }

        // Clone a catalog only when availability changes, off the UI thread
        // and outside the state lock.
        let mut next = (*before).clone();
        next.environment = env;
        let mut state = self.shared.lock();
        if state.refreshing
            || state.cleaning
            || !state.stops.is_empty()
            || !Arc::ptr_eq(&before, &state.catalog)
            || settings.cli != state.settings.cli
        {
            return;
        }
        state.catalog = Arc::new(next);
        drop(state);
        (self.shared.notify)(Notice::Catalog);
    }
    pub fn refresh(&self) -> Result<(), String> {
        let mut state = self.shared.lock();
        state.require_idle_cleanup()?;
        if !state.refreshing {
            self.tx.send(Work::Refresh).map_err(|e| e.to_string())?;
            state.refreshing = true;
        }
        Ok(())
    }

    pub fn configure(&self, settings: Settings) -> Result<(), String> {
        let mut state = self.shared.lock();
        state.require_idle_cleanup()?;
        let rescan = settings.root != state.settings.root
            || settings.cli != state.settings.cli
            || ManagerId::ALL.iter().any(|id| {
                id.provider().uses_catalog() && settings.enabled(*id) != state.settings.enabled(*id)
            });
        if state
            .tasks
            .iter()
            .any(|task| task.phase.active() && !settings.enabled(task.request.manager))
        {
            return Err("Wait for pending tasks before disabling this package manager".into());
        }
        if rescan && (!state.stops.is_empty() || state.refreshing) {
            return Err("Wait for the current operation before changing directories".into());
        }
        let source_changed = |id: &ManagerId, previous: &Settings| {
            settings.manager_sources.get(id) != previous.manager_sources.get(id)
        };
        for manager in ManagerId::ALL {
            if !source_changed(&manager, &state.settings) {
                continue;
            }
            if state
                .tasks
                .iter()
                .any(|task| task.phase.active() && task.request.manager == manager)
            {
                return Err("Wait for pending tasks before changing the package source".into());
            }
            if let Some(selected) = settings.manager_sources.get(&manager) {
                settings.require_manager(manager)?;
                if !state.session(manager).sources.contains(selected) {
                    return Err("Choose a source returned by the package manager".into());
                }
            }
        }
        settings.save_change(&self.dir, Some(&state.settings))?;
        for manager in ManagerId::ALL {
            if state.settings.enabled(manager) != settings.enabled(manager)
                || source_changed(&manager, &state.settings)
            {
                let session = state.session_mut(manager);
                session.invalidate();
                if !settings.enabled(manager) {
                    session.sources.clear();
                }
            }
        }
        state.settings = settings;
        if rescan {
            self.tx.send(Work::Refresh).map_err(|e| e.to_string())?;
            state.refreshing = true;
        }
        Ok(())
    }

    pub fn enqueue(&self, requests: Vec<Request>) -> Result<Vec<u64>, String> {
        self.enqueue_with_scan(requests, true)
    }

    pub fn enqueue_with_scan(
        &self,
        requests: Vec<Request>,
        scan_after_uninstall: bool,
    ) -> Result<Vec<u64>, String> {
        let mut state = self.shared.lock();
        state.require_idle_cleanup()?;
        if state.refreshing {
            return Err("Catalog is refreshing".into());
        }
        if requests.is_empty() || requests.len() > 2000 {
            return Err("Invalid batch size".into());
        }
        // The same package may be installed through several managers. Only
        // the adapter can determine which requests share a destination.
        let mut destinations = HashSet::new();
        let mut desktop_apps = HashMap::new();
        let mut seen = Vec::new();
        for request in state
            .tasks
            .iter()
            .filter(|t| t.phase.active())
            .map(|t| &t.request)
            .chain(requests.iter())
        {
            let manager = request.manager;
            // A custom prefix may map two CLIs from the same ecosystem
            // onto the same package tree. Use the engine's resolved root,
            // never a location or ownership claim supplied by the caller.
            let index = &state.session(manager).index;
            if matches!(manager, ManagerId::Winget | ManagerId::Windows)
                && let Some(record) = request
                    .action
                    .package_id()
                    .and_then(|id| index.installed(id))
                && !record.name.is_empty()
                && !record.version.is_empty()
                && desktop_apps
                    .insert(
                        (record.name.to_lowercase(), record.version.to_lowercase()),
                        manager,
                    )
                    .is_some_and(|previous| previous != manager)
            {
                return Err(format!(
                    "Already selected through another provider: {}",
                    record.name
                ));
            }
            let instance = index.instance.as_ref();
            let domain = instance.map_or((manager.id(), None), |inst| {
                (manager.ecosystem(), Some(inst.root_key.as_str()))
            });
            if let Some(target) = manager.provider().destination(request, &state.catalog)
                && !destinations.insert((domain, target))
            {
                return Err(format!("Conflicting package target: {}", request.target()));
            }
            if seen.contains(&request) {
                return Err(format!("Already queued: {}", request.target()));
            }
            seen.push(request);
        }
        for req in &requests {
            state.settings.require_manager(req.manager)?;
            if req.source.as_ref() != state.settings.manager_sources.get(&req.manager) {
                return Err(
                    "Package source changed. Refresh and confirm the package again.".into(),
                );
            }
            managers::verify_request(req, &state.catalog, &state.session(req.manager).index)?;
        }
        let mut ids = Vec::with_capacity(requests.len());
        for request in requests {
            let id = state.next_id;
            state.next_id += 1;
            let mut task = Task::new(id, request);
            task.removal = state.removal(&task.request);
            task.scan_after_uninstall = scan_after_uninstall;
            state.tasks.push_front(task);
            state.stops.insert(id, Arc::new(AtomicBool::new(false)));
            self.tx.send(Work::Execute(id)).map_err(|e| e.to_string())?;
            ids.push(id);
        }
        drop(state);
        (self.shared.notify)(Notice::Tasks);
        Ok(ids)
    }

    pub fn cancel(&self, id: u64) -> Result<(), String> {
        let mut state = self.shared.lock();
        let flag = state.stops.get(&id).ok_or("Task is not active")?;
        flag.store(true, Ordering::Release);
        if let Some(task) = state.tasks.iter_mut().find(|t| t.id == id) {
            if task.phase == Phase::Queued {
                task.phase = Phase::Cancelled;
                task.finished = Some(now());
                state.stops.remove(&id);
            } else {
                task.phase = Phase::Cancelling;
                task.end_download(DownloadState::Cancelled);
            }
        }
        drop(state);
        (self.shared.notify)(Notice::Tasks);
        Ok(())
    }

    pub fn clear_history(&self) {
        self.shared.lock().tasks.retain(|t| t.phase.active());
        (self.shared.notify)(Notice::Tasks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloader_rechecks_external_changes_without_refreshing_packages() {
        let sandbox = tempfile::tempdir().unwrap();
        let cli = sandbox.path().join("misterdownloadmanager-cli.exe");
        let settings = Settings {
            root: Some(sandbox.path().join("Scoop")),
            cli: Some(cli.clone()),
            ..Default::default()
        };
        let engine = Engine::new(sandbox.path().to_owned(), settings, |_| {}).unwrap();
        let initial = engine.catalog();
        assert!(initial.environment.mdm.is_none());
        std::fs::write(&cli, b"presence check only").unwrap();
        engine.refresh_downloader();
        let online = engine.catalog();
        assert_eq!(online.environment.mdm.as_ref(), Some(&cli));
        assert_eq!(online.scanned_at, initial.scanned_at);
        assert_eq!(online.packages.len(), initial.packages.len());
        engine.refresh_downloader();
        assert!(Arc::ptr_eq(&online, &engine.catalog()));
        std::fs::remove_file(cli).unwrap();
        engine.refresh_downloader();
        assert!(engine.catalog().environment.mdm.is_none());
    }
    #[test]
    fn attempts_survive_fallback_but_not_history_clear() {
        use crate::Action;
        let root = tempfile::tempdir().unwrap();
        let engine = Engine::new(
            root.path().to_owned(),
            Settings {
                disabled_managers: vec!["scoop".into()],
                ..Default::default()
            },
            |_| {},
        )
        .unwrap();
        let mut task = Task::new(
            12,
            Action::Download {
                id: "main/tool".into(),
            }
            .on(ManagerId::Scoop),
        );
        assert!(
            serde_json::to_value(&task)
                .unwrap()
                .get("downloads")
                .is_none()
        );
        for attempt in 1..=22 {
            task.record(Event::Started {
                file: "tool.zip".into(),
                transport: "MDM CLI",
                via_proxy: attempt < 22,
            });
            assert!(task.progress.is_none());
            task.record(Event::Transfer(Progress {
                downloaded: 42,
                speed: Some(attempt),
                ..Progress::default()
            }));
            if attempt < 22 {
                task.record(Event::Finished(false));
            }
        }
        assert_eq!(task.downloads.len(), 20);
        assert_eq!(task.downloads[1].state, DownloadState::Failed);
        assert!(task.downloads[1].via_proxy);
        assert!(!task.downloads[0].via_proxy);
        {
            let mut state = engine.shared.lock();
            state.tasks.push_front(task);
            state.stops.insert(12, Arc::new(AtomicBool::new(false)));
        }
        engine.clear_history();
        assert_eq!(engine.download_samples(12, 22)[0].speed, 22);
        assert_eq!(engine.download_samples(12, 21)[0].speed, 21);
        assert!(engine.download_samples(12, 2).is_empty());
        assert!(engine.download_samples(13, 22).is_empty());
        engine.cancel(12).unwrap();
        assert_eq!(
            engine.tasks()[0].downloads[0].state,
            DownloadState::Cancelled
        );
        assert!(engine.tasks()[0].progress.as_ref().unwrap().speed.is_none());
        engine.shared.lock().tasks[0].phase = Phase::Cancelled;
        engine.clear_history();
        assert!(engine.download_samples(12, 22).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn configured_source_applies_to_every_read_and_cannot_be_retargeted() {
        use crate::{Action, Backend};
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let manager = ManagerId::Winget;
        let engine = Engine::new(
            dir.path().to_owned(),
            Settings {
                disabled_managers: vec!["scoop".into()],
                backend: Backend::Native,
                ..Default::default()
            },
            |_| {},
        )
        .unwrap();
        let exe = dir.path().join("winget");
        let sources = dir.path().join("winget.json");
        let log = dir.path().join("winget.log");
        fs::write(&exe,r#"#!/bin/sh
set -eu
echo "$*" >> "$0.log"
case "$1" in
  --version) echo v1.12 ;;
  source) test "$2" = export; cat "$0.json" ;;
  list|pin) exit 0 ;;
  search) printf 'Name            Id                 Version\n------------------------------------------------\nCLI             Org.Test           2.0\n' ;;
  show) echo "Selected $*" ;;
  *) exit 1 ;;
esac
"#).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let set_url = |url: &str| {
            fs::write(&sources,serde_json::json!({"Name":"local-index","Arg":url,"Type":"Microsoft.PreIndexed.Package"}).to_string()).unwrap()
        };
        let choice = PackageSource {
            name: "local-index".into(),
            url: "https://mirror.invalid/cache".into(),
        };
        set_url(&choice.url);
        {
            let mut state = engine.shared.lock();
            let env = &mut Arc::get_mut(&mut state.catalog).unwrap().environment;
            env.windows = true;
            env.tools.insert(manager, exe);
        }
        let mut settings = engine.settings();
        settings.manager_sources.insert(manager, choice.clone());
        assert!(engine.configure(settings.clone()).is_err());
        assert!(engine.test_source(manager, &choice).is_err());
        assert_eq!(engine.sources(manager).unwrap(), vec![choice.clone()]);
        let mut forged = choice.clone();
        forged.url = "https://other.invalid".into();
        assert!(engine.test_source(manager, &forged).is_err());
        engine.configure(settings.clone()).unwrap();
        assert_eq!(
            Settings::load(dir.path()).unwrap().manager_sources[&manager],
            choice
        );
        engine.inventory(manager, false).unwrap();
        let package = "Org.Test";
        assert_eq!(
            engine.search(manager, package, None).unwrap().packages[0].id,
            package
        );
        assert!(
            engine
                .details(manager, package, None)
                .unwrap()
                .contains("--source local-index")
        );
        let mut install = Action::Install { id: package.into() }.on(manager);
        assert!(
            engine
                .enqueue(vec![install.clone()])
                .unwrap_err()
                .contains("source changed")
        );
        install.source = Some(choice);
        settings.manager_sources.clear();
        {
            engine
                .shared
                .lock()
                .tasks
                .push_front(Task::new(0, install.clone()));
            assert!(
                engine
                    .configure(settings.clone())
                    .unwrap_err()
                    .contains("pending tasks")
            );
            engine.shared.lock().tasks.clear();
        }
        // Repoint the external alias without changing Pilot settings.
        set_url(&forged.url);
        engine.enqueue(vec![install.clone()]).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while engine.busy() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
        let tasks = engine.tasks();
        assert_eq!(tasks[0].phase, Phase::Failed);
        assert!(tasks[0].error.as_ref().unwrap().contains("source changed"));
        let commands = fs::read_to_string(log).unwrap();
        assert!(commands.contains("list --source local-index"));
        assert!(commands.contains("list --upgrade-available --source local-index"));
        assert!(commands.contains("search --query Org.Test --count 200 --source local-index"));
        assert!(!commands.contains("install --id"));
        engine.configure(settings).unwrap();
        assert!(engine.enqueue(vec![install]).is_err());
    }

    #[test]
    fn aliased_roots_cannot_receive_the_same_package_twice() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            disabled_managers: vec!["scoop".into()],
            ..Settings::default()
        };
        let engine = Engine::new(dir.path().to_owned(), settings, |_| {}).unwrap();
        let requests = [ManagerId::Npm, ManagerId::Bun]
            .into_iter()
            .map(|manager| {
                let key = manager.id().to_owned();
                let mut request = crate::Action::Install {
                    id: "example".into(),
                }
                .on(manager);
                request.instance = Some(key.clone());
                request.target_version = Some("1.0.0".into());
                engine.shared.lock().session_mut(manager).index.instance =
                    Some(managers::Instance {
                        key,
                        root: dir.path().join("modules"),
                        root_key: "shared".into(),
                        bin: dir.path().join(manager.id()),
                        bin_key: manager.id().into(),
                        registry: None,
                    });
                request
            })
            .collect();
        assert!(
            engine
                .enqueue(requests)
                .unwrap_err()
                .contains("Conflicting package target")
        );
        assert!(engine.tasks().is_empty());
    }

    #[test]
    fn redetecting_a_cli_invalidates_only_its_in_flight_reads() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings {
            disabled_managers: vec!["scoop".into()],
            ..Settings::default()
        };
        let engine = Engine::new(dir.path().to_owned(), settings.clone(), |_| {}).unwrap();
        let mut next = Scanner::default().discover(&settings);
        next.environment
            .tools
            .insert(ManagerId::Npm, dir.path().join("another/npm.cmd"));
        let mut state = engine.shared.lock();
        let npm = state.session_mut(ManagerId::Npm).begin_scan(false);
        let bun = state.session_mut(ManagerId::Bun).begin_scan(false);
        state.replace_catalog(Arc::new(next));
        assert!(
            state
                .session_mut(ManagerId::Npm)
                .complete_scan(&npm, Ok(Inventory::default()))
                .is_err()
        );
        assert!(
            state
                .session_mut(ManagerId::Bun)
                .complete_scan(&bun, Ok(Inventory::default()))
                .is_ok()
        );
    }

    #[test]
    fn readers_share_one_scan_until_completion() {
        let mut session = Session::default();
        let first = session.begin_scan(false);
        let second = session.begin_scan(false);
        assert!(Arc::ptr_eq(&first, &second));
        assert!(!second.check_updates);
        first
            .result
            .get_or_init(|| session.complete_scan(&first, Ok(Inventory::default())));
        assert!(second.result.get().unwrap().is_ok());
        assert!(session.index.ready);
        assert!(!Arc::ptr_eq(&first, &session.begin_scan(false)));
    }

    #[test]
    fn newer_check_and_disabled_manager_reject_stale_results() {
        let mut session = Session::default();
        let local = session.begin_scan(false);
        let check = session.begin_scan(true);
        assert!(check.check_updates);
        assert!(
            session
                .complete_scan(&local, Ok(Inventory::default()))
                .is_err()
        );
        assert!(Arc::ptr_eq(&check, &session.begin_scan(false)));
        assert!(Arc::ptr_eq(&check, &session.begin_scan(true)));
        session.invalidate();
        assert!(
            session
                .complete_scan(&check, Ok(Inventory::default()))
                .is_err()
        );
        assert!(!session.index.ready);
    }

    #[test]
    fn failed_scan_can_be_retried() {
        let mut session = Session::default();
        let first = session.begin_scan(false);
        assert!(
            session
                .complete_scan(&first, Err("offline".into()))
                .is_err()
        );
        assert!(!session.index.ready);
        assert!(!Arc::ptr_eq(&first, &session.begin_scan(false)));
    }
}
