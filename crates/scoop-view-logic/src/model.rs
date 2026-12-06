use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AppPage {
    Packages,
    Downloads,
    Buckets,
    Cache,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageRow {
    pub name: String,
    pub bucket: String,
    pub latest_version: String,
    pub installed_version: Option<String>,
    pub description: String,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub architecture: String,
    pub download_urls: Vec<String>,
    pub hashes: Vec<String>,
    pub notes: Vec<String>,
    pub is_held: bool,
    pub is_global: bool,
    pub manifest_path: String,
}

impl PackageRow {
    pub fn is_installed(&self) -> bool {
        self.installed_version.is_some()
    }

    pub fn has_update(&self) -> bool {
        match &self.installed_version {
            Some(inst) => !self.latest_version.is_empty() && inst != &self.latest_version,
            None => false,
        }
    }

    pub fn canonical_id(&self) -> String {
        format!("{}/{}", self.bucket, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BucketSummary {
    pub name: String,
    pub path: String,
    pub remote_url: Option<String>,
    pub manifest_count: usize,
    pub last_updated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheEntry {
    pub file_name: String,
    pub app: String,
    pub version: String,
    pub size_bytes: u64,
    pub full_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Verifying,
    Installing,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadEngineKind {
    MdmCli,
    MdmIpc,
    ScoopNative,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: String,
    pub app_name: String,
    pub bucket: String,
    pub version: String,
    pub url: String,
    pub target_path: String,
    pub expected_checksum: Option<String>,
    pub engine: DownloadEngineKind,
    pub status: DownloadStatus,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: u64,
    pub connections: u16,
    pub segments: u16,
    pub resume_state_path: Option<String>,
    pub mdm_ipc_id: Option<u64>,
    pub error: Option<String>,
}

impl DownloadTask {
    pub fn progress_fraction(&self) -> Option<f32> {
        let total = self.total_bytes?;
        if total == 0 {
            return Some(1.0);
        }
        Some((self.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32)
    }

    pub fn eta_seconds(&self) -> Option<u64> {
        let total = self.total_bytes?;
        if self.speed_bps == 0 || self.downloaded_bytes >= total {
            return None;
        }
        Some((total - self.downloaded_bytes) / self.speed_bps)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdmEnvironmentStatus {
    pub cli_path: Option<String>,
    pub cli_version: Option<String>,
    pub ipc_available: bool,
    pub ipc_port: Option<u16>,
}

impl Default for MdmEnvironmentStatus {
    fn default() -> Self {
        Self {
            cli_path: None,
            cli_version: None,
            ipc_available: false,
            ipc_port: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OverviewMetrics {
    pub total_packages: usize,
    pub installed_count: usize,
    pub updatable_count: usize,
    pub bucket_count: usize,
    pub cache_size_bytes: u64,
    pub active_downloads: usize,
    pub aggregate_speed_bps: u64,
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[idx])
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

pub fn format_speed(bps: u64) -> String {
    format!("{}/s", format_bytes(bps))
}

pub fn format_eta(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    }
}
