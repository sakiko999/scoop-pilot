use crate::cache::{
    cache_filename, cache_path_for, clear_cache, normalize_scoop_checksum, scan_cache,
    strip_scoop_url_fragment,
};
use crate::env::ScoopPaths;
use crate::manifest::scan_workspace_packages;
use crate::mdm::{
    MdmCliEvent, MdmCliOptions, MdmError, MdmIpcClient, detect_mdm, find_mdm_cli,
    run_mdm_cli_download,
};
use scoop_view_logic::{
    AppPreferences, BucketSummary, CacheEntry, DownloadBackend, DownloadEngineKind, DownloadStatus,
    DownloadTask, MdmEnvironmentStatus, MdmIntegrationMode, PackageRow,
};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ScoopOpError {
    #[error("MDM download failed: {0}")]
    Mdm(#[from] MdmError),
    #[error("scoop command failed (exit {code}): {stderr}")]
    ScoopCli { code: i32, stderr: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    WorkspaceLoaded {
        packages: Vec<PackageRow>,
        buckets: Vec<BucketSummary>,
        cache: Vec<CacheEntry>,
        mdm: MdmEnvironmentStatus,
    },
    DownloadUpdated(DownloadTask),
    LogLine(String),
    OperationFinished {
        summary: String,
        succeeded: bool,
    },
}

pub struct ScoopEngine {
    pub paths: ScoopPaths,
}

impl ScoopEngine {
    pub fn new(prefs: &AppPreferences) -> Self {
        let paths = ScoopPaths::discover(prefs.scoop_root_override.as_deref());
        Self { paths }
    }

    pub fn load_snapshot(&self, prefs: &AppPreferences) -> EngineEvent {
        let (packages, buckets) = scan_workspace_packages(&self.paths);
        let cache = scan_cache(&self.paths.cache_dir);
        let mdm = detect_mdm(prefs.mdm_cli_override.as_deref());
        EngineEvent::WorkspaceLoaded {
            packages,
            buckets,
            cache,
            mdm,
        }
    }

    /// Installs or updates a Scoop package.
    /// When Mister Download Manager is available and enabled, pre-fetches all manifest URLs
    /// into Scoop's cache directory with multi-connection acceleration & hash verification,
    /// then delegates extraction, shims, persist dirs, and hooks to `scoop install`/`scoop update`.
    pub fn install_or_update<F>(
        &self,
        pkg: &PackageRow,
        is_update: bool,
        prefs: &AppPreferences,
        cancel_flag: &Arc<AtomicBool>,
        mut emit: F,
    ) -> Result<(), ScoopOpError>
    where
        F: FnMut(EngineEvent),
    {
        let use_mdm = !matches!(prefs.download_backend, DownloadBackend::ScoopNative);
        let mdm_cli = find_mdm_cli(prefs.mdm_cli_override.as_deref());

        if use_mdm && !pkg.download_urls.is_empty() {
            match (prefs.mdm_mode, mdm_cli) {
                (MdmIntegrationMode::HeadlessCli, Some(cli_path)) => {
                    for (idx, raw_url) in pkg.download_urls.iter().enumerate() {
                        let (clean_url, _) = strip_scoop_url_fragment(raw_url);
                        let target_path = cache_path_for(
                            &self.paths.cache_dir,
                            &pkg.name,
                            &pkg.latest_version,
                            raw_url,
                        );
                        if target_path.exists() {
                            emit(EngineEvent::LogLine(format!(
                                "[cache hit] {}",
                                target_path.display()
                            )));
                            continue;
                        }

                        let checksum = pkg
                            .hashes
                            .get(idx)
                            .and_then(|h| normalize_scoop_checksum(h));
                        let mut task = DownloadTask {
                            id: format!("{}#{}#{}", pkg.name, pkg.latest_version, idx),
                            app_name: pkg.name.clone(),
                            bucket: pkg.bucket.clone(),
                            version: pkg.latest_version.clone(),
                            url: clean_url.to_owned(),
                            target_path: target_path.to_string_lossy().into_owned(),
                            expected_checksum: checksum.clone(),
                            engine: DownloadEngineKind::MdmCli,
                            status: DownloadStatus::Downloading,
                            downloaded_bytes: 0,
                            total_bytes: None,
                            speed_bps: 0,
                            connections: prefs.clamped_connections(),
                            segments: prefs.clamped_connections(),
                            resume_state_path: None,
                            mdm_ipc_id: None,
                            error: None,
                        };
                        emit(EngineEvent::DownloadUpdated(task.clone()));

                        let opts = MdmCliOptions {
                            connections: prefs.clamped_connections(),
                            checksum,
                            proxy: prefs.mdm_proxy.clone(),
                            dns: prefs.mdm_dns.clone(),
                            adapter: prefs.mdm_adapter.clone(),
                            user_agent: None,
                        };

                        let res = run_mdm_cli_download(
                            &cli_path,
                            clean_url,
                            &target_path,
                            &opts,
                            cancel_flag,
                            |ev| match ev {
                                MdmCliEvent::Progress {
                                    downloaded,
                                    size,
                                    speed,
                                    connections,
                                    segments,
                                } => {
                                    task.downloaded_bytes = downloaded;
                                    task.total_bytes = size;
                                    task.speed_bps = speed;
                                    task.connections = connections;
                                    task.segments = segments;
                                    task.status = DownloadStatus::Downloading;
                                    emit(EngineEvent::DownloadUpdated(task.clone()));
                                }
                                MdmCliEvent::Paused { state } => {
                                    task.status = DownloadStatus::Paused;
                                    task.resume_state_path = Some(state);
                                    emit(EngineEvent::DownloadUpdated(task.clone()));
                                }
                                MdmCliEvent::Done { size, .. } => {
                                    task.downloaded_bytes = size;
                                    task.total_bytes = Some(size);
                                    task.speed_bps = 0;
                                    task.status = DownloadStatus::Installing;
                                    emit(EngineEvent::DownloadUpdated(task.clone()));
                                }
                                MdmCliEvent::Error { message } => {
                                    task.status = DownloadStatus::Failed;
                                    task.error = Some(message);
                                    emit(EngineEvent::DownloadUpdated(task.clone()));
                                }
                                MdmCliEvent::Through { service } => {
                                    emit(EngineEvent::LogLine(format!(
                                        "[MDM] downloading via {service}"
                                    )));
                                }
                            },
                        );

                        if let Err(err) = res {
                            task.status = DownloadStatus::Failed;
                            task.error = Some(err.to_string());
                            emit(EngineEvent::DownloadUpdated(task));
                            return Err(ScoopOpError::Mdm(err));
                        }
                    }
                }
                (MdmIntegrationMode::RunningAppIpc, _) => {
                    if let Ok(ipc) = MdmIpcClient::discover() {
                        for (idx, raw_url) in pkg.download_urls.iter().enumerate() {
                            let (clean_url, _) = strip_scoop_url_fragment(raw_url);
                            let fname = cache_filename(&pkg.name, &pkg.latest_version, raw_url);
                            let idem = format!("scoop-pilot-{}-{}-{}", pkg.name, pkg.latest_version, idx);
                            ipc.add_download(
                                clean_url,
                                &self.paths.cache_dir,
                                &fname,
                                Some(&idem),
                            )?;
                            emit(EngineEvent::LogLine(format!(
                                "[MDM IPC] queued {fname} in Mister Download Manager"
                            )));
                        }
                    } else if matches!(prefs.download_backend, DownloadBackend::MdmOnly) {
                        return Err(ScoopOpError::Mdm(MdmError::IpcNotAvailable));
                    }
                }
                (_, None) if matches!(prefs.download_backend, DownloadBackend::MdmOnly) => {
                    return Err(ScoopOpError::Mdm(MdmError::CliNotFound));
                }
                (_, None) => {
                    emit(EngineEvent::LogLine(
                        "[MDM] CLI not found, falling back to Scoop native downloader".to_owned(),
                    ));
                }
            }
        }

        let subcmd = if is_update { "update" } else { "install" };
        let target = if is_update {
            pkg.name.clone()
        } else {
            pkg.canonical_id()
        };
        run_scoop_command(&[subcmd, &target], &mut emit)?;

        if !pkg.download_urls.is_empty() {
            emit(EngineEvent::DownloadUpdated(DownloadTask {
                id: format!("{}#{}#0", pkg.name, pkg.latest_version),
                app_name: pkg.name.clone(),
                bucket: pkg.bucket.clone(),
                version: pkg.latest_version.clone(),
                url: pkg.download_urls[0].clone(),
                target_path: String::new(),
                expected_checksum: None,
                engine: DownloadEngineKind::MdmCli,
                status: DownloadStatus::Completed,
                downloaded_bytes: 0,
                total_bytes: None,
                speed_bps: 0,
                connections: 0,
                segments: 0,
                resume_state_path: None,
                mdm_ipc_id: None,
                error: None,
            }));
        }

        Ok(())
    }

    pub fn uninstall_package<F>(&self, name: &str, mut emit: F) -> Result<(), ScoopOpError>
    where
        F: FnMut(EngineEvent),
    {
        run_scoop_command(&["uninstall", name], &mut emit)
    }

    pub fn set_hold<F>(&self, name: &str, hold: bool, mut emit: F) -> Result<(), ScoopOpError>
    where
        F: FnMut(EngineEvent),
    {
        let sub = if hold { "hold" } else { "unhold" };
        run_scoop_command(&[sub, name], &mut emit)
    }

    pub fn update_buckets<F>(&self, mut emit: F) -> Result<(), ScoopOpError>
    where
        F: FnMut(EngineEvent),
    {
        run_scoop_command(&["update"], &mut emit)
    }

    pub fn add_bucket<F>(
        &self,
        name: &str,
        repo_url: Option<&str>,
        mut emit: F,
    ) -> Result<(), ScoopOpError>
    where
        F: FnMut(EngineEvent),
    {
        match repo_url.filter(|s| !s.trim().is_empty()) {
            Some(url) => run_scoop_command(&["bucket", "add", name, url], &mut emit),
            None => run_scoop_command(&["bucket", "add", name], &mut emit),
        }
    }

    pub fn remove_bucket<F>(&self, name: &str, mut emit: F) -> Result<(), ScoopOpError>
    where
        F: FnMut(EngineEvent),
    {
        run_scoop_command(&["bucket", "rm", name], &mut emit)
    }

    pub fn cleanup_cache_files(&self, filter_app: Option<&str>) -> Result<(usize, u64), ScoopOpError> {
        Ok(clear_cache(&self.paths.cache_dir, filter_app)?)
    }
}

fn run_scoop_command<F>(args: &[&str], emit: &mut F) -> Result<(), ScoopOpError>
where
    F: FnMut(EngineEvent),
{
    emit(EngineEvent::LogLine(format!("> scoop {}", args.join(" "))));

    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg("scoop").args(args);
        c
    } else {
        let mut c = Command::new("scoop");
        c.args(args);
        c
    };

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            emit(EngineEvent::LogLine(line));
        }
    }
    let mut stderr_buf = String::new();
    if let Some(stderr) = child.stderr.take() {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            emit(EngineEvent::LogLine(format!("[stderr] {line}")));
            stderr_buf.push_str(&line);
            stderr_buf.push('\n');
        }
    }

    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(ScoopOpError::ScoopCli {
            code: status.code().unwrap_or(-1),
            stderr: stderr_buf,
        })
    }
}
