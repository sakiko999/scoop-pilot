//! Human-readable previews only. The queue receives the structured Request and
//! revalidates each target before a manager constructs its own argument list.
use super::{Inventories, Op, Row};
use scoop_engine::{Action, ManagerId, Request};
use std::collections::{BTreeMap, HashSet};

pub(super) const MDM_ID: &str = "AhmedNefzaoui.MisterDownloadManager";

pub fn bytes(size: u64) -> String {
    let mut amount = size as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        if amount < 1024.0 {
            break;
        }
        amount /= 1024.0;
        unit = next;
    }
    let number = (amount * 10.0).round() / 10.0;
    format!("{number} {unit}")
}

impl Op {
    pub fn label(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Install => ("安装", "Install"),
            Self::Update => ("更新", "Update"),
            Self::Download => ("仅下载", "Download only"),
            Self::Uninstall => ("卸载", "Uninstall"),
            Self::Hold => ("锁定版本", "Hold"),
            Self::Unhold => ("解除锁定", "Unhold"),
            Self::Reset => ("重建链接", "Reset links"),
            Self::Cleanup => ("清理旧版本", "Clean old versions"),
        };
        if zh { cn } else { en }
    }
}

pub fn request_name(request: &Request, zh: bool) -> &'static str {
    use Action::*;
    let (cn, en) = match &request.action {
        Install { .. } => return Op::Install.label(zh),
        Update { .. } => return Op::Update.label(zh),
        Download { .. } => return Op::Download.label(zh),
        Uninstall { .. } => return Op::Uninstall.label(zh),
        Hold { .. } => return Op::Hold.label(zh),
        Unhold { .. } => return Op::Unhold.label(zh),
        Reset { version: None, .. } => return Op::Reset.label(zh),
        Reset { .. } => ("切换版本", "Switch version"),
        Cleanup { .. } => return Op::Cleanup.label(zh),
        AddBucket { .. } => ("添加软件源", "Add bucket"),
        RemoveBucket { .. } => ("移除软件源", "Remove bucket"),
        Sync => ("同步软件源", "Sync sources"),
        ClearCache { .. } => ("删除缓存", "Delete cache"),
        InstallMdm => ("安装 MDM", "Install MDM"),
    };
    if zh { cn } else { en }
}

pub fn target_name(request: &Request, zh: bool) -> String {
    use Action::*;
    match &request.action {
        AddBucket { name, .. } | RemoveBucket { name } => name.clone(),
        Sync => request.manager.name().to_owned(),
        ClearCache { files } => {
            let size = bytes(
                files
                    .iter()
                    .fold(0_u64, |n, file| n.saturating_add(file.size)),
            );
            let count = files.len();
            if zh {
                format!("{count} 个文件 · {size}")
            } else {
                format!("{count} files · {size}")
            }
        }
        InstallMdm => "Mister Download Manager".into(),
        action => {
            let id = action.package_id().unwrap_or_default();
            let mut label = if request.manager.installed_only() {
                id.rsplit_once(" [").map_or(id, |(name, _)| name).to_owned()
            } else if let Some(name) = id.strip_suffix("@global") {
                format!("{name} ({})", if zh { "全局" } else { "global" })
            } else {
                id.to_owned()
            };
            let version = match action {
                Reset { version, .. } => version,
                _ => &request.target_version,
            };
            if let Some(version) = version {
                label.push_str(" @ ");
                label.push_str(version);
            }
            label
        }
    }
}

pub fn command(request: &Request) -> String {
    match request.manager {
        ManagerId::Windows => String::new(),
        ManagerId::Scoop => scoop_command(&request.action),
        ManagerId::Winget => winget_command(request),
        ManagerId::Npm | ManagerId::Pnpm | ManagerId::Bun | ManagerId::Cargo => {
            global_command(request)
        }
    }
}

