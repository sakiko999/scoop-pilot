//! Send a synthetic monitor transition only to our isolated demo HWND.
//! All sizing, hit-testing and rasterization go through GPUI's Win32 backend.
use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

impl Walkthrough<'_> {
    pub(super) async fn monitor_change(&mut self) -> Result<()> {
        let hwnd = self
            .cx
            .update(|w, _| {
                HasWindowHandle::window_handle(w)
                    .ok()
                    .and_then(|handle| match handle.as_raw() {
                        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
                        _ => None,
                    })
            })?
            .context("No native test window")?;
        // SAFETY: this walkthrough owns the live test window on the foreground thread.
        let initial = unsafe {
            ensure!(
                AreDpiAwarenessContextsEqual(
                    GetWindowDpiAwarenessContext(hwnd),
                    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
                ) != 0,
                "PerMonitorV2 is inactive"
            );
            GetDpiForWindow(hwnd)
        };
        ensure!(initial > 0, "Unavailable display DPI");
        for dpi in [120, 144, 168, 192, initial] {
            self.change_dpi(hwnd, dpi).await?;
            let factor = dpi as f32 / 96.;
            let (logical, actual, rem) = self
                .cx
                .update(|w, _| (w.viewport_size(), w.scale_factor(), w.rem_size()))?;
            ensure!(
                (actual - factor).abs() < 0.001 && rem == px(24.),
                "Expected {dpi} DPI with text at 150%, got {actual} and {rem:?}"
            );
            self.visible(&["scope", "manager", "close-window", "row-scoop-main/git"])?;
            let shot = self.cx.update(|w, _| w.render_to_image())??;
            let (width, height) = shot.dimensions();
            ensure!(
                (width as f32 - f32::from(logical.width) * actual).abs() <= 1.
                    && (height as f32 - f32::from(logical.height) * actual).abs() <= 1.,
                "Physical render target {width}x{height} disagrees with {logical:?} at {actual}"
            );
            if matches!(dpi, 120 | 144 | 168 | 192) {
                shot.save(self.dir.join(format!("dpi-{dpi}.png")))?;
            }
            let center = self.control("manager")?.center();
            let x = (f32::from(center.x) * actual).round() as isize;
            let y = (f32::from(center.y) * actual).round() as isize;
            let pos = (y << 16) | x;
            // SAFETY: synchronous client mouse messages target only our own demo window.
            unsafe {
                SendMessageW(hwnd, WM_MOUSEMOVE, 0, pos);
                SendMessageW(hwnd, WM_LBUTTONDOWN, 1, pos);
                SendMessageW(hwnd, WM_LBUTTONUP, 0, pos);
            }
            self.settle(60).await;
            ensure!(
                self.update(|a, _, _| a.library.menu.is_some())?,
                "Physical click at {x},{y} missed the manager menu at {dpi} DPI"
            );
            self.key("escape")?;
            if dpi == 192 {
                self.text_size(225)?;
                self.visible(&["row-scoop-main/git", "manager", "search", "close-window"])?;
                self.capture("dpi-192-large").await?;
                self.text_size(150)?;
            }
            diagnostics(format!(
                "Verified {dpi} DPI at 150% text: {width}x{height} and native hit test"
            ));
        }
        // Re-read the actual system setting via the same channel used by WinRT.
        let system = self
            .update(|a, _, _| a.host.text_scale())?
            .context("UISettings unavailable")?;
        self.text_size(if system == crate::TextScale::default() {
            125
        } else {
            100
        })?;
        ensure!(
            self.update(|a, _, _| a.host.request_text_scale_refresh())?,
            "TextScaleFactorChanged registration failed"
        );
        self.settle(150).await;
        ensure!(
            self.update(|a, _, _| a.text_scale == system)?,
            "System text refresh lost"
        );
        Ok(())
    }

    async fn change_dpi(&mut self, hwnd: HWND, dpi: u32) -> Result<()> {
        let mut outer = RECT::default();
        let mut client = RECT::default();
        // SAFETY: the RECT lives through the synchronous WM_DPICHANGED call.
        // Do this outside cx.update, as Windows immediately re-enters GPUI via WM_SIZE.
        unsafe {
            ensure!(
                GetWindowRect(hwnd, &mut outer) != 0 && GetClientRect(hwnd, &mut client) != 0,
                "Failed reading test window dimensions"
            );
            let frame_x = outer.right - outer.left - client.right;
            let frame_y = outer.bottom - outer.top - client.bottom;
            let rect = RECT {
                left: 0,
                top: 0,
                right: (800 * dpi / 96) as i32 + frame_x,
                bottom: (560 * dpi / 96) as i32 + frame_y,
            };
            SendMessageW(
                hwnd,
                WM_DPICHANGED,
                (dpi | (dpi << 16)) as usize,
                std::ptr::from_ref(&rect) as isize,
            );
        }
        self.settle(160).await;
        self.frame()
    }
}
