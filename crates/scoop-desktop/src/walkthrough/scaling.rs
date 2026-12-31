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
        self.capture("text-small").await?;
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
