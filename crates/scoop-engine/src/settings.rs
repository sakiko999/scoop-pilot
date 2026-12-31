use crate::{ManagerId, PackageSource};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    #[serde(alias = "System")]
    System,
    #[serde(alias = "Light")]
    Light,
    #[serde(alias = "Dark")]
    Dark,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "zh-CN", alias = "ZhCn")]
    Zh,
    #[serde(rename = "en-US", alias = "EnUs")]
    En,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Backend {
    #[default]
    #[serde(alias = "AutoMdm")]
    Auto,
    #[serde(alias = "ScoopNative", alias = "scoop")]
    Native,
    #[serde(alias = "MdmOnly")]
    Mdm,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    #[serde(alias = "HeadlessCli")]
    Cli,
    #[serde(alias = "RunningAppIpc")]
    Ipc,
}

// Both saved preferences and the desktop bridge may use an empty string for
// an optional field. A blank is not an override. Non-blank values still have
// to pass normal validation (including proxy credentials and control chars).
fn optional<'de, D: serde::Deserializer<'de>, T: From<String>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?
        .filter(|v| !v.trim().is_empty())
        .map(T::from))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub language: Language,
    pub theme: Theme,
    #[serde(alias = "opaque_window")]
    pub opaque: bool,
    #[serde(alias = "always_on_top")]
    pub pinned: bool,
    #[serde(alias = "reduce_motion")]
    pub reduce_motion: bool,
    #[serde(alias = "show_detail_pane")]
    pub inspector: bool,
    pub compact: bool,
    pub minimize_to_tray: bool,
    pub refresh_minutes: u16,
    #[serde(alias = "scoop_root_override", deserialize_with = "optional")]
    pub root: Option<PathBuf>,
    #[serde(alias = "download_backend")]
    pub backend: Backend,
    /// Stable adapter IDs. New managers are discovered unless explicitly disabled.
    pub disabled_managers: Vec<String>,
    /// Per-application selections. Never add/remove a system source here.
    pub manager_sources: BTreeMap<ManagerId, PackageSource>,
    pub ghproxy_enabled: bool,
    #[serde(deserialize_with = "optional")]
    pub ghproxy_url: Option<String>,
    #[serde(alias = "mdm_mode")]
    pub mode: Mode,
    #[serde(alias = "mdm_connections")]
    pub connections: u16,
    #[serde(alias = "mdm_cli_override", deserialize_with = "optional")]
    pub cli: Option<PathBuf>,
    #[serde(alias = "mdm_proxy", deserialize_with = "optional")]
    pub proxy: Option<String>,
    #[serde(alias = "mdm_dns", deserialize_with = "optional")]
    pub dns: Option<String>,
    #[serde(alias = "mdm_adapter", deserialize_with = "optional")]
    pub adapter: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::Zh,
            theme: Theme::System,
            opaque: false,
            pinned: false,
            reduce_motion: false,
            inspector: true,
            compact: false,
            minimize_to_tray: false,
            refresh_minutes: 0,
            root: None,
            backend: Backend::Auto,
            disabled_managers: Vec::new(),
            manager_sources: BTreeMap::new(),
            ghproxy_enabled: false,
            ghproxy_url: None,
            mode: Mode::Cli,
            connections: 16,
            cli: None,
            proxy: None,
            dns: None,
            adapter: None,
        }
    }
}

impl Settings {
    pub(crate) fn enabled(&self, manager: ManagerId) -> bool {
        !self.disabled_managers.iter().any(|id| id == manager.id())
    }

    pub(crate) fn require_manager(&self, manager: ManagerId) -> Result<(), String> {
        if self.enabled(manager) {
            Ok(())
        } else {
            Err(format!("Package manager disabled: {}", manager.id()))
        }
    }

    pub fn directory() -> io::Result<PathBuf> {
        dirs::config_dir()
            .map(|p| p.join("scoop-pilot"))
            .ok_or_else(|| io::Error::other("User configuration directory unavailable"))
    }

    pub fn load(dir: &Path) -> io::Result<Self> {
        let file = dir.join("preferences.json");
        if !file.exists() {
            return Ok(Self::default());
        }
        let mut settings: Self = serde_json::from_value(crate::read_json(&file)?)?;
        settings.connections = settings.connections.clamp(1, 128);
        Ok(settings)
    }

    fn validate_changes(&self, previous: Option<&Self>) -> Result<(), String> {
        // A disconnected drive or removed downloader should not prevent
        // changing the language or switching back to Scoop.
        if let Some(root) = &self.root
            && previous.is_none_or(|s| s.root != self.root)
            && (!root.is_absolute() || !root.join("apps/scoop/current/bin/scoop.ps1").is_file())
        {
            return Err("Choose a Scoop root containing apps/scoop/current/bin/scoop.ps1".into());
        }
        if let Some(cli) = &self.cli
            && previous.is_none_or(|s| s.cli != self.cli)
            && (!cli.is_absolute()
                || !cli.is_file()
                || !cli
                    .file_name()
                    .is_some_and(|v| v.eq_ignore_ascii_case("misterdownloadmanager-cli.exe")))
        {
            return Err("Choose the full path to misterdownloadmanager-cli.exe".into());
        }
        self.validate_network()
    }

