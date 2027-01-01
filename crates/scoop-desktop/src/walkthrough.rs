//! Test the same platform renderer, hitboxes, keyboard bindings, and controls
//! as the application. Compiled only into the optional test binary.
mod cleanup;
#[cfg(windows)]
mod dpi;
mod scaling;
mod scenarios;
pub(super) mod scoop;
use crate::{Dialog, Page, Pilot, View, diagnostics};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, AsyncWindowContext, BackgroundExecutor, Bounds, Entity, Keystroke, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, SharedString, Window, px,
    size,
};
use scoop_engine::{Language, ManagerId, Settings, Theme};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, time::Duration};

thread_local! {
    static CONTROLS:RefCell<HashMap<SharedString,Bounds<Pixels>>>=RefCell::default();
}
pub(super) fn record(id: SharedString, bounds: Bounds<Pixels>) {
    CONTROLS.with_borrow_mut(|map| {
        map.insert(id, bounds);
    });
}

pub(super) fn start(pilot: &Entity<Pilot>, window: &mut Window, cx: &mut App) {
    let Some(path) = std::env::args_os()
        .skip_while(|a| a != "--snapshots")
        .nth(1)
    else {
        return;
    };
    let pilot = pilot.clone();
    let executor = cx.background_executor().clone();
    window
        .spawn(cx, async move |cx| {
            let mut ui = Walkthrough {
                pilot,
                executor,
                cx,
                dir: path.into(),
            };
            if let Err(error) = ui.run().await {
                eprintln!("Native UI check failed: {error:#}");
                let _ = ui.capture("failure").await;
                std::process::exit(1)
            }
            diagnostics("GPUI walkthrough passed");
            let _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
}

struct Walkthrough<'a> {
    pilot: Entity<Pilot>,
    executor: BackgroundExecutor,
    cx: &'a mut AsyncWindowContext,
    dir: PathBuf,
}
impl Walkthrough<'_> {
    fn update<T>(
        &mut self,
        f: impl FnOnce(&mut Pilot, &mut Window, &mut gpui::Context<Pilot>) -> T,
    ) -> Result<T> {
        self.cx
            .update(|w, cx| self.pilot.update(cx, |app, cx| f(app, w, cx)))
    }
    async fn settle(&self, ms: u64) {
        self.executor.timer(Duration::from_millis(ms)).await;
    }
    fn frame(&mut self) -> Result<()> {
        self.cx.update(|w, cx| {
            CONTROLS.with_borrow_mut(|map| map.clear());
            w.refresh();
            w.draw(cx).clear(cx);
        })
    }
    async fn capture(&mut self, name: &str) -> Result<()> {
        self.frame()?;
        self.settle(145).await;
        self.frame()?;
        let image = self.cx.update(|w, _| w.render_to_image())??;
        let (width, height) = image.dimensions();
        diagnostics(format!("Captured {name} ({width} × {height})"));
        image.save(self.dir.join(format!("{name}.png")))?;
        ensure!(
            width >= 620 && height >= 380,
            "unexpected viewport {width} x {height}"
        );
        let sample = image
            .pixels()
            .step_by(137)
            .map(|v| v.0)
            .collect::<std::collections::HashSet<_>>();
        ensure!(sample.len() > 20, "{name} appears blank");
        // A GPUI SVG without its own text color can have a working hitbox
        // while drawing nothing. Require visible strokes inside every button.
        if matches!(name, "light" | "dark") {
            let viewport = self.cx.update(|w, _| w.viewport_size())?;
            let sx = width as f32 / f32::from(viewport.width);
            let sy = height as f32 / f32::from(viewport.height);
            for id in ["minimize", "maximize", "close-window"] {
                let bounds = CONTROLS.with_borrow(|map| map.get(id).copied());
                let Some(bounds) = bounds else {
                    ensure!(cfg!(target_os = "macos"), "missing caption control {id}");
                    continue;
                };
                let center = bounds.center();
                let x = f32::from(center.x);
                let y = f32::from(center.y);
                let left = ((x - 10.) * sx).round() as u32;
                let top = ((y - 10.) * sy).round() as u32;
                let right = ((x + 10.) * sx).round() as u32;
                let bottom = ((y + 10.) * sy).round() as u32;
                ensure!(
                    right <= width && bottom <= height,
                    "{id} outside the caption"
                );
                let mut darkest = u8::MAX;
                let mut lightest = u8::MIN;
                for y in top..bottom {
                    for x in left..right {
                        let green = image.get_pixel(x, y).0[1];
                        darkest = darkest.min(green);
                        lightest = lightest.max(green);
                    }
                }
                ensure!(
                    lightest.saturating_sub(darkest) > 28,
                    "invisible caption icon {id}"
                );
            }
        }
        Ok(())
    }
    fn key(&mut self, name: &'static str) -> Result<()> {
        self.frame()?;
        let key = Keystroke::parse(name)?;
        self.cx.update(|w, cx| {
            w.dispatch_keystroke(key, cx);
        })
    }
    fn click(&mut self, id: &str) -> Result<()> {
        self.mouse(id, MouseButton::Left)
    }
    fn mouse(&mut self, id: &str, button: MouseButton) -> Result<()> {
        self.frame()?;
        let bounds = CONTROLS
            .with_borrow(|map| map.get(id).copied())
            .with_context(|| format!("Missing native control {id}"))?;
        let position = bounds.center();
        let size = self.cx.update(|w, _| w.viewport_size())?;
        ensure!(
            bounds.size.width > px(0.)
                && bounds.size.height > px(0.)
                && position.x < size.width
                && position.y < size.height,
            "Control outside viewport: {id} at {bounds:?}"
        );
        diagnostics(format!("Click {id} at {position:?}"));
        self.cx.update(|w, cx| {
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
    }
    fn query(&mut self, value: &str) -> Result<()> {
        self.update(|app, w, cx| {
            app.set_query(value, w, cx);
            w.focus(&app.focus, cx);
        })
    }
    async fn run(&mut self) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        self.settle(300).await;
        if !self.update(|app, _, _| app.demo)? {
            return self.scoop_lifecycle().await;
        }
        if std::env::args_os().any(|arg| arg == "--test-cleanup") {
            return self.uninstall_cleanup().await;
        }
        let viewport = self.cx.update(|w, _| w.viewport_size())?;
        self.scaling().await?;
        if std::env::args_os().any(|arg| arg == "--test-scaling") {
            self.click("row-scoop-main/git")?;
            self.click("op-Download")?;
            self.click("view-task")?;
            self.settle(2240).await;
            return self.transfer_scaling().await;
        }
        self.viewport(viewport.width.into(), viewport.height.into())
            .await?;
        self.update(|app, _, cx| {
            assert!(app.demo && app.engine.is_none());
            app.configure(
                Settings {
                    theme: Theme::Light,
                    language: Language::Zh,
                    ..app.settings.clone()
                },
                cx,
            );
        })?;
        self.capture("light").await?;
        self.workspace().await?;
        self.click("mark-scoop-main/git")?;
        self.click("mark-winget-Microsoft.PowerToys")?;
        ensure!(
            self.update(|a, _, _| a.library.marks.len())? == 2,
            "checkbox scope"
        );
        self.click("batch-Update")?;
        ensure!(
            self.update(|a, _, _| matches!(a.dialog, Some(Dialog::Review(_))))?,
            "missing review"
        );
        self.capture("mixed").await?;
        self.click("commands")?;
        self.capture("commands").await?;
        self.click("dismiss")?;
        self.click("clear-selection")?;
        self.click("row-scoop-main/git")?;
        self.capture("inspector").await?;
        self.key("escape")?;
        self.key("ctrl-2")?;
        ensure!(
            self.update(|app, _, _| app.library.filters.view)? == View::Catalog,
            "scope shortcut"
        );
        self.query("blender")?;
        self.click("search-online")?;
        self.click("row-winget-BlenderFoundation.Blender")?;
        self.capture("discovery").await?;
        self.query("eslint")?;
        self.click("search-online")?;
        self.click("row-npm-eslint")?;
        self.click("target-bun")?;
        ensure!(
            self.update(|app, _, _| app
                .library
                .focused
                .as_ref()
                .and_then(|key| app.library.index.find(key))
                .is_some_and(|r| r.manager == ManagerId::Bun))?,
            "wrong target"
        );
        self.capture("targets").await?;
        self.click("op-Install")?;
        self.capture("install").await?;
        self.key("escape")?;
        self.click("packages")?;
        self.key("ctrl-3")?;
        self.click("check-tools")?;
        self.capture("tools-updates").await?;
        self.click("settings")?;
        self.click("settings-github-acceleration")?;
        self.capture("ghproxy").await?;
        self.click("test-ghproxy")?;
        self.click("save-ghproxy")?;
        let saved = self.update(|a, _, _| a.settings.ghproxy_url.clone())?;
        ensure!(
            saved.is_some() && self.update(|a, _, _| !a.settings.ghproxy_enabled)?,
            "saving a mirror address should not enable it"
        );
        self.click("ghproxy-toggle")?;
        ensure!(
            self.update(|a, _, _| a.settings.ghproxy_enabled)?,
            "GHProxy stayed off"
        );
        self.click("ghproxy-toggle")?;
        ensure!(
            self.update(|a, _, _| !a.settings.ghproxy_enabled && a.settings.ghproxy_url == saved)?,
            "disabling GHProxy must retain the address"
        );
        self.click("settings-package-managers")?;
        self.capture("managers").await?;
        self.index_source().await?;
        for (name, page) in [
            ("sources", Page::Sources),
            ("cache", Page::Cache),
            ("about", Page::About),
        ] {
            self.click(name)?;
            ensure!(self.update(|app, _, _| app.page)? == page, "page {name}");
            if page == Page::Cache {
                self.click("cleanup-cache")?;
            }
            self.capture(name).await?;
            if page == Page::Cache {
                self.cache_review().await?;
            }
        }
        self.click("settings")?;
        self.click("settings-general")?;
        self.click("theme-2")?;
        self.click("language-1")?;
        ensure!(
            self.update(|a, _, _| !a.zh() && a.settings.theme == Theme::Dark)?,
            "settings switches"
        );
        self.click("packages")?;
        self.capture("dark").await?;
        self.click("row-scoop-main/git")?;
        self.click("op-Download")?;
        self.key("ctrl-j")?;
        ensure!(
            self.update(|app, _, _| app.page == Page::Downloads && app.tasks.len() == 1)?,
            "download not queued"
        );
        self.settle(2640).await;
        self.capture("downloads").await?;
        self.click("view-task-log")?;
        ensure!(
            self.update(|app, _, _| app.page)? == Page::Tasks,
            "log link"
        );
        self.capture("tasks").await?;
        self.queue_controls().await?;
        self.click("packages")?;
        self.cx.update(|w, _| w.resize(size(px(780.), px(560.))))?;
        self.settle(200).await;
        self.capture("compact").await?;
        self.click("row-scoop-main/git")?;
        self.capture("compact-inspector").await?;
        self.click("close-inspector")?;
        self.key("ctrl-j")?;
        ensure!(
            self.update(|a, _, _| a.page == Page::Downloads && a.library.focused.is_none())?,
            "narrow inspector focus did not return to the main view"
        );
        self.uninstall_cleanup().await
    }
}
