//! Drive the real controls against a fully in-memory application and vault.
use super::*;
use scoop_engine::{Backend, Mode, Phase};

impl Walkthrough<'_> {
    pub(super) async fn uninstall_cleanup(&mut self) -> Result<()> {
        self.viewport(1210., 790.).await?;
        self.text_size(100)?;
        self.update(|a, w, cx| {
            a.go(Page::Packages, w, cx);
            a.configure(
                Settings {
                    theme: Theme::Light,
                    language: Language::Zh,
                    backend: Backend::Auto,
                    mode: Mode::Cli,
                    ..a.settings.clone()
                },
                cx,
            );
        })?;
        self.click("cache")?;
        self.visible(&["find-leftovers", "find-broken"])?;
        self.capture("cleanup-start").await?;
        self.viewport(640., 400.).await?;
        self.text_size(225)?;
        self.visible(&["find-leftovers", "find-broken", "mdm-status"])?;
        self.capture("text-cleanup-start").await?;
        self.text_size(100)?;
        self.viewport(1210., 790.).await?;
        self.click("mdm-status")?;
        ensure!(self.update(|a, _, _| a.page == Page::Settings)?);
        self.click("connection-1")?;
        ensure!(self.update(|a, _, _| a.settings.mode == Mode::Ipc)?);
        self.capture("mdm").await?;
        self.click("backend-1")?;
        ensure!(self.update(|a, _, _| a.settings.backend == Backend::Native)?);
        self.click("backend-0")?;
        self.click("connection-0")?;
        self.click("packages")?;
        self.query("Willow Reader")?;
        self.click("row-windows-Willow Reader")?;
        self.capture("failed-installer").await?;
        self.click("scan-broken")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 5);
        self.click("keep-residue")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 0);
        self.click("packages")?;
        self.query("Willow Notes")?;
        self.click("row-windows-Willow Notes")?;
        self.click("op-Uninstall")?;
        self.click("toggle-leftovers")?;
        ensure!(self.update(|a, _, _| matches!(&a.dialog,Some(Dialog::Review(r)) if !r.scan))?);
        self.click("toggle-leftovers")?;
        self.capture("uninstall-review").await?;
        self.click("confirm")?;
        self.until_phase(Phase::Succeeded).await?;
        self.click("view-leftovers")?;
        ensure!(self.update(|a, _, _| a.page == Page::Cache
            && a.cleanup.count() == 4
            && a.cleanup.selected_count() == 0)?);
        self.click("residue-line-0")?;
        ensure!(self.update(|a, _, _| a.cleanup.selected_count())? == 1);
        self.click("cleanup-registry")?;
        ensure!(self.update(|a, _, _| a.cleanup.selected_count())? == 0);
        self.click("residue-details-0")?;
        ensure!(self.update(
            |a, _, _| matches!(&a.dialog,Some(Dialog::Text{text,..}) if text.contains("HKCU"))
        )?);
        self.click("dismiss")?;
        self.click("cleanup-all")?;
        self.click("residue-line-0")?;
        self.click("residue-line-3")?;
        self.capture("leftovers").await?;
        self.click("quarantine")?;
        self.capture("leftover-review").await?;
        self.click("dismiss")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 4);
        self.click("quarantine")?;
        self.click("confirm")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 2);
        self.click("cleanup-history")?;
        self.click("residue-line-0")?;
        self.capture("quarantine").await?;
        self.click("restore")?;
        self.click("confirm")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 3);
        self.click("cleanup-select-all")?;
        self.click("purge")?;
        self.click("dismiss")?;
        self.click("purge")?;
        self.click("confirm")?;
        self.click("cleanup-leftovers")?;
        self.click("find-broken")?;
        self.query("Willow Reader")?;
        self.click("find-leftovers")?;
        self.click("cleanup-registry")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 8);
        self.capture("broken-entry").await?;
        self.click("cleanup-all")?;
        self.click("residue-line-0")?;
        self.update(|a, _, cx| {
            a.configure(
                Settings {
                    theme: Theme::Dark,
                    language: Language::En,
                    ..a.settings.clone()
                },
                cx,
            )
        })?;
        self.viewport(640., 400.).await?;
        self.text_size(225)?;
        self.visible(&[
            "cleanup-cache",
            "cleanup-history",
            "find-leftovers",
            "quarantine",
            "mdm-status",
        ])?;
        self.capture("text-cleanup").await?;
        self.click("quarantine")?;
        self.visible(&["dismiss", "confirm"])?;
        self.capture("text-recovery").await?;
        self.click("dismiss")?;
        self.text_size(100)?;
        self.viewport(1160., 740.).await?;
        self.click("keep-residue")?;
        ensure!(self.update(|a, _, _| a.cleanup.count())? == 7);
        self.click("tasks")?;
        self.click("task-filter-all")?;
        self.click("scan-task")?;
        ensure!(self.update(|a, _, _| a.page == Page::Cache && a.cleanup.on_leftovers())?);
        diagnostics(
            "Verified MDM settings, post-uninstall scan, quarantine, restore, deletion, and invalid entries",
        );
        Ok(())
    }
}