fn scoop_command(action: &Action) -> String {
    use Action::*;
    let verb = match action {
        Sync => return "scoop update".into(),
        AddBucket { name, url } => {
            return match url {
                Some(url) => format!("scoop bucket add {name} {url}"),
                None => format!("scoop bucket add {name}"),
            };
        }
        RemoveBucket { name } => return format!("scoop bucket rm {name}"),
        ClearCache { .. } | InstallMdm => return String::new(),
        Install { .. } => "install",
        Update { .. } => "update",
        Download { .. } => "download",
        Uninstall { .. } => "uninstall",
        Hold { .. } => "hold",
        Unhold { .. } => "unhold",
        Cleanup { .. } => "cleanup",
        Reset { .. } => "reset",
    };
    let id = action.package_id().unwrap_or_default();
    let target = id.strip_suffix("@global").unwrap_or(id);
    let name = target.rsplit('/').next().unwrap_or(target);
    let args = match action {
        Install { .. } | Download { .. } => target.to_owned(),
        Reset {
            version: Some(version),
            ..
        } => format!("{name}@{version}"),
        Reset { .. } => name.to_owned(),
        _ if id.ends_with("@global") => format!("{name} --global"),
        _ => name.to_owned(),
    };
    format!("scoop {verb} {args}")
}

fn winget_command(request: &Request) -> String {
    use Action::*;
    let source = request
        .source
        .as_ref()
        .map_or("winget", |s| s.name.as_str());
    let verb = match request.action {
        Sync => return format!("winget source update --name {source} --disable-interactivity"),
        Install { .. } | InstallMdm => "install",
        Update { .. } => "upgrade",
        Uninstall { .. } => "uninstall",
        Hold { .. } => "pin add",
        Unhold { .. } => "pin remove",
        _ => return String::new(),
    };
    let id = request.action.package_id().unwrap_or(MDM_ID);
    let mut cmd =
        format!("winget {verb} --id {id} --exact --source {source} --disable-interactivity");
    if matches!(request.action, Hold { .. }) {
        cmd.push_str(" --blocking");
    }
    if matches!(request.action, Install { .. } | InstallMdm) {
        cmd.push_str(" --no-upgrade");
    }
    if matches!(request.action, Install { .. } | InstallMdm | Update { .. }) {
        cmd.push_str(" --silent --accept-package-agreements --accept-source-agreements");
    }
    cmd
}

