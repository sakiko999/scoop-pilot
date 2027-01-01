//! Exercise the production GPUI-to-engine path on an isolated Windows runner.
//! Compiled only with ui-test, separate from the non-mutating --demo mode.
use super::*;
use scoop_engine::{Backend, Phase};
use std::{env, fs, time::Instant};

const ID: &str = "main/pilot-fixture";
const ROW: &str = "row-scoop-main/pilot-fixture";

pub(crate) fn requested() -> bool {
    env::args_os().any(|v| v == "--test-scoop")
}

pub(crate) fn profile() -> Result<(PathBuf, Settings)> {
    ensure!(cfg!(all(windows, target_arch = "x86_64")));
    ensure!(env::var("GITHUB_ACTIONS")? == "true");
    ensure!(env::var("RUNNER_ENVIRONMENT")? == "github-hosted");
    ensure!(env::var("RUNNER_OS")? == "Windows");
    ensure!(env::args_os().any(|a| a == "--snapshots"));
    let temp = PathBuf::from(env::var_os("RUNNER_TEMP").context("missing RUNNER_TEMP")?);
    let root = PathBuf::from(env::var_os("SCOOP").context("missing SCOOP")?);
    let base = root.parent().context("missing temporary directory")?;
    ensure!(temp.is_absolute() && base.parent() == Some(temp.as_path()));
    ensure!(
        base.file_name()
            .is_some_and(|v| v.to_string_lossy().starts_with("pilot GPUI 试用-"))
    );
    ensure!(root == base.join("Scoop") && root.canonicalize()?.starts_with(temp.canonicalize()?));
    ensure!(env::var_os("SCOOP_GLOBAL").as_deref() == Some(base.join("global").as_os_str()));
    ensure!(env::var_os("SCOOP_CACHE").as_deref() == Some(root.join("cache").as_os_str()));
    let data = fs::read(root.join("buckets/main/bucket/pilot-fixture.json"))?;
    let manifest: serde_json::Value = serde_json::from_slice(&data)?;
    let url = url::Url::parse(manifest["url"].as_str().context("missing fixture URL")?)?;
    ensure!(url.host_str() == Some("127.0.0.1") && url.path() == "/pilot.txt");
    let dir = base.join("gpui");
    fs::create_dir(&dir)?;
    Ok((
        dir,
        Settings {
            root: Some(root),
            backend: Backend::Native,
            theme: Theme::Light,
            disabled_managers: ManagerId::ALL
                .into_iter()
                .filter(|id| *id != ManagerId::Scoop)
                .map(|id| id.id().to_owned())
                .collect(),
            ..Settings::default()
        },
    ))
}

