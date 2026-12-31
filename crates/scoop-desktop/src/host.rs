//! Native window state. Keep logical dimensions, so the restore size survives
//! DPI changes without tying the next launch to a particular monitor.
use gpui::{
    App, Bounds, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    point, px, size,
};
use scoop_engine::Settings;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
use tempfile::NamedTempFile;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{Native, single_instance};

const APP_ID: &str = "com.sakiko999.scoop-pilot";
// A 1280 × 720 monitor at 150% has fewer than 480 logical pixels
// above the taskbar. Do not force the window outside its work area.
const MIN_WIDTH: u32 = 640;
const MIN_HEIGHT: u32 = 400;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Geometry {
    width: u32,
    height: u32,
    #[serde(default)]
    maximized: bool,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            width: 1320,
            height: 840,
            maximized: false,
        }
    }
}

impl Geometry {
    fn read(dir: &Path) -> Option<Self> {
        if let Ok(bytes) = fs::read(dir.join("window.json"))
            && let Ok(saved) = serde_json::from_slice(&bytes)
        {
            return Some(saved);
        }
        #[derive(Deserialize)]
        struct Legacy {
            window_rect: Geometry,
        }
        let data = fs::read(dir.join("preferences.json")).ok()?;
        serde_json::from_slice::<Legacy>(&data)
            .ok()
            .map(|old| old.window_rect)
    }

    pub(crate) fn load(dir: Option<&Path>) -> Self {
        let mut saved = dir.and_then(Self::read).unwrap_or_default();
        saved.width = saved.width.max(MIN_WIDTH);
        saved.height = saved.height.max(MIN_HEIGHT);
        saved
    }

    pub(crate) fn options(
        &self,
        settings: &Settings,
        force_opaque: bool,
        cx: &App,
    ) -> WindowOptions {
        // GPUI centers and clips these bounds to the current display's work area.
        let bounds = Bounds::centered(
            None,
            size(px(self.width as f32), px(self.height as f32)),
            cx,
        );
        let restore = if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        };
        WindowOptions {
            app_id: Some(APP_ID.to_owned()),
            titlebar: Some(TitlebarOptions {
                title: Some("Scoop Pilot".into()),
                appears_transparent: cfg!(any(windows, target_os = "macos")),
                traffic_light_position: cfg!(target_os = "macos").then(|| point(px(16.), px(20.))),
            }),
            window_bounds: Some(restore),
            window_min_size: Some(
                size(px(MIN_WIDTH as f32), px(MIN_HEIGHT as f32)).min(&bounds.size),
            ),
            window_background: if cfg!(windows) && !force_opaque && !settings.opaque {
                WindowBackgroundAppearance::MicaBackdrop
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..Default::default()
        }
    }

    pub(crate) fn track(&mut self, window: &Window) {
        if window.is_visible() {
            self.record(window.window_bounds());
        }
    }

    fn record(&mut self, bounds: WindowBounds) {
        match bounds {
            WindowBounds::Maximized(_) => self.maximized = true,
            WindowBounds::Windowed(bounds) => {
                let width = f32::from(bounds.size.width).round() as u32;
                let height = f32::from(bounds.size.height).round() as u32;
                if width != 0 && height != 0 {
                    self.width = width.max(MIN_WIDTH);
                    self.height = height.max(MIN_HEIGHT);
                    self.maximized = false;
                }
            }
            WindowBounds::Fullscreen(_) => {}
        }
    }

    fn persist(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(dir.join("window.json"))?;
        Ok(())
    }

    pub(crate) fn save(&self, dir: Option<&Path>) {
        if let Some(dir) = dir
            && let Err(error) = self.persist(dir)
        {
            eprintln!("Could not save window bounds: {error}");
        }
    }
}

#[cfg(not(windows))]
pub(crate) struct Native;

#[cfg(not(windows))]
impl Native {
    pub(crate) fn new(_: &mut Window, _: bool, _: &mut gpui::Context<crate::Pilot>) -> Self {
        Self
    }

    pub(crate) fn text_scale(&self) -> Option<crate::TextScale> {
        None
    }
    pub(crate) fn apply(&self, _: &Settings, _: bool, _: bool) {}
    pub(crate) fn mica(&self) -> bool {
        false
    }
    pub(crate) fn hide(&self) -> bool {
        false
    }
    pub(crate) fn show(&self) {}
}

#[cfg(not(windows))]
pub(crate) struct Instance;

#[cfg(not(windows))]
pub(crate) fn single_instance(_: bool) -> Option<Instance> {
    Some(Instance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_legacy_size_until_a_native_resize_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let load = || Geometry::load(Some(dir.path()));
        assert_eq!(load(), Geometry::default());
        fs::write(
            dir.path().join("preferences.json"),
            r#"{"window_rect":{"width":1101,"height":23,"maximized":true}}"#,
        )
        .unwrap();
        fs::write(dir.path().join("window.json"), "{").unwrap();
        assert_eq!(
            load(),
            Geometry {
                width: 1101,
                height: MIN_HEIGHT,
                maximized: true
            }
        );
        Geometry::default().save(Some(dir.path()));
        assert_eq!(load(), Geometry::default());
        assert_eq!(Geometry::load(None), Geometry::default());
    }

    #[test]
    fn retain_normal_restore_size_across_zoom_and_minimize() {
        let mut stored = Geometry::default();
        let bounds =
            |width, height| Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
        stored.record(WindowBounds::Windowed(bounds(912.3, 631.6)));
        stored.record(WindowBounds::Maximized(bounds(1750., 1010.)));
        stored.record(WindowBounds::Windowed(bounds(0., 0.)));
        assert_eq!(
            stored,
            Geometry {
                width: 912,
                height: 632,
                maximized: true
            }
        );
        stored.record(WindowBounds::Windowed(bounds(790., 700.)));
        assert_eq!(
            stored,
            Geometry {
                width: 790,
                height: 700,
                maximized: false
            }
        );
    }
}
