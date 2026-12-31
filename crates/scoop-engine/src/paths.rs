use crate::{Settings, read_json};
use serde::Serialize;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub root: PathBuf,
    pub global: PathBuf,
    pub cache: PathBuf,
    pub config: PathBuf,
    pub arch: String,
    pub scoop: Option<PathBuf>,
    pub scoop_version: Option<String>,
    pub powershell: Option<PathBuf>,
    pub mdm: Option<PathBuf>,
    pub ipc: bool,
    pub winget: Option<PathBuf>,
    pub tools: std::collections::BTreeMap<crate::ManagerId, PathBuf>,
    pub admin: bool,
    pub windows: bool,
    #[serde(skip)]
    pub(crate) no_junction: bool,
    #[serde(skip)]
    pub(crate) arm_fallback: &'static str,
    #[serde(skip)]
    pub(crate) nightly: bool,
    #[serde(skip)]
    pub(crate) force: bool,
}

fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|base| base.join(name))
        .find(|p| p.is_file())
}

fn config_path(value: &Value, name: &str) -> Option<PathBuf> {
    value
        .get(name)?
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn read_config(path: &Path) -> Value {
    let mut data = read_json(path).unwrap_or_default();
    if let Some(object) = data.as_object_mut() {
        *object = std::mem::take(object)
            .into_iter()
            .map(|(key, val)| (key.to_ascii_lowercase(), val))
            .collect();
    }
    data
}

fn architecture() -> &'static str {
    if env_path("ProgramFiles(Arm)").is_some() {
        return "arm64";
    }
    let native = env::var("PROCESSOR_ARCHITEW6432")
        .or_else(|_| env::var("PROCESSOR_ARCHITECTURE"))
        .unwrap_or_else(|_| env::consts::ARCH.into());
    match native.to_ascii_lowercase().as_str() {
        "arm64" | "aarch64" => "arm64",
        "x86" | "i686" => "32bit",
        _ => "64bit",
    }
}

fn find_mdm(root: &Path, global: &Path, settings: &Settings) -> Option<PathBuf> {
    let exe = "misterdownloadmanager-cli.exe";
    if let Some(path) = &settings.cli {
        return (path.is_absolute()
            && path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case(exe))
            && path.is_file())
        .then(|| path.clone());
    }
    [
        on_path(exe),
        Some(root.join("shims").join(exe)),
        Some(root.join("apps/misterdownloadmanager/current").join(exe)),
        Some(global.join("shims").join(exe)),
        Some(global.join("apps/misterdownloadmanager/current").join(exe)),
        env_path("LOCALAPPDATA").map(|p| p.join("Programs/Mister Download Manager").join(exe)),
        env_path("LOCALAPPDATA").map(|p| p.join("Mister Download Manager").join(exe)),
        env_path("ProgramFiles").map(|p| p.join("Mister Download Manager").join(exe)),
    ]
    .into_iter()
    .flatten()
    .find(|p| p.is_file())
}

impl Environment {
    pub fn discover(settings: &Settings) -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let mut config = env_path("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home.join(".config"))
            .join("scoop/config.json");
        let mut values = read_config(&config);
        let root = settings
            .root
            .clone()
            .filter(|p| p.is_absolute())
            .or_else(|| env_path("SCOOP"))
            .or_else(|| config_path(&values, "root_path"))
            .or_else(|| {
                on_path("scoop.ps1").and_then(|p| {
                    let shims = p.parent()?;
                    shims
                        .ends_with("shims")
                        .then(|| shims.parent().map(Path::to_owned))
                        .flatten()
                })
            })
            .unwrap_or_else(|| home.join("scoop"));
        let portable = root.join("config.json");
        if portable.is_file() {
            config = portable;
            values = read_config(&config);
        }
        let global = env_path("SCOOP_GLOBAL")
            .or_else(|| config_path(&values, "global_path"))
            .unwrap_or_else(|| {
                env_path("ProgramData")
                    .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
                    .join("scoop")
            });
        let cache = env_path("SCOOP_CACHE")
            .or_else(|| config_path(&values, "cache_path"))
            .unwrap_or_else(|| root.join("cache"));
        let mut system = Self::from_paths(root, global, cache, config, &values);
        system.mdm = find_mdm(&system.root, &system.global, settings);
        system.winget = on_path("winget.exe").or_else(|| {
            let alias = env_path("LOCALAPPDATA")?.join("Microsoft/WindowsApps/winget.exe");
            // App Installer uses a Windows execution alias (a reparse point).
            alias
                .symlink_metadata()
                .is_ok_and(|m| !m.is_dir())
                .then_some(alias)
        });
        system.tools = crate::managers::detect_tools();
        system.ipc = crate::mdm::ipc_available(&system);
        system
    }

    /// Use a single self-contained installation, e.g. for catalog inspection.
    pub fn at(root: &Path) -> Self {
        let config = root.join("config.json");
        Self::from_paths(
            root.to_owned(),
            root.join("global"),
            root.join("cache"),
            config.clone(),
            &read_config(&config),
        )
    }

    fn from_paths(
        root: PathBuf,
        global: PathBuf,
        cache: PathBuf,
        config: PathBuf,
        values: &Value,
    ) -> Self {
        let core = root.join("apps/scoop/current");
        let script = core.join("bin/scoop.ps1");
        let scoop_version = fs::read_to_string(core.join("CHANGELOG.md"))
            .ok()
            .and_then(|s| {
                s.lines().find_map(|line| {
                    line.strip_prefix("## [v")?
                        .split_once(']')
                        .map(|(v, _)| v.to_owned())
                })
            });
        let powershell = on_path("pwsh.exe").or_else(|| {
            env_path("SystemRoot")
                .map(|path| path.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
                .filter(|p| p.is_file())
        });
        let configured = values["default_architecture"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let arch = match configured.as_str() {
            "64bit" | "64" | "x64" | "amd64" | "x86_64" | "x86-64" => "64bit",
            "32bit" | "32" | "x86" | "i386" | "386" | "i686" => "32bit",
            "arm64" | "arm" | "aarch64" => "arm64",
            _ => architecture(),
        };
        #[cfg(windows)]
        let arm_fallback = if windows_version::OsVersion::current().build >= 22000 {
            "64bit"
        } else {
            "32bit"
        };
        #[cfg(not(windows))]
        let arm_fallback = "64bit";
        #[cfg(windows)]
        // SAFETY: IsUserAnAdmin takes no parameters and has no preconditions.
        let admin = unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 };
        #[cfg(not(windows))]
        let admin = false;
        Self {
            root,
            global,
            cache,
            config,
            scoop_version,
            powershell,
            admin,
            scoop: script.is_file().then_some(script),
            arch: arch.into(),
            mdm: None,
            winget: None,
            tools: Default::default(),
            ipc: false,
            windows: cfg!(windows),
            arm_fallback,
            no_junction: values["no_junction"].as_bool().unwrap_or(false),
            nightly: values["update_nightly"].as_bool().unwrap_or(false),
            force: values["force_update"].as_bool().unwrap_or(false),
        }
    }

    pub fn ready(&self) -> bool {
        self.windows && self.scoop.is_some() && self.powershell.is_some()
    }
}
