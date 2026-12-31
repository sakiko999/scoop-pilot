use crate::{Session, window};
use scoop_engine::{
    Catalog, Engine, Inventory, ManagerId, PackageSource, Request, Settings, SpeedPoint, Task,
    web_address,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};
use tauri::{AppHandle, Emitter, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
pub struct Mode {
    demo: bool,
    mica: bool,
    version: &'static str,
}

#[tauri::command]
pub async fn mode(app: AppHandle, session: State<'_, Session>) -> Result<Mode, String> {
    // Start from the rendered window. A cold scan can involve thousands of
    // small files on a slow drive, so keep it off both UI and async threads.
    if let Some(dir) = &session.dir
        && session.engine.get().is_none()
    {
        let dir = dir.clone();
        let engine = tauri::async_runtime::spawn_blocking(move || {
            let settings = Settings::load(&dir).unwrap_or_default();
            Engine::new(dir, settings, move |notice| {
                let _ = app.emit("pilot:changed", notice);
            })
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        // A window reloading during initialization shares the winning engine.
        let _ = session.engine.set(engine);
        crate::startup("Catalog initialized");
    }
    Ok(Mode {
        demo: session.dir.is_none(),
        mica: session.mica.load(Ordering::Acquire),
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[tauri::command]
pub fn settings(session: State<'_, Session>) -> Result<Settings, String> {
    Ok(session.engine()?.settings())
}

#[tauri::command]
pub fn configure(
    app: AppHandle,
    window: WebviewWindow,
    session: State<'_, Session>,
    settings: Settings,
) -> Result<bool, String> {
    let engine = session.engine()?;
    let previous = engine.settings();
    engine.configure(settings.clone())?;
    if previous.language != settings.language {
        window::set_language(&app, settings.language).map_err(|err| err.to_string())?;
    }
    if previous.pinned != settings.pinned
        || previous.theme != settings.theme
        || previous.opaque != settings.opaque
    {
        let mica = window::apply(&window, &settings, session.opaque);
        session.mica.store(mica, Ordering::Release);
    }
    Ok(session.mica.load(Ordering::Acquire))
}

#[tauri::command]
pub async fn catalog(session: State<'_, Session>) -> Result<Arc<Catalog>, String> {
    Ok(session.engine()?.catalog())
}

#[tauri::command]
pub async fn test_ghproxy(session: State<'_, Session>, prefix: String) -> Result<u64, String> {
    // No network access in demo mode, even if an IPC call is made directly.
    session.engine()?;
    tauri::async_runtime::spawn_blocking(move || scoop_engine::test_ghproxy(&prefix))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn manager_sources(
    session: State<'_, Session>,
    manager: ManagerId,
) -> Result<Vec<PackageSource>, String> {
    let engine = session.engine()?.clone();
    tauri::async_runtime::spawn_blocking(move || engine.sources(manager))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn test_manager_source(
    session: State<'_, Session>,
    manager: ManagerId,
    source: PackageSource,
) -> Result<u64, String> {
    let engine = session.engine()?.clone();
    tauri::async_runtime::spawn_blocking(move || engine.test_source(manager, &source))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn manager_inventory(
    session: State<'_, Session>,
    manager: ManagerId,
    check_updates: Option<bool>,
) -> Result<Inventory, String> {
    let engine = session.engine()?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine.inventory(manager, check_updates.unwrap_or_default())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn manager_search(
    session: State<'_, Session>,
    manager: ManagerId,
    query: String,
    instance: Option<String>,
) -> Result<Inventory, String> {
    let engine = session.engine()?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine.search(manager, &query, instance.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn manager_details(
    session: State<'_, Session>,
    manager: ManagerId,
    id: String,
    instance: Option<String>,
) -> Result<String, String> {
    let engine = session.engine()?.clone();
    tauri::async_runtime::spawn_blocking(move || engine.details(manager, &id, instance.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn tasks(session: State<'_, Session>) -> Result<VecDeque<Task>, String> {
    Ok(session.engine()?.tasks())
}

#[tauri::command]
pub fn download_samples(
    session: State<'_, Session>,
    task_id: u64,
    download_id: u64,
) -> Result<Vec<SpeedPoint>, String> {
    Ok(session.engine()?.download_samples(task_id, download_id))
}

#[tauri::command]
pub fn refresh(session: State<'_, Session>) -> Result<(), String> {
    session.engine()?.refresh()
}

#[tauri::command]
pub fn enqueue(session: State<'_, Session>, requests: Vec<Request>) -> Result<Vec<u64>, String> {
    session.engine()?.enqueue(requests)
}

#[tauri::command]
pub fn cancel(session: State<'_, Session>, id: u64) -> Result<(), String> {
    session.engine()?.cancel(id)
}

#[tauri::command]
pub fn clear_history(session: State<'_, Session>) -> Result<(), String> {
    session.engine()?.clear_history();
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Target {
    Root,
    Cache,
    Global,
    App {
        manager: ManagerId,
        id: String,
        instance: Option<String>,
    },
    ManagerGuide {
        manager: ManagerId,
    },
    Bucket {
        name: String,
    },
    Homepage {
        manager: ManagerId,
        instance: Option<String>,
        id: String,
    },
    Repo,
    Powershell,
    Mdm,
    Argus,
}

#[tauri::command]
pub fn open_target(
    app: AppHandle,
    session: State<'_, Session>,
    target: Target,
) -> Result<(), String> {
    use Target::*;
    let open = |url: &str| {
        let url = web_address(url).ok_or("Unsafe address")?;
        app.opener()
            .open_url(url.to_string(), None::<&str>)
            .map_err(|e| e.to_string())
    };
    match target {
        ManagerGuide { manager } => return open(manager.guide()),
        Repo => return open("https://github.com/sakiko999/scoop-pilot"),
        Powershell => {
            return open(
                "https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-windows",
            );
        }
        Mdm => return open("https://github.com/anefzaoui/misterdownloadmanager"),
        Argus => return open("https://github.com/Ray-lea/Argus"),
        _ => {}
    }
    let catalog = session.engine()?.catalog();
    let env = &catalog.environment;
    let path = match target {
        Root => &env.root,
        Cache => &env.cache,
        Global => &env.global,
        Bucket { name } => {
            &catalog
                .buckets
                .iter()
                .find(|b| b.name == name)
                .ok_or("Missing bucket")?
                .path
        }
        App {
            manager,
            id,
            instance,
        } => &session
            .engine()?
            .installed_path(manager, &id, instance.as_deref())?,
        Homepage {
            manager,
            id,
            instance,
        } => {
            return open(
                &session
                    .engine()?
                    .homepage(manager, &id, instance.as_deref())?,
            );
        }
        _ => unreachable!(),
    };
    if !path.is_dir() {
        return Err("Directory unavailable".into());
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn choose_path(app: AppHandle, cli: bool) -> Result<Option<PathBuf>, String> {
    let chooser = app.dialog().file();
    let path = if cli {
        chooser
            .add_filter("Mister Download Manager CLI", &["exe"])
            .blocking_pick_file()
    } else {
        chooser.blocking_pick_folder()
    };
    path.map(|p| p.into_path().map_err(|e| e.to_string()))
        .transpose()
}

/// Export only the public, restorable part of a Scoopfile. Omit local
/// configuration, proxy credentials and environment-specific paths.
fn scoopfile(catalog: &Catalog) -> Value {
    let buckets: Vec<_> = catalog
        .buckets
        .iter()
        .filter_map(|b| {
            b.source
                .as_ref()
                .map(|source| json!({"Name":b.name,"Source":source}))
        })
        .collect();
    let apps: Vec<_> = catalog
        .packages
        .iter()
        .filter_map(|p| {
            let i = p.installed.as_ref()?;
            let mut info = vec![p.arch.as_str()];
            if i.global {
                info.push("Global install");
            }
            if i.held {
                info.push("Held package");
            }
            let source = if buckets.iter().any(|b| b["Name"] == p.bucket) {
                p.bucket.as_str()
            } else {
                "<auto-generated>"
            };
            Some(json!({"Name":p.name,"Version":i.version,"Source":source,"Info":info.join(", ")}))
        })
        .collect();
    json!({"apps":apps, "buckets":buckets})
}

#[tauri::command]
pub async fn export_list(app: AppHandle, session: State<'_, Session>) -> Result<bool, String> {
    let catalog = session.engine()?.catalog();
    let Some(path) = app
        .dialog()
        .file()
        .set_file_name("scoopfile.json")
        .add_filter("JSON", &["json"])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    if !path
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("json"))
    {
        return Err("Choose a .json file".into());
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(&scoopfile(&catalog)).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(true)
}
