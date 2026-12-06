use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScoopConfig {
    pub root_path: Option<String>,
    pub global_path: Option<String>,
    pub cache_path: Option<String>,
    pub proxy: Option<String>,
    pub aria2_enabled: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ScoopPaths {
    pub root: PathBuf,
    pub global_root: PathBuf,
    pub cache_dir: PathBuf,
    pub buckets_dir: PathBuf,
    pub apps_dir: PathBuf,
    pub config_path: PathBuf,
    pub config: ScoopConfig,
}

impl ScoopPaths {
    /// Resolves Scoop directories following Scoop's official precedence:
    /// 1. Explicit override (if set in app preferences)
    /// 2. Environment variables (`SCOOP`, `SCOOP_GLOBAL`, `SCOOP_CACHE`)
    /// 3. Scoop `config.json` (`~/.config/scoop/config.json` or `$XDG_CONFIG_HOME/scoop/config.json`)
    /// 4. Default `%USERPROFILE%\scoop`
    pub fn discover(root_override: Option<&str>) -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let config_path = resolve_config_path(&home);
        let config = fs::read_to_string(&config_path)
            .ok()
            .and_then(|s| serde_json::from_str::<ScoopConfig>(&s).ok())
            .unwrap_or_default();

        let root = root_override
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| env::var_os("SCOOP").map(PathBuf::from))
            .or_else(|| config.root_path.as_ref().map(PathBuf::from))
            .unwrap_or_else(|| home.join("scoop"));

        let global_root = env::var_os("SCOOP_GLOBAL")
            .map(PathBuf::from)
            .or_else(|| config.global_path.as_ref().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData\scoop"));

        let cache_dir = env::var_os("SCOOP_CACHE")
            .map(PathBuf::from)
            .or_else(|| config.cache_path.as_ref().map(PathBuf::from))
            .unwrap_or_else(|| root.join("cache"));

        let buckets_dir = root.join("buckets");
        let apps_dir = root.join("apps");

        Self {
            root,
            global_root,
            cache_dir,
            buckets_dir,
            apps_dir,
            config_path,
            config,
        }
    }

    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        Self {
            cache_dir: root.join("cache"),
            buckets_dir: root.join("buckets"),
            apps_dir: root.join("apps"),
            global_root: root.join("global"),
            config_path: root.join("config.json"),
            root,
            config: ScoopConfig::default(),
        }
    }
}

fn resolve_config_path(home: &Path) -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg).join("scoop").join("config.json");
        if p.exists() {
            return p;
        }
    }
    home.join(".config").join("scoop").join("config.json")
}
