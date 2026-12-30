use crate::{
    Catalog, Request, Scanner, Settings, WinGetCatalog, WinGetSearch,
    mdm::{Event, Progress},
    now, winget,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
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

struct State {
    next_id: u64,
    settings: Settings,
    catalog: Arc<Catalog>,
    tasks: VecDeque<Task>,
    stops: HashMap<u64, Arc<AtomicBool>>,
    refreshing: bool,
    winget: winget::Index,
    winget_revision: u64,
    winget_session: u64,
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
        let result = request.execute(&before, &settings, &cancel, &mut |event| {
            self.progress(id, event, &mut last)
        });
        let after = self.scan(scanner);
        let result = result.and_then(|()| request.verify(&before, &after));
        let mut state = self.lock();
        state.catalog = after;
        if request.winget_action().is_some() {
            state.winget_revision += 1;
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

/// One worker owns the catalog cache and serializes Scoop and WinGet mutations. The UI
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
            winget: winget::Index::default(),
            winget_revision: 0,
            winget_session: 0,
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            notify: Box::new(notify),
        });
        let worker = shared.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("scoop-operations".into())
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

    // Never hold the operation lock during a potentially slow CLI call.
    pub fn winget_list(&self) -> Result<WinGetCatalog, String> {
        // F5, navigation and completed mutations can overlap. A late CLI
        // result must not replace the action permissions of a newer list.
        let (snapshot, revision) = {
            let mut state = self.shared.lock();
            state.settings.require_manager("winget")?;
            state.winget_revision += 1;
            (state.catalog.clone(), state.winget_revision)
        };
        let list = winget::inventory(winget::executable(&snapshot.environment)?)?;
        let mut state = self.shared.lock();
        if state.winget_revision == revision {
            state.winget.update(&list);
        }
        Ok(list)
    }
    pub fn winget_search(&self, query: &str) -> Result<WinGetSearch, String> {
        let (snapshot, session) = {
            let state = self.shared.lock();
            state.settings.require_manager("winget")?;
            (state.catalog.clone(), state.winget_session)
        };
        let result = winget::search(winget::executable(&snapshot.environment)?, query)?;
        let mut state = self.shared.lock();
        if session == state.winget_session {
            state.winget.remember(&result);
        }
        Ok(result)
    }
    pub fn winget_show(&self, id: &str) -> Result<String, String> {
        let snapshot = {
            let state = self.shared.lock();
            state.settings.require_manager("winget")?;
            if !state.winget.contains(id) {
                return Err("Unknown WinGet ID".into());
            }
            state.catalog.clone()
        };
        winget::show(
            winget::executable(&snapshot.environment)?,
            id,
            &AtomicBool::new(false),
        )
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
            || settings.enabled("scoop") != state.settings.enabled("scoop");
        if state
            .tasks
            .iter()
            .any(|task| task.phase.active() && !settings.enabled(task.request.manager()))
        {
            return Err("Wait for pending tasks before disabling this package manager".into());
        }
        if rescan && (!state.stops.is_empty() || state.refreshing) {
            return Err("Wait for the current operation before changing directories".into());
        }
        settings.save_change(&self.dir, Some(&state.settings))?;
        if state.settings.enabled("winget") != settings.enabled("winget") {
            state.winget_session += 1;
            state.winget_revision += 1;
            state.winget = winget::Index::default();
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
        // Validate the entire batch before publishing any of it. Two buckets
        // can use the same name, but share one apps/<name> destination.
        let mut destinations = HashSet::new();
        let mut winget_ids = HashSet::new();
        for request in state
            .tasks
            .iter()
            .filter(|t| t.phase.active())
            .map(|t| &t.request)
            .chain(requests.iter())
        {
            if let Some((_, id)) = request.winget_action()
                && !winget_ids.insert(id.to_ascii_lowercase())
            {
                return Err(format!("WinGet task already queued: {id}"));
            }
            if let Request::Install { id } = request
                && let Some(p) = state.catalog.package(id)
                && !destinations.insert(p.name.to_ascii_lowercase())
            {
                return Err(format!("Select only one bucket for {}", p.name));
            }
        }
        for (index, req) in requests.iter().enumerate() {
            state.settings.require_manager(req.manager())?;
            req.validate(&state.catalog)?;
            state.winget.authorize(req)?;
            if requests[..index].contains(req)
                || state
                    .tasks
                    .iter()
                    .any(|t| t.phase.active() && t.request == *req)
            {
                return Err(format!("Already queued: {}", req.target()));
            }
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