fn global_command(request: &Request) -> String {
    use Action::*;
    let manager = request.manager.id();
    let target = request.target_version.as_deref();
    match (&request.action, request.manager) {
        (Uninstall { id }, ManagerId::Cargo) => format!("cargo uninstall {id}"),
        (Install { id } | Update { id }, ManagerId::Cargo) => target
            .map(|v| format!("cargo install {id} --version {v}"))
            .unwrap_or_default(),
        (Uninstall { id }, ManagerId::Npm) => format!("npm uninstall --global {id}"),
        (Uninstall { id }, _) => format!("{manager} remove --global {id}"),
        (Install { id } | Update { id }, _) => {
            let verb = if request.manager == ManagerId::Npm {
                "install"
            } else {
                "add"
            };
            target
                .map(|v| format!("{manager} {verb} --global {id}@{v}"))
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

pub fn destructive(request: &Request) -> bool {
    matches!(
        request.action,
        Action::Uninstall { .. }
            | Action::Cleanup { .. }
            | Action::RemoveBucket { .. }
            | Action::ClearCache { .. }
    )
}

pub fn notice(request: &Request, zh: bool) -> Option<&'static str> {
    use Action::*;
    use ManagerId::*;
    let (cn, en) = match (request.manager, &request.action) {
        (Scoop, Uninstall { .. }) => (
            "将移除程序和快捷方式，保留 Scoop 管理的持久化数据。",
            "The app and shortcuts will be removed. Scoop persist data will be kept.",
        ),
        (Scoop, Cleanup { .. }) => (
            "删除非当前版本的文件。清理后无法再切换到这些版本。",
            "All other installed versions will be removed and unavailable for rollback.",
        ),
        (
            Scoop,
            Reset {
                version: Some(_), ..
            },
        ) => (
            "Scoop 将切换当前版本并重新创建命令链接。",
            "Scoop will switch the current version and rebuild shims.",
        ),
        (Scoop, ClearCache { .. }) => (
            "仅删除所选缓存文件，不影响已安装的软件。此操作无法撤销。",
            "Only selected downloads will be removed. Installed apps are unaffected. This cannot be undone.",
        ),
        (Scoop, AddBucket { .. }) => (
            "此软件源中的安装脚本可以在本机执行。请确认仓库来自可信来源。",
            "Manifests can execute installation scripts. Add only repositories you trust.",
        ),
        (Scoop, RemoveBucket { .. }) => (
            "已安装的软件会保留。重新添加此源之前，相关软件可能无法获得更新。",
            "Installed apps remain. Updates may be unavailable until this bucket is added again.",
        ),
        (Winget, Install { .. } | Update { .. } | InstallMdm) => (
            "将接受所选 WinGet 软件包和来源的协议。请先核对发布者和许可。安装时可能需要管理员授权。",
            "This accepts the WinGet package and source agreements. Check the publisher and license first. Windows may ask for administrator approval.",
        ),
        (Windows, Uninstall { .. }) => (
            "Windows 将调用程序的卸载器或移除当前用户的商店应用。请先保存工作并核对发布者。",
            "Windows will start the registered uninstaller or remove the Store app for this user. Save your work and verify the publisher.",
        ),
        (Winget, Uninstall { .. }) => (
            "WinGet 将运行此程序的卸载器。请先保存工作，卸载器可能同时移除程序数据。",
            "WinGet will run the uninstaller. Save your work first. Application data may be removed.",
        ),
        (Winget, Hold { .. }) => (
            "将在 WinGet 中阻止单独和批量升级。软件自身的自动更新仍可能生效。",
            "This blocking pin prevents individual and bulk upgrades through WinGet. Apps may still update themselves.",
        ),
        (Winget, Unhold { .. }) => (
            "将移除 WinGet 中已有的锁定规则和版本范围，解除后不会立即升级。",
            "This removes the WinGet pin, including any version constraint. The current version stays installed.",
        ),
        (Cargo, Install { .. } | Update { .. }) => (
            "将编译并安装命令行工具，构建脚本可以执行代码。只有提供可执行程序的 crate 才能安装。",
            "This builds a CLI and can run build scripts. Only crates with executable targets can be installed.",
        ),
        (Npm | Pnpm | Bun, Install { .. } | Update { .. }) => (
            "将安装到所选管理器的全局目录，安装脚本可能执行代码。请核对包名和版本。",
            "Installs globally using the selected manager. Install scripts may run code. Check the name and version.",
        ),
        (Npm | Pnpm | Bun | Cargo, Uninstall { .. }) => (
            "将从所选管理器的全局目录移除该软件包和它提供的命令。",
            "Remove the package and its commands from the selected global installation.",
        ),
        _ => return None,
    };
    Some(if zh { cn } else { en })
}

/// Detect physical collisions across CLI aliases as well as same-name installs
/// from different Scoop buckets. The queue repeats this check authoritatively.
pub fn conflicting_destination(rows: &[&Row]) -> Option<String> {
    let mut seen = HashSet::new();
    for row in rows {
        let destination = if let Some(instance) = &row.instance {
            (
                row.manager.ecosystem(),
                Some(&instance.root_key),
                row.id.to_ascii_lowercase(),
            )
        } else if row.manager == ManagerId::Scoop && row.installed.is_none() {
            (row.manager.id(), None, row.name.to_ascii_lowercase())
        } else {
            continue;
        };
        if !seen.insert(destination) {
            return Some(row.name.clone());
        }
    }
    None
}

/// A shared bin directory warrants a warning even when package trees differ.
pub fn shared_directories(
    requests: &[Request],
    inventories: &Inventories,
    zh: bool,
) -> Vec<String> {
    let mut result = Vec::new();
    for bin in [false, true] {
        let mut paths = BTreeMap::new();
        for (manager, inventory) in inventories {
            let Some(instance) = &inventory.instance else {
                continue;
            };
            let (key, path) = if bin {
                (&instance.bin_key, &instance.bin)
            } else {
                (&instance.root_key, &instance.root)
            };
            let (_, names, selected) = paths.entry(key).or_insert((path, Vec::new(), false));
            names.push(manager.name());
            *selected |= requests
                .iter()
                .any(|req| req.manager == *manager && req.instance.as_ref() == Some(&instance.key));
        }
        let label = match (bin, zh) {
            (false, true) => "共用全局目录",
            (true, true) => "共用命令目录",
            (false, false) => "Shared global directory",
            (true, false) => "Shared command directory",
        };
        for (path, names, selected) in paths.into_values() {
            if selected && names.len() > 1 {
                result.push(format!(
                    "{} · {label} · {}",
                    names.join(" / "),
                    path.display()
                ));
            }
        }
    }
    result
}
