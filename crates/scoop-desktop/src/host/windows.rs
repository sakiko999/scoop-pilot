//! Shell integration on the GPUI foreground thread. Only native window
//! messages cross the subclass boundary. The Pilot entity stays in GPUI.
use crate::{Pilot, TextScale};
use ::windows::{Foundation::TypedEventHandler, UI::ViewManagement::UISettings};
use async_channel::Sender;
use gpui::{Context, Window, WindowBackgroundAppearance};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use scoop_engine::Settings;
use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    os::windows::io::{FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Dwm::*,
        System::Threading::CreateMutexW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY_MESSAGE: u32 = WM_APP + 11;
const RESTORE: u32 = WM_APP + 12;
const TRAY_ID: usize = 1;
const KEY_SELECT: u32 = NIN_SELECT | NINF_KEY;
const MARKER: *const u16 = w!("com.sakiko999.scoop-pilot.window");

pub(crate) struct Instance {
    _mutex: Option<OwnedHandle>,
}

impl Instance {
    fn acquire(name: &str) -> io::Result<Option<Self>> {
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is terminated and lives through CreateMutexW.
        // OwnedHandle closes our reference on both the duplicate and exit paths.
        unsafe {
            let handle = CreateMutexW(null(), 0, wide.as_ptr());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let duplicate = GetLastError() == ERROR_ALREADY_EXISTS;
            let mutex = OwnedHandle::from_raw_handle(handle);
            Ok((!duplicate).then_some(Self {
                _mutex: Some(mutex),
            }))
        }
    }
}

pub(crate) fn single_instance(demo: bool) -> Option<Instance> {
    if demo {
        return Some(Instance { _mutex: None });
    }
    match Instance::acquire(&format!("Local\\{}", super::APP_ID)) {
        Ok(Some(guard)) => {
            // SAFETY: the shell reads this static, null-terminated application ID.
            unsafe {
                SetCurrentProcessExplicitAppUserModelID(w!("com.sakiko999.scoop-pilot"));
            }
            Some(guard)
        }
        Ok(None) => {
            // SAFETY: the callback holds no borrowed context or pointers.
            unsafe {
                EnumWindows(Some(restore_instance), 0);
            }
            None
        }
        Err(error) => {
            eprintln!("Could not reserve Scoop Pilot instance: {error}");
            None
        }
    }
}

unsafe extern "system" fn restore_instance(hwnd: HWND, _: LPARAM) -> i32 {
    // SAFETY: EnumWindows supplies each top-level HWND, including hidden ones.
    // The private property excludes unrelated windows with the same title.
    unsafe {
        if GetPropW(hwnd, MARKER) != hwnd {
            return 1;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) != 0 {
            AllowSetForegroundWindow(pid);
        }
        PostMessageW(hwnd, RESTORE, 0, 0);
        0
    }
}

enum Event {
    Show,
    Menu,
    Exit,
    ExplorerRestarted,
    Backdrop(bool),
    TextScaleChanged,
}

thread_local! {
    // There is one main window per process. The shell can synchronously call
    // back into GPUI, so never borrow Pilot or a mutable Window from Win32.
    static TRAY: RefCell<Option<Sender<Event>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    taskbar_created: usize,
) -> LRESULT {
    let action = match msg {
        RESTORE => Some(Event::Show),
        TRAY_MESSAGE if (lp as u32 >> 16) == id as u32 => match lp as u32 & 0xffff {
            WM_LBUTTONUP | NIN_SELECT | KEY_SELECT => Some(Event::Show),
            WM_CONTEXTMENU => Some(Event::Menu),
            _ => None,
        },
        msg if msg != 0 && msg as usize == taskbar_created => Some(Event::ExplorerRestarted),
        WM_NCDESTROY => {
            detach(hwnd, id);
            None
        }
        _ => None,
    };
    if let Some(event) = action {
        let _ = TRAY.try_with(|slot| {
            if let Some(tx) = slot.borrow().as_ref() {
                let _ = tx.try_send(event);
            }
        });
        return 0;
    }
    // SAFETY: this is the original message, forwarded on the creating thread.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID as u32,
        ..Default::default()
    }
}

fn install_icon(hwnd: HWND) -> bool {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON | NIF_SHOWTIP;
    data.uCallbackMessage = TRAY_MESSAGE;
    for (slot, ch) in data.szTip.iter_mut().zip("Scoop Pilot".encode_utf16()) {
        *slot = ch;
    }
    // SAFETY: GPUI's class owns the shared icon from resource 1. Explorer
    // copies the notification data before this call returns.
    unsafe {
        data.hIcon = GetClassLongPtrW(hwnd, GCLP_HICON) as HICON;
        if data.hIcon.is_null() {
            return false;
        }
        if Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
            return true;
        }
        if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
            return false;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if Shell_NotifyIconW(NIM_SETVERSION, &data) == 0 {
            Shell_NotifyIconW(NIM_DELETE, &data);
            return false;
        }
    }
    true
}

