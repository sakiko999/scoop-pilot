use crate::{
    Catalog, Inventory, ManagerId, Request, Scanner, Settings,
    managers::{self, Index},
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
    pub error: Option<String>,
    pub logs: VecDeque<String>,
}

impl Task {
    fn new(id: u64, request: Request) -> Self {
        Self {
            id,
            request,
            phase: Phase::Queued,
            created: now(),
            started: None,
            finished: None,
            progress: None,
            error: None,
            logs: VecDeque::new(),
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
}

impl State {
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
        match event {
            Event::Log(text) => task.log(text),
            Event::Transfer(progress) => {
                task.phase = Phase::Downloading;
                task.progress = Some(progress);
            }
            Event::Executing => {
                task.phase = Phase::Running;
                if let Some(progress) = &mut task.progress {
                    progress.speed = 0;
                }
            }
        }
        drop(state);
        if last.elapsed() >= Duration::from_millis(100) {
            (self.notify)(Notice::Tasks);
            *last = Instant::now();
        }
    }

    fn execute(&self, scanner: &mut Scanner, id: u64) {
        let (request, settings, cancel, before) = {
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
        let mut state = self.lock();
        if !provider.requires_instance() {
            state.catalog = after;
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
            if let Some(progress) = &mut task.progress {
                progress.speed = 0;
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
                            state.catalog = catalog;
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
    pub fn tasks(&self) -> VecDeque<Task> {
        self.shared.lock().tasks.clone()
    }
    pub fn settings(&self) -> Settings {
        self.shared.lock().settings.clone()
    }
    pub fn busy(&self) -> bool {
        !self.shared.lock().stops.is_empty()
    }

    // No CLI or network work while holding the queue lock. A stale result must
    // not change the authority of a different installation or a new session.
    pub fn inventory(&self, manager: ManagerId, check_updates: bool) -> Result<Inventory, String> {
        let (catalog, scan) = {
            let mut state = self.shared.lock();
            state.settings.require_manager(manager)?;
            let scan = state.session_mut(manager).begin_scan(check_updates);
            (state.catalog.clone(), scan)
        };
        scan.result
            .get_or_init(|| {
                let result = manager.provider().inventory(&catalog, scan.check_updates);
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
        let (catalog, generation) = {
            let state = self.shared.lock();
            state.settings.require_manager(manager)?;
            let session = state.session(manager);
            session.index.check_instance(instance)?;
            if manager.provider().requires_instance() && instance.is_none() {
                return Err("Scan the global installation first".into());
            }
            (state.catalog.clone(), session.generation)
        };
        let mut hits = manager.provider().search(&catalog, query)?;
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
        let snapshot = {
            let state = self.shared.lock();
            state.settings.require_manager(manager)?;
            let index = &state.session(manager).index;
            index.check_instance(instance)?;
            if !manager.provider().uses_catalog() && !index.contains(id) {
                return Err("Unknown package ID".into());
            }
            state.catalog.clone()
        };
        manager.provider().details(&snapshot, id)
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

    pub fn refresh(&self) -> Result<(), String> {
        let mut state = self.shared.lock();
        if !state.refreshing {
            self.tx.send(Work::Refresh).map_err(|e| e.to_string())?;
            state.refreshing = true;
        }
        Ok(())
    }

    pub fn configure(&self, settings: Settings) -> Result<(), String> {
        let mut state = self.shared.lock();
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
        settings.save_change(&self.dir, Some(&state.settings))?;
        for manager in ManagerId::ALL {
            if state.settings.enabled(manager) != settings.enabled(manager) {
                state.session_mut(manager).invalidate();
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
        let mut state = self.shared.lock();
        if state.refreshing {
            return Err("Catalog is refreshing".into());
        }
        if requests.is_empty() || requests.len() > 2000 {
            return Err("Invalid batch size".into());
        }
        // The same package may be installed through several managers. Only
        // the adapter can determine which requests share a destination.
        let mut destinations = HashSet::new();
        let mut seen = Vec::new();
        for request in state
            .tasks
            .iter()
            .filter(|t| t.phase.active())
            .map(|t| &t.request)
            .chain(requests.iter())
        {
            let manager = request.manager;
            if let Some(target) = manager.provider().destination(request, &state.catalog)
                && !destinations.insert((manager, &request.instance, target))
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
            managers::verify_request(req, &state.catalog, &state.session(req.manager).index)?;
        }
        let mut ids = Vec::with_capacity(requests.len());
        for request in requests {
            let id = state.next_id;
            state.next_id += 1;
            state.tasks.push_front(Task::new(id, request));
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
