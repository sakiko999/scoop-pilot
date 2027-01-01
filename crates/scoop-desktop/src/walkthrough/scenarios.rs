//! Exercise the same focus and hit testing paths as a user. Inventory and jobs
//! are the built-in preview fixtures; no installed package or user file is touched.
use super::*;
use crate::catalog::Status;
use scoop_engine::{DownloadState, Phase};
use std::time::Instant;

impl Walkthrough<'_> {
    pub(super) async fn workspace(&mut self) -> Result<()> {
        for key in ["ctrl-f", "g", "i", "t"] {
            self.key(key)?;
        }
        ensure!(
            self.update(|app, _, _| app.query == "git"
                && app.online.term.is_empty()
                && app.library.filters.view == View::Installed)?,
            "typing must only filter local results"
        );
        self.key("enter")?;
        ensure!(
            self.update(|app, _, _| app.library.filters.view == View::Catalog
                && app.online.term == "git"
                && !app.online.results.is_empty())?,
            "Enter did not search the enabled managers"
        );
        self.key("escape")?;
        self.click("packages")?;
        self.click("manager")?;
        for key in ["home", "down", "enter"] {
            self.key(key)?;
        }
        ensure!(
            self.update(|app, _, _| app.library.filters.manager == Some(ManagerId::Scoop))?,
            "keyboard manager selection"
        );
        self.click("manager")?;
        self.key("home")?;
        self.key("enter")?;
        self.click("section-update")?;
        self.key("ctrl-a")?;
        ensure!(
            self.update(|a, _, _| {
                !a.library.marks.is_empty()
                    && a.library.marks.iter().all(|k| {
                        a.library
                            .index
                            .find(k)
                            .is_some_and(|r| r.status != Status::Update)
                    })
            })?,
            "select all included folded rows"
        );
        self.key("ctrl-a")?;
        self.click("section-update")?;
        self.mouse("row-scoop-main/git", MouseButton::Right)?;
        ensure!(
            self.update(|a, _, _| a.library.menu.is_some())?,
            "missing package menu"
        );
        self.capture("menu").await?;
        self.key("escape")?;
        self.click("row-scoop-main/git")?;
        self.click("star-item")?;
        self.query("is:starred")?;
        self.click("row-scoop-main/git")?;
        self.click("star-item")?;
        self.query("")?;
        self.click("packages")?;
        self.key("home")?;
        self.key("delete")?;
        ensure!(
            self.update(|a, _, _| matches!(a.dialog, Some(Dialog::Review(_))))?,
            "delete must request confirmation"
        );
        self.key("escape")?;
        self.click("packages")?;
        Ok(())
    }

    pub(super) async fn index_source(&mut self) -> Result<()> {
        self.click("manager-index")?;
        self.click("select-index-demo-mirror")?;
        self.click("test-index")?;
        self.click("apply-index")?;
        ensure!(
            self.update(|a, _, _| a
                .settings
                .manager_sources
                .get(&ManagerId::Winget)
                .is_some_and(|s| s.name == "demo-mirror"))?,
            "source selection"
        );
        self.capture("index").await?;
        self.click("restore-index")?;
        ensure!(
            self.update(|a, _, _| !a.settings.manager_sources.contains_key(&ManagerId::Winget))?,
            "restore default source"
        );
        Ok(())
    }

    pub(super) async fn cache_review(&mut self) -> Result<()> {
        self.click("cache-old")?;
        self.click("cache-select-all")?;
        self.click("delete-cache")?;
        ensure!(
            self.update(|a, _, _| matches!(a.dialog, Some(Dialog::Review(_))))?,
            "missing cache review"
        );
        self.capture("cleanup").await?;
        // A newer scan must invalidate a pending removal even when the same
        // filename is still present in the new catalog.
        self.update(|a, _, cx| a.refresh(cx))?;
        self.click("confirm")?;
        ensure!(
            self.update(|a, _, _| a.tasks.is_empty() && a.dialog.is_none())?,
            "cache review accepted after the catalog changed"
        );
        self.click("cache-all")?;
        Ok(())
    }

    pub(super) async fn until_phase(&mut self, phase: Phase) -> Result<()> {
        let start = Instant::now();
        loop {
            let actual = self.update(|a, _, _| a.tasks.front().map(|t| t.phase))?;
            if actual == Some(phase) {
                return Ok(());
            }
            ensure!(
                start.elapsed() < Duration::from_secs(14),
                "expected {phase:?}, saw {actual:?}"
            );
            self.settle(90).await;
        }
    }

    pub(super) async fn queue_controls(&mut self) -> Result<()> {
        self.until_phase(Phase::Succeeded).await?;
        self.transfer_scaling().await?;
        ensure!(
            self.update(|a, _, _| a
                .tasks
                .front()
                .and_then(|t| t.downloads.front())
                .is_some_and(|d| d.state == DownloadState::Verified))?,
            "transfer was never verified"
        );
        self.click("packages")?;
        self.click("row-scoop-main/git")?;
        self.click("op-Download")?;
        self.click("view-task")?;
        self.until_phase(Phase::Downloading).await?;
        self.click("cancel-task")?;
        ensure!(
            self.update(|a, _, _| matches!(a.dialog, Some(Dialog::Cancel(_))))?,
            "running task must require confirmation"
        );
        self.click("confirm")?;
        self.until_phase(Phase::Cancelled).await?;
        ensure!(
            self.update(|a, _, _| a.library.active.is_empty()
                && a.tasks[0].downloads[0].state == DownloadState::Cancelled)?,
            "cancelled job still active"
        );
        self.query("main/git")?;
        self.click("retry-task")?;
        ensure!(
            self.update(|a, _, _| a.query.is_empty()
                && a.tasks.len() == 3
                && a.tasks[0].phase.active()
                && a.tasks[0].request == a.tasks[1].request)?,
            "retry must select a fresh job for the same package"
        );
        self.until_phase(Phase::Downloading).await?;
        self.click("cancel-task")?;
        self.click("confirm")?;
        self.click("clear-history")?;
        self.click("confirm")?;
        ensure!(
            self.update(
                |a, _, _| a.tasks.is_empty() && a.toast.as_ref().is_none_or(|t| t.task.is_none())
            )?,
            "clearing history left a stale task link"
        );
        Ok(())
    }
}
