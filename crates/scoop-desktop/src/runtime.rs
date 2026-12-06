use egui::Context;
use scoop_engine::{EngineEvent, ScoopEngine};
use scoop_view_logic::{AppPreferences, PackageRow};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Debug, Clone)]
pub enum UiCommand {
    RefreshWorkspace,
    Install(PackageRow),
    Update(PackageRow),
    UpdateAll(Vec<PackageRow>),
    Uninstall(String),
    SetHold { name: String, hold: bool },
    UpdateBuckets,
    AddBucket { name: String, url: Option<String> },
    RemoveBucket(String),
    ClearCache(Option<String>),
    InstallMdmViaWinget,
    UpdatePrefs(AppPreferences),
    CancelActiveDownload,
}

pub struct NativeRuntime {
    cmd_tx: Sender<UiCommand>,
    event_rx: Receiver<EngineEvent>,
    cancel_flag: Arc<AtomicBool>,
}

impl NativeRuntime {
    pub fn spawn(initial_prefs: AppPreferences, ctx: Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<UiCommand>();
        let (event_tx, event_rx) = mpsc::channel::<EngineEvent>();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel_flag);

        thread::Builder::new()
            .name("scoop-pilot-worker".to_owned())
            .spawn(move || {
                let mut prefs = initial_prefs;
                let mut engine = ScoopEngine::new(&prefs);

                let emit = |ev: EngineEvent| {
                    let _ = event_tx.send(ev);
                    ctx.request_repaint();
                };

                // Initial workspace scan immediately on startup.
                emit(engine.load_snapshot(&prefs));

                while let Ok(cmd) = cmd_rx.recv() {
                    worker_cancel.store(false, Ordering::Relaxed);
                    match cmd {
                        UiCommand::RefreshWorkspace => {
                            engine = ScoopEngine::new(&prefs);
                            emit(engine.load_snapshot(&prefs));
                        }
                        UiCommand::UpdatePrefs(new_prefs) => {
                            let _ = save_preferences(&new_prefs);
                            prefs = new_prefs;
                            engine = ScoopEngine::new(&prefs);
                            emit(engine.load_snapshot(&prefs));
                        }
                        UiCommand::CancelActiveDownload => {
                            worker_cancel.store(true, Ordering::Relaxed);
                        }
                        UiCommand::Install(pkg) => {
                            let name = pkg.name.clone();
                            let res = engine.install_or_update(&pkg, false, &prefs, &worker_cancel, |ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, format!("Install {name}"), res, &emit);
                        }
                        UiCommand::Update(pkg) => {
                            let name = pkg.name.clone();
                            let res = engine.install_or_update(&pkg, true, &prefs, &worker_cancel, |ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, format!("Update {name}"), res, &emit);
                        }
                        UiCommand::UpdateAll(pkgs) => {
                            let mut failed = 0usize;
                            for pkg in pkgs {
                                if worker_cancel.load(Ordering::Relaxed) {
                                    break;
                                }
                                if let Err(err) =
                                    engine.install_or_update(&pkg, true, &prefs, &worker_cancel, |ev| emit(ev))
                                {
                                    failed += 1;
                                    emit(EngineEvent::LogLine(format!(
                                        "[error] {}: {err}",
                                        pkg.name
                                    )));
                                }
                            }
                            emit(EngineEvent::OperationFinished {
                                summary: if failed == 0 {
                                    "All packages updated".to_owned()
                                } else {
                                    format!("Batch update completed with {failed} error(s)")
                                },
                                succeeded: failed == 0,
                            });
                            emit(engine.load_snapshot(&prefs));
                        }
                        UiCommand::Uninstall(name) => {
                            let res = engine.uninstall_package(&name, |ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, format!("Uninstall {name}"), res, &emit);
                        }
                        UiCommand::SetHold { name, hold } => {
                            let label = if hold { format!("Hold {name}") } else { format!("Unhold {name}") };
                            let res = engine.set_hold(&name, hold, |ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, label, res, &emit);
                        }
                        UiCommand::UpdateBuckets => {
                            let res = engine.update_buckets(|ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, "Update buckets".to_owned(), res, &emit);
                        }
                        UiCommand::AddBucket { name, url } => {
                            let res = engine.add_bucket(&name, url.as_deref(), |ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, format!("Add bucket {name}"), res, &emit);
                        }
                        UiCommand::RemoveBucket(name) => {
                            let res = engine.remove_bucket(&name, |ev| emit(ev));
                            finish_and_refresh(&engine, &prefs, format!("Remove bucket {name}"), res, &emit);
                        }
                        UiCommand::ClearCache(filter_app) => {
                            match engine.cleanup_cache_files(filter_app.as_deref()) {
                                Ok((count, bytes)) => {
                                    emit(EngineEvent::OperationFinished {
                                        summary: format!(
                                            "Removed {count} cache file(s), freed {}",
                                            scoop_view_logic::format_bytes(bytes)
                                        ),
                                        succeeded: true,
                                    });
                                }
                                Err(err) => {
                                    emit(EngineEvent::OperationFinished {
                                        summary: format!("Cache cleanup failed: {err}"),
                                        succeeded: false,
                                    });
                                }
                            }
                            emit(engine.load_snapshot(&prefs));
                        }
                        UiCommand::InstallMdmViaWinget => {
                            emit(EngineEvent::LogLine(
                                "> winget install AhmedNefzaoui.MisterDownloadManager".to_owned(),
                            ));
                            let status = Command::new("winget")
                                .args([
                                    "install",
                                    "--id",
                                    "AhmedNefzaoui.MisterDownloadManager",
                                    "--accept-package-agreements",
                                    "--accept-source-agreements",
                                ])
                                .status();
                            let ok = status.map(|s| s.success()).unwrap_or(false);
                            emit(EngineEvent::OperationFinished {
                                summary: if ok {
                                    "Mister Download Manager installed".to_owned()
                                } else {
                                    "winget install failed — please install MDM from GitHub Releases".to_owned()
                                },
                                succeeded: ok,
                            });
                            emit(engine.load_snapshot(&prefs));
                        }
                    }
                }
            })
            .expect("spawn scoop-pilot worker thread");

        Self {
            cmd_tx,
            event_rx,
            cancel_flag,
        }
    }

    pub fn send(&self, cmd: UiCommand) {
        if matches!(cmd, UiCommand::CancelActiveDownload) {
            self.cancel_flag.store(true, Ordering::Relaxed);
        }
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn drain_events(&self) -> Vec<EngineEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

fn finish_and_refresh<E: std::fmt::Display, F: Fn(EngineEvent)>(
    engine: &ScoopEngine,
    prefs: &AppPreferences,
    label: String,
    result: Result<(), E>,
    emit: &F,
) {
    match result {
        Ok(()) => emit(EngineEvent::OperationFinished {
            summary: format!("{label} succeeded"),
            succeeded: true,
        }),
        Err(err) => emit(EngineEvent::OperationFinished {
            summary: format!("{label} failed: {err}"),
            succeeded: false,
        }),
    }
    emit(engine.load_snapshot(prefs));
}

pub fn preferences_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("scoop-pilot")
        .join("preferences.json")
}

pub fn load_preferences() -> AppPreferences {
    let path = preferences_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_preferences(prefs: &AppPreferences) -> std::io::Result<()> {
    let path = preferences_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(prefs).unwrap_or_default();
    fs::write(path, json)
}
