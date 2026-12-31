//! The wire protocol describes an action and the exact manager that owns it.
//! Command lines, working directories and executable paths never come from the UI.
use crate::{CacheFile, ManagerId, PackageSource};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub manager: ManagerId,
    /// An override binds the request to the source displayed at confirmation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PackageSource>,
    /// Opaque identity of the resolved global installation, never a path argument.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Install { id: String },
    Update { id: String },
    Download { id: String },
    Uninstall { id: String },
    Hold { id: String },
    Unhold { id: String },
    Reset { id: String, version: Option<String> },
    Cleanup { id: String },
    AddBucket { name: String, url: Option<String> },
    RemoveBucket { name: String },
    Sync,
    ClearCache { files: Vec<CacheFile> },
    InstallMdm,
}

impl Action {
    pub fn on(self, manager: ManagerId) -> Request {
        Request {
            manager,
            source: None,
            instance: None,
            target_version: None,
            action: self,
        }
    }

    pub fn package_id(&self) -> Option<&str> {
        use Action::*;
        match self {
            Install { id }
            | Update { id }
            | Uninstall { id }
            | Hold { id }
            | Unhold { id }
            | Download { id }
            | Reset { id, .. }
            | Cleanup { id } => Some(id),
            _ => None,
        }
    }
}

impl Request {
    pub fn target(&self) -> String {
        let label = match &self.action {
            Action::Sync => return self.manager.name().to_string(),
            Action::AddBucket { name, .. } | Action::RemoveBucket { name } => name.clone(),
            Action::ClearCache { files } => format!("{} × cache", files.len()),
            Action::InstallMdm => "Mister Download Manager".into(),
            action => action.package_id().unwrap_or_default().to_owned(),
        };
        format!("{} · {label}", self.manager.name())
    }
}
