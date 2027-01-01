//! The shell is a client of this library. Filesystem access, command construction
//! and the operation queue stay on the trusted side of the window boundary.

mod cache;
mod downloads;
pub mod leftovers;
pub use downloads::{Download, DownloadState, SpeedPoint};
mod ghproxy;
mod mdm;
mod operation;
mod queue;
pub use ghproxy::{base as ghproxy_prefix, test_ghproxy};
pub use mdm::Progress;
pub use operation::{Action, Request};
pub use queue::{Engine, EngineSnapshot, Notice, Phase, Task};
mod catalog;
mod managers;
mod paths;
mod process;
mod settings;
mod version;
pub use managers::{
    Installation, Instance, Inventory, ManagerId, PackageSource, Record, WindowsProgram,
};

pub use cache::CacheFile;
pub use catalog::{Bucket, Catalog, Installed, Package, Scanner};
pub use paths::Environment;
pub use settings::{Backend, Language, Mode, Settings, Theme};

use std::time::{SystemTime, UNIX_EPOCH};

fn millis(value: SystemTime) -> u64 {
    value
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn modified(path: &std::path::Path) -> u64 {
    path.metadata()
        .and_then(|m| m.modified())
        .map(millis)
        .unwrap_or_default()
}

fn now() -> u64 {
    millis(SystemTime::now())
}

/// Restrict identifiers used as local package, bucket and command names.
/// A leading dash would be interpreted as an option by Scoop.
pub fn valid_name(value: &str) -> bool {
    value.len() <= 150
        && value.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && !value.ends_with('.')
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_+.-".contains(&c))
}

pub fn web_address(value: &str) -> Option<url::Url> {
    let parsed = url::Url::parse(value).ok()?;
    (matches!(parsed.scheme(), "https" | "http")
        && parsed.has_host()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && !value.contains(['\r', '\n', '\0']))
    .then_some(parsed)
}

fn read_json(path: &std::path::Path) -> std::io::Result<serde_json::Value> {
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?)
}