fn attach(hwnd: HWND, events: Sender<Event>) -> bool {
    // SAFETY: this runs on the live window's owning thread. The subclass
    // stores a registered message number, never a pointer into the GPUI app.
    unsafe {
        let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
        if SetWindowSubclass(hwnd, Some(subclass), TRAY_ID, restart as usize) == 0 {
            return false;
        }
        TRAY.with(|slot| slot.replace(Some(events)));
        SetPropW(hwnd, MARKER, hwnd);
        true
    }
}

fn detach(hwnd: HWND, id: usize) {
    // SAFETY: the first of WM_NCDESTROY and Native::drop removes this exact
    // subclass. Later calls do not touch a stale or recycled HWND.
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(subclass), id) != 0 {
            RemovePropW(hwnd, MARKER);
            Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
            let _ = TRAY.try_with(|slot| slot.take());
        }
    }
}

fn tray_menu(hwnd: HWND, zh: bool) -> Option<Event> {
    let mut point = POINT::default();
    // SAFETY: this runs on the owning thread with no GPUI entity borrowed.
    // TPM_RETURNCMD returns an item id rather than dispatching WM_COMMAND.
    let command = unsafe {
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        AppendMenuW(
            menu,
            MF_STRING,
            1,
            if zh {
                w!("打开 Scoop Pilot")
            } else {
                w!("Open Scoop Pilot")
            },
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 2, if zh { w!("退出") } else { w!("Quit") });
        SetForegroundWindow(hwnd);
        let result = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        result
    };
    match command {
        1 => Some(Event::Show),
        2 => Some(Event::Exit),
        _ => None,
    }
}

pub(crate) struct Native {
    hwnd: HWND,
    subclassed: bool,
    mica: Cell<Option<bool>>,
    events: Sender<Event>,
    text_settings: Option<UISettings>,
    text_subscription: Option<i64>,
}

impl Native {
    pub(crate) fn new(window: &mut Window, demo: bool, cx: &mut Context<Pilot>) -> Self {
        let hwnd = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as HWND,
            _ => null_mut(),
        };
        let (events, rx) = async_channel::unbounded();
        // GPUI's Windows backend applies display DPI, but its platform
        // text_scale_factor() currently always returns 1. Subscribe before
        // reading the initial value so an update during startup is not lost.
        let text_settings = UISettings::new().ok();
        let text_subscription = text_settings.as_ref().and_then(|settings| {
            let tx = events.clone();
            settings
                .TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
                    // WinRT may invoke this on another thread. Read the latest
                    // value on the foreground thread, where Pilot is owned.
                    let _ = tx.try_send(Event::TextScaleChanged);
                    Ok(())
                }))
                .ok()
        });
        if text_subscription.is_none() {
            cx.observe_window_activation(window, |pilot, window, cx| {
                if window.is_window_active() {
                    pilot.refresh_text_scale(cx);
                }
            })
            .detach();
        }
        let mut native = Self {
            text_settings,
            text_subscription,
            hwnd,
            subclassed: false,
            mica: Cell::new(None),
            events,
        };
        if hwnd.is_null() {
            return native;
        }
        native.subclassed = !demo && attach(hwnd, native.events.clone());
        if native.subclassed {
            install_icon(hwnd);
        }
        cx.spawn_in(window, async move |pilot, cx| {
            while let Ok(mut event) = rx.recv().await {
                if pilot.upgrade().is_none() {
                    break;
                }
                if matches!(event, Event::Menu) {
                    let Ok(zh) = pilot.read_with(cx, |this, _| this.zh()) else {
                        break;
                    };
                    let Some(selected) = tray_menu(hwnd, zh) else {
                        continue;
                    };
                    event = selected;
                }
                match event {
                    Event::Show => show(hwnd),
                    Event::TextScaleChanged => {
                        let _ = pilot.update(cx, Pilot::refresh_text_scale);
                    }
                    Event::Exit => {
                        let _ = cx.update(|window, cx| {
                            if pilot
                                .update(cx, |this, cx| this.may_close(true, cx))
                                .unwrap_or(false)
                            {
                                window.remove_window();
                            }
                        });
                    }
                    Event::ExplorerRestarted => {
                        if !install_icon(hwnd) && unsafe { IsWindowVisible(hwnd) == 0 } {
                            show(hwnd);
                        }
                    }
                    Event::Backdrop(mica) => {
                        let _ = cx.update(|window, _| {
                            window.set_background_appearance(if mica {
                                WindowBackgroundAppearance::MicaBackdrop
                            } else {
                                WindowBackgroundAppearance::Opaque
                            });
                            window.refresh();
                        });
                    }
                    Event::Menu => {}
                }
            }
        })
        .detach();
        native
    }

    #[cfg(feature = "ui-test")]
    pub(crate) fn request_text_scale_refresh(&self) -> bool {
        self.text_subscription.is_some() && self.events.try_send(Event::TextScaleChanged).is_ok()
    }

    pub(crate) fn text_scale(&self) -> Option<TextScale> {
        let value = self.text_settings.as_ref()?.TextScaleFactor().ok()?;
        Some(TextScale::new(value))
    }

    pub(crate) fn apply(&self, settings: &Settings, dark: bool, force_opaque: bool) {
        if self.hwnd.is_null() {
            return;
        }
        let pin = if settings.pinned {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        // SAFETY: SetWindowPos only affects the z-order. Both DWM attributes
        // accept one signed 32-bit value, copied during the call.
        let attribute = |key: i32, value: i32| unsafe {
            DwmSetWindowAttribute(
                self.hwnd,
                key as u32,
                std::ptr::from_ref(&value).cast(),
                size_of::<i32>() as u32,
            ) >= 0
        };
        unsafe {
            SetWindowPos(
                self.hwnd,
                pin,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            );
        }
        attribute(DWMWA_USE_IMMERSIVE_DARK_MODE, dark.into());
        let enabled = !force_opaque && !settings.opaque;
        let backdrop = if enabled {
            DWMSBT_MAINWINDOW
        } else {
            DWMSBT_NONE
        };
        let mica = attribute(DWMWA_SYSTEMBACKDROP_TYPE, backdrop) && enabled;
        // Keep the renderer and the real DWM result in sync. A platform that
        // rejects Mica must never leave a transparent or black shell.
        if self.mica.replace(Some(mica)) != Some(mica) {
            let _ = self.events.try_send(Event::Backdrop(mica));
        }
    }

    pub(crate) fn mica(&self) -> bool {
        self.mica.get() == Some(true)
    }

    pub(crate) fn hide(&self) -> bool {
        if !self.subclassed {
            return false;
        }
        // SAFETY: only hide if Explorer can actually reopen this window.
        install_icon(self.hwnd) && unsafe { ShowWindowAsync(self.hwnd, SW_HIDE) != 0 }
    }

    pub(crate) fn show(&self) {
        let _ = self.events.try_send(Event::Show);
    }
}

