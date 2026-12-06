use crate::i18n::Language;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadBackend {
    /// Prefer Mister Download Manager, automatically falling back to Scoop native if unavailable.
    AutoMdm,
    /// Require Mister Download Manager (error if unavailable).
    MdmOnly,
    /// Use Scoop's built-in downloader (PowerShell / aria2).
    ScoopNative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MdmIntegrationMode {
    /// Invoke `misterdownloadmanager-cli --json get` directly into Scoop's cache folder.
    HeadlessCli,
    /// Hand off downloads to the running MDM GUI via `%APPDATA%\misterdownloadmanager\ipc.json`.
    RunningAppIpc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowRect {
    fn default() -> Self {
        Self {
            x: 120,
            y: 80,
            width: 1120,
            height: 720,
            maximized: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppPreferences {
    pub language: Language,
    pub theme: ThemePreference,
    pub opaque_window: bool,
    pub always_on_top: bool,
    pub reduce_motion: bool,
    pub show_detail_pane: bool,
    pub download_backend: DownloadBackend,
    pub mdm_mode: MdmIntegrationMode,
    pub mdm_connections: u16,
    pub mdm_cli_override: Option<String>,
    pub mdm_proxy: Option<String>,
    pub mdm_dns: Option<String>,
    pub mdm_adapter: Option<String>,
    pub scoop_root_override: Option<String>,
    pub window_rect: WindowRect,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            language: Language::ZhCn,
            theme: ThemePreference::System,
            opaque_window: false,
            always_on_top: false,
            reduce_motion: false,
            show_detail_pane: true,
            download_backend: DownloadBackend::AutoMdm,
            mdm_mode: MdmIntegrationMode::HeadlessCli,
            mdm_connections: 16,
            mdm_cli_override: None,
            mdm_proxy: None,
            mdm_dns: None,
            mdm_adapter: None,
            scoop_root_override: None,
            window_rect: WindowRect::default(),
        }
    }
}

impl AppPreferences {
    pub fn clamped_connections(&self) -> u16 {
        self.mdm_connections.clamp(1, 128)
    }
}