impl Walkthrough<'_> {
    async fn finished_operation(&mut self, count: usize) -> Result<()> {
        let start = Instant::now();
        loop {
            let phase =
                self.update(|app, _, _| (app.tasks.len() == count).then(|| app.tasks[0].phase))?;
            if phase == Some(Phase::Succeeded) {
                return Ok(());
            }
            if phase.is_some_and(|p| !p.active()) || start.elapsed() > Duration::from_secs(72) {
                let error = self.update(|a, _, _| {
                    a.tasks
                        .front()
                        .and_then(|t| t.error.clone())
                        .or_else(|| a.toast.as_ref().map(|t| t.message.clone()))
                })?;
                anyhow::bail!("Scoop operation {count} ended in {phase:?} · {error:?}")
            }
            self.settle(150).await;
        }
    }

    async fn cleanup_idle(&mut self) -> Result<()> {
        let start = Instant::now();
        loop {
            let (busy, message) = self.update(|a, _, _| {
                (
                    a.cleanup.busy || a.refreshing,
                    match &a.dialog {
                        Some(Dialog::Text { text, .. }) => Some(text.clone()),
                        _ => None,
                    },
                )
            })?;
            ensure!(message.is_none(), "unexpected recovery error: {message:?}");
            if !busy {
                return Ok(());
            }
            ensure!(
                start.elapsed() < Duration::from_secs(40),
                "recovery timeout"
            );
            self.settle(120).await;
        }
    }

    pub(super) async fn scoop_lifecycle(&mut self) -> Result<()> {
        let start = Instant::now();
        while self.update(|a, _, _| a.loading)? {
            ensure!(
                start.elapsed() < Duration::from_secs(45),
                "engine initialization timeout"
            );
            self.settle(100).await;
        }
        let root = self
            .update(|app, _, _| {
                let c = app.catalog.as_ref()?;
                let env = &c.environment;
                (app.engine.is_some()
                    && !app.demo
                    && app.ready(ManagerId::Scoop)
                    && app.settings.root.as_ref() == Some(&env.root)
                    && env.cache == env.root.join("cache")
                    && c.packages.len() == 1
                    && c.package(ID)?.installed.is_none())
                .then(|| env.root.clone())
            })?
            .context("The disposable Scoop fixture must be the only visible package")?;
        self.key("ctrl-2")?;
        self.click(ROW)?;
        self.click("op-Install")?;
        self.finished_operation(1).await?;
        let installed = root.join("apps/pilot-fixture/current/pilot.txt");
        ensure!(fs::read(&installed)? == b"Scoop Pilot integration test\n");
        self.key("ctrl-1")?;
        ensure!(
            self.update(|a, _, _| a
                .library
                .index
                .rows
                .iter()
                .any(|r| r.id == ID && r.installed.as_deref() == Some("1.0.0"))
                && a.library.active.is_empty())?,
            "installation did not reach the package table"
        );
        self.click(ROW)?;
        self.capture("scoop-installed").await?;
        let persisted = root.join("persist/pilot-fixture");
        let note = persisted.join("user-settings.txt");
        fs::create_dir_all(&persisted)?;
        let sample = "Scoop Pilot · 可恢复的配置\n".as_bytes();
        fs::write(&note, sample)?;
        self.click("op-Uninstall")?;
        ensure!(
            self.update(|a, _, _| matches!(a.dialog, Some(Dialog::Review(_))))?,
            "missing uninstall confirmation"
        );
        self.click("confirm")?;
        self.finished_operation(2).await?;
        ensure!(
            !installed.exists(),
            "Scoop did not uninstall the private fixture"
        );
        ensure!(
            self.update(|a, _, _| a
                .library
                .index
                .rows
                .iter()
                .any(|r| r.id == ID && r.installed.is_none())
                && a.library.active.is_empty())?,
            "stale installed row"
        );
        self.click("view-task")?;
        ensure!(self.update(|a, _, _| {
            a.page == Page::Tasks
                && a.tasks.iter().all(|job| {
                    job.request.action.package_id() == Some(ID) && job.phase == Phase::Succeeded
                })
        })?);
        self.capture("scoop-log").await?;
        diagnostics("Verified GPUI installation, live catalog refresh, uninstall and task log");
        let problems = self
            .update(|a, _, _| {
                a.tasks
                    .front()
                    .and_then(|t| t.leftovers.as_ref())
                    .map(|r| r.issues.clone())
            })?
            .context("No uninstall scan")?;
        ensure!(
            problems.is_empty(),
            "unexpected skipped targets: {problems:?}"
        );
        ensure!(
            fs::read(&note)? == sample,
            "automatic scan must leave user files intact"
        );
        self.click("cache")?;
        let n = self
            .update(|a, _, _| a.cleanup.row_for(&persisted))?
            .context("persist folder missing from report")?;
        self.click(&format!("residue-line-{n}"))?;
        ensure!(self.update(|a, _, _| a.cleanup.selected_count())? == 1);
        self.capture("scoop-cleanup").await?;
        self.click("quarantine")?;
        self.click("confirm")?;
        self.cleanup_idle().await?;
        ensure!(
            !persisted.try_exists()?,
            "quarantine failed for private fixture"
        );
        self.click("cleanup-history")?;
        self.cleanup_idle().await?;
        let n = self
            .update(|a, _, _| a.cleanup.row_for(&persisted))?
            .context("persist backup missing")?;
        self.click(&format!("residue-line-{n}"))?;
        ensure!(self.update(|a, _, _| a.cleanup.selected_count())? == 1);
        self.capture("scoop-recovery").await?;
        self.click("restore")?;
        self.click("confirm")?;
        self.cleanup_idle().await?;
        ensure!(fs::read(&note)? == sample, "restored bytes differ");
        ensure!(self.update(|a, _, _| a.cleanup.row_for(&persisted).is_none())?);
        diagnostics("Verified GPUI leftover discovery, quarantine and byte-exact restore");
        Ok(())
    }
}