    pub(crate) fn validate_network(&self) -> Result<(), String> {
        if self.ghproxy_enabled || self.ghproxy_url.is_some() {
            crate::ghproxy::base(self.ghproxy_url.as_deref().unwrap_or_default())?;
        }
        if !(1..=128).contains(&self.connections) {
            return Err("MDM connections must be between 1 and 128".into());
        }
        if let Some(proxy) = &self.proxy
            && !matches!(proxy.as_str(), "system" | "none")
            && !url::Url::parse(proxy).is_ok_and(|url| {
                matches!(
                    url.scheme(),
                    "https" | "http" | "socks5" | "socks5h" | "socks4" | "socks4a"
                ) && url.has_host()
                    && url.password().is_none()
            })
        {
            return Err("Invalid proxy. Use a URL without a password, system or none".into());
        }
        for value in [&self.proxy, &self.adapter, &self.dns]
            .into_iter()
            .flatten()
        {
            if value.starts_with('-') || value.contains(['\n', '\r', '\0']) || value.len() > 1024 {
                return Err("Invalid network setting".into());
            }
        }
        Ok(())
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        self.save_change(dir, None)
    }

    pub(crate) fn save_change(&self, dir: &Path, previous: Option<&Self>) -> Result<(), String> {
        self.validate_changes(previous)?;
        write_json(&dir.join("preferences.json"), self).map_err(|err| err.to_string())
    }
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent"))?;
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_legacy_overrides_restore_defaults_and_allow_unrelated_changes() {
        use crate::{Engine, Environment};
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = dir.path().join("settings");
        fs::create_dir_all(&settings_dir).unwrap();
        let exe = dir.path().join("shims/misterdownloadmanager-cli.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, "").unwrap();
        fs::write(
            settings_dir.join("preferences.json"),
            r#"{
            "download_backend":"AutoMdm", "mdm_mode":"HeadlessCli",
            "mdm_cli_override":"", "scoop_root_override":"", "mdm_proxy":"",
            "mdm_adapter":"", "mdm_dns":"  ", "ghproxyUrl":" "
        }"#,
        )
        .unwrap();
        let settings = Settings::load(&settings_dir).unwrap();
        assert_eq!(settings, Settings::default());
        let with_root = Settings {
            root: Some(dir.path().to_path_buf()),
            ..settings
        };
        assert!(Environment::discover(&with_root).mdm.is_some());
        let engine = Engine::new(settings_dir.clone(), with_root, |_| {}).unwrap();
        let next = Settings {
            ghproxy_enabled: true,
            ghproxy_url: Some("https://mirror.example.org/".into()),
            backend: Backend::Mdm,
            ..engine.settings()
        };
        engine.configure(next.clone()).unwrap();
        assert_eq!(Settings::load(&settings_dir).unwrap(), next);
        let invalid: Settings = serde_json::from_str(r#"{"proxy":"bad-proxy","cli":" "}"#).unwrap();
        assert_eq!(invalid.cli, None);
        assert!(invalid.validate_network().is_err());
    }

    #[test]
    fn retired_overview_does_not_affect_existing_preferences() {
        for metrics in [true, false] {
            let settings: Settings =
                serde_json::from_value(serde_json::json!({"metrics":metrics, "compact":true}))
                    .unwrap();
            assert!(settings.compact);
            assert!(
                serde_json::to_value(settings)
                    .unwrap()
                    .get("metrics")
                    .is_none()
            );
        }
    }

    #[test]
    fn legacy_native_downloader_is_a_manager_independent_choice() {
        for value in ["ScoopNative", "scoop", "native"] {
            let backend: Backend = serde_json::from_value(serde_json::json!(value)).unwrap();
            assert_eq!(backend, Backend::Native);
            assert_eq!(serde_json::to_string(&backend).unwrap(), r#""native""#);
        }
    }

    #[test]
    fn a_missing_cli_can_be_replaced_without_blocking_unrelated_changes() {
        let dir = tempfile::tempdir().unwrap();
        let old = Settings {
            cli: Some(dir.path().join("missing/misterdownloadmanager-cli.exe")),
            ..Settings::default()
        };
        assert!(old.save(dir.path()).is_err());
        let changed = Settings {
            backend: Backend::Native,
            theme: Theme::Dark,
            ..old.clone()
        };
        changed.save_change(dir.path(), Some(&old)).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), changed);
        let new = Settings {
            root: Some(dir.path().join("other")),
            ..changed.clone()
        };
        assert!(new.save_change(dir.path(), Some(&changed)).is_err());
        assert_eq!(Settings::load(dir.path()).unwrap(), changed);
    }
}