fn show(hwnd: HWND) {
    // SAFETY: main-thread calls on the live window. SW_SHOW preserves the
    // maximized state of a hidden window, SW_RESTORE unminimizes it.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOW);
        }
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        if let (Some(settings), Some(token)) = (&self.text_settings, self.text_subscription.take())
        {
            let _ = settings.RemoveTextScaleFactorChanged(token);
        }
        if self.subclassed {
            detach(self.hwnd, TRAY_ID);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_launch_releases_its_mutex_handle() {
        let name = format!("Local\\ScoopPilot.Host.Test.{}", std::process::id());
        let first = Instance::acquire(&name).unwrap().unwrap();
        assert!(Instance::acquire(&name).unwrap().is_none());
        drop(first);
        assert!(Instance::acquire(&name).unwrap().is_some());
    }

    #[test]
    fn shell_messages_reach_the_foreground_queue_and_unhook_on_destroy() {
        let (tx, rx) = async_channel::unbounded();
        // SAFETY: a private, message-only control on this test thread. Never
        // show a window, register an icon or touch an existing app instance.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Pilot"),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null());
            assert!(attach(hwnd, tx));
            assert_eq!(GetPropW(hwnd, MARKER), hwnd);
            let send = |code: u32| {
                SendMessageW(
                    hwnd,
                    TRAY_MESSAGE,
                    0,
                    ((TRAY_ID << 16) | code as usize) as LPARAM,
                )
            };
            send(WM_LBUTTONUP);
            send(KEY_SELECT);
            send(WM_CONTEXTMENU);
            let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
            assert_ne!(restart, 0);
            SendMessageW(hwnd, restart, 0, 0);
            SendMessageW(hwnd, RESTORE, 0, 0);
            assert!(matches!(rx.try_recv(), Ok(Event::Show)));
            assert!(matches!(rx.try_recv(), Ok(Event::Show)));
            assert!(matches!(rx.try_recv(), Ok(Event::Menu)));
            assert!(matches!(rx.try_recv(), Ok(Event::ExplorerRestarted)));
            assert!(matches!(rx.try_recv(), Ok(Event::Show)));
            // Other messages still flow to the original control procedure.
            assert_eq!(SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0), 5);
            assert_ne!(DestroyWindow(hwnd), 0);
            assert!(rx.is_closed());
        }
    }
}
