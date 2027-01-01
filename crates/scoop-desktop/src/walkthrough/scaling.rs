//! Drive the live window. Never change the machine's accessibility or display settings.
use super::*;
use crate::TextScale;

impl Walkthrough<'_> {
    pub(super) async fn viewport(&mut self, width: f32, height: f32) -> Result<()> {
        self.cx
            .update(|w, _| w.resize(size(px(width), px(height))))?;
        self.settle(180).await;
        self.frame()
    }

    pub(super) fn control(&self, id: &str) -> Result<Bounds<Pixels>> {
        CONTROLS
            .with_borrow(|map| map.get(id).copied())
            .with_context(|| format!("Missing control: {id}"))
    }

    pub(super) fn visible(&mut self, ids: &[&str]) -> Result<()> {
        self.frame()?;
        let viewport = self.cx.update(|w, _| w.viewport_size())?;
        for id in ids {
            let b = self.control(id)?;
            ensure!(
                b.size.width > px(0.)
                    && b.size.height > px(0.)
                    && b.left() >= px(-1.)
                    && b.top() >= px(-1.)
                    && b.right() <= viewport.width + px(1.)
                    && b.bottom() <= viewport.height + px(1.),
                "{id} outside {viewport:?}: {b:?}"
            );
        }
        Ok(())
    }

    pub(super) fn text_size(&mut self, percent: u16) -> Result<()> {
        let scale = TextScale::new(f64::from(percent) / 100.);
        self.update(|app, _, cx| app.change_text_scale(scale, cx))?;
        self.frame()?;
        let (root, dpi) = self.cx.update(|w, _| (w.rem_size(), w.scale_factor()))?;
        ensure!(root == px(scale.scaled(16.)), "Unexpected root em {root:?}");
        diagnostics(format!(
            "Text {percent}% at display scale {dpi}, root em {root:?}"
        ));
        Ok(())
    }

    async fn scroll_down(&mut self) -> Result<()> {
        self.frame()?;
        self.cx.update(|w, cx| {
            let size = w.viewport_size();
            let position = gpui::point(size.width * 0.55, size.height * 0.57);
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::Scroll(gpui::ScrollEvent {
                    position,
                    delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-960.))),
                    ..Default::default()
                }),
                cx,
            );
        })?;
        self.settle(90).await;
        self.frame()
    }

    pub(super) async fn transfer_scaling(&mut self) -> Result<()> {
        let viewport = self.cx.update(|w, _| w.viewport_size())?;
        self.viewport(780., 560.).await?;
        self.text_size(225)?;
        self.capture("text-tasks").await?;
        self.scroll_down().await?;
        self.visible(&["task-log", "copy-log"])?;
        ensure!(
            self.control("notification").is_err(),
            "A success notice obscures its own log"
        );
        self.capture("text-log").await?;
        self.click("transfer-list")?;
        self.capture("text-queue").await?;
        let (id, file) = self
            .update(|app, _, _| {
                app.tasks
                    .front()
                    .and_then(|t| t.downloads.front().map(|d| (t.id, d.id)))
            })?
            .context("Missing transfer")?;
        self.click(&format!("task-{id}"))?;
        self.click("view-download")?;
        self.capture("text-downloads").await?;
        self.scroll_down().await?;
        self.visible(&["transfer-stats"])?;
        self.capture("text-stats").await?;
        self.click("transfer-list")?;
        self.capture("text-files").await?;
        self.click(&format!("transfer-{id}-{file}"))?;
        self.click("view-task-log")?;
        ensure!(
            self.update(|a, _, _| a.page == Page::Tasks)?,
            "Lost the task on reflow"
        );
        self.text_size(100)?;
        self.viewport(viewport.width.into(), viewport.height.into())
            .await
    }

    async fn small_workspace(&mut self) -> Result<()> {
        self.click("mark-all")?;
        self.capture("text-batch").await?;
        self.visible(&["clear-selection", "batch-Update", "row-scoop-main/git"])?;
        self.click("clear-selection")?;
        self.key("ctrl-3")?;
        self.capture("text-updates").await?;
        self.click("mark-all")?;
        self.capture("text-update-batch").await?;
        self.visible(&[
            "clear-selection",
            "batch-Update",
            "row-scoop-main/git",
            "check-tools",
        ])?;
        self.click("clear-selection")?;
        self.key("ctrl-2")?;
        self.query("zznotfoundzz")?;
        self.scroll_down().await?;
        self.capture("text-no-results").await?;
        self.visible(&["reset-empty"])?;
        self.query("")?;
        self.key("ctrl-1")?;
        self.update(|app, w, cx| {
            app.configure(
                Settings {
                    inspector: false,
                    ..app.settings.clone()
                },
                cx,
            );
            w.focus(&app.focus, cx);
        })?;
        // Resizing must not lose the heights of rows below the viewport.
        self.viewport(900., 620.).await?;
        self.key("end")?;
        let id = self
            .update(|a, _, _| {
                a.library
                    .focused
                    .as_deref()
                    .and_then(|k| a.library.index.find(k))
                    .map(|r| format!("row-{}-{}", r.manager.id(), r.id))
            })?
            .context("End did not focus a package")?;
        self.visible(&[&id])?;
        self.viewport(640., 400.).await?;
        for percent in [225, 125, 175, 200, 225] {
            self.text_size(percent)?;
            self.visible(&[&id, "mark-all", "scope"])?;
        }
        self.key("home")?;
        self.visible(&["row-scoop-main/git"])?;
        self.update(|app, w, cx| {
            app.configure(
                Settings {
                    inspector: true,
                    ..app.settings.clone()
                },
                cx,
            );
            app.go(Page::Packages, w, cx);
        })?;
        self.text_size(100)?;
        self.key("ctrl-f")?;
        self.key("g")?;
        self.text_size(125)?;
        self.key("i")?;
        self.text_size(225)?;
        self.key("t")?;
        ensure!(
            self.update(|a, _, _| a.query == "git" && a.online.term.is_empty())?,
            "Text reflow interrupted typing"
        );
        self.capture("text-typing").await?;
        self.click("row-scoop-main/git")?;
        self.visible(&[
            "op-Download",
            "op-Update",
            "op-Uninstall",
            "close-inspector",
        ])?;
        self.capture("text-actions").await?;
        self.click("close-inspector")?;
        self.update(|a, _, cx| {
            a.notify(
                "The package list has been refreshed. Check your installed packages for updates.",
                cx,
            )
        })?;
        self.visible(&["notification"])?;
        ensure!(
            self.control("notification")?.left() > self.control("sources")?.right(),
            "Notice covers navigation"
        );
        self.click("sources")?;
        self.visible(&["sync-sources", "add-bucket", "source-scoop-main"])?;
        self.capture("text-short-sources").await?;
        Ok(())
    }

    pub(super) async fn scaling(&mut self) -> Result<()> {
        self.update(|app, w, cx| {
            app.configure(
                Settings {
                    language: Language::Zh,
                    theme: Theme::Light,
                    ..app.settings.clone()
                },
                cx,
            );
            app.go(Page::Packages, w, cx);
        })?;
        self.viewport(900., 620.).await?;
        self.text_size(100)?;
        let git = "row-scoop-main/git";
        let base = self.control(git)?.size.height;
        self.query("git")?;
        self.click("mark-scoop-main/git")?;
        self.text_size(150)?;
        ensure!(
            self.update(|a, _, _| a.query == "git" && a.library.marks.len() == 1)?,
            "Changing the text size lost the query or selection"
        );
        self.visible(&["search", "batch-Update", "clear-selection", git])?;
        self.query("")?;
        self.click("mark-winget-Microsoft.PowerToys")?;
        ensure!(
            self.update(|a, _, _| a.library.marks.len())? == 2,
            "Expected mixed selection"
        );
        self.click("batch-Update")?;
        self.text_size(225)?;
        self.visible(&["commands", "dismiss", "confirm"])?;
        self.capture("text-review").await?;
        self.click("commands")?;
        self.click("dismiss")?;
        self.click("clear-selection")?;
        self.query("")?;
        self.text_size(150)?;
        self.capture("text-150").await?;
        #[cfg(windows)]
        self.monitor_change().await?;
        self.viewport(780., 560.).await?;
        self.text_size(225)?;
        self.visible(&[
            "packages",
            "about",
            "scope",
            "manager",
            "update-all",
            "sort-list",
            git,
        ])?;
        ensure!(
            self.control(git)?.size.height > base,
            "Large rows did not grow"
        );
        self.capture("text-225").await?;
        self.click("sort-list")?;
        self.capture("text-menu").await?;
        self.key("escape")?;
        self.click(git)?;
        self.capture("text-inspector").await?;
        self.visible(&["close-inspector"])?;
        self.click("close-inspector")?;
        for (page, name) in [
            ("settings", "text-settings"),
            ("sources", "text-sources"),
            ("cache", "text-cache"),
            ("about", "text-about"),
        ] {
            self.click(page)?;
            if page == "cache" {
                self.click("cleanup-cache")?;
            }
            self.capture(name).await?;
            if page == "sources" {
                self.click("source-scoop-main")?;
                self.capture("text-source-details").await?;
                self.click("close-source")?;
            }
        }
        self.update(|app, _, cx| {
            app.configure(
                Settings {
                    language: Language::En,
                    theme: Theme::Dark,
                    ..app.settings.clone()
                },
                cx,
            );
        })?;
        self.click("packages")?;
        self.viewport(640., 400.).await?;
        self.visible(&[
            "search",
            "scope",
            "manager",
            "update-all",
            "about",
            "settings",
        ])?;
        self.visible(&[git])?;
        self.capture("text-small").await?;
        self.small_workspace().await?;
        self.click("downloads")?;
        self.scroll_down().await?;
        self.capture("text-empty").await?;
        self.visible(&["browse-packages"])?;
        self.click("settings")?;
        self.capture("text-general").await?;
        for section in [
            "package-managers",
            "downloads",
            "github-acceleration",
            "scoop",
        ] {
            self.click(&format!("settings-{section}"))?;
            self.capture(&format!("text-pref-{section}")).await?;
            if section == "package-managers" {
                self.visible(&["refresh-managers"])?;
            }
            self.scroll_down().await?;
            self.capture(&format!("text-pref-{section}-more")).await?;
        }
        self.text_size(100)?;
        self.update(|a, _, cx| a.preview_import(cx))?;
        self.visible(&["cancel-import", "confirm-import"])?;
        self.text_size(225)?;
        self.capture("text-import").await?;
        self.visible(&["cancel-import", "confirm-import"])?;
        self.scroll_down().await?;
        self.capture("text-import-list").await?;
        let footer = ["import-row-4", "cancel-import", "confirm-import"];
        self.visible(&footer)?;
        // Stay at the last package while the open list changes its row heights.
        self.text_size(175)?;
        self.visible(&footer)?;
        self.text_size(225)?;
        self.visible(&footer)?;
        self.click("cancel-import")?;
        self.click("settings-general")?;
        self.click("packages")?;
        self.viewport(900., 620.).await?;
        self.text_size(100)?;
        ensure!(
            self.control(git)?.size.height == base,
            "Text zoom compounded"
        );
        diagnostics("Verified live text changes, restored geometry and scaled control hitboxes");
        Ok(())
    }
}
