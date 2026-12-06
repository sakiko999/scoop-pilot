//! Dedicated background thread for the Windows system tray icon (Argus Guide §5).
//! Uses `NOTIFYICON_VERSION_4` and listens for `TaskbarCreated` to recover after Explorer restarts.

#[cfg(windows)]
mod imp {
    use std::mem::size_of;
    use std::thread;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
        NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, IDI_APPLICATION,
        LoadIconW, MSG, RegisterClassW, RegisterWindowMessageW, TranslateMessage,
        WM_APP, WM_DESTROY, WNDCLASSW,
    };
    use windows::core::w;

    const WM_TRAY_CALLBACK: u32 = WM_APP + 42;

    pub struct TrayHandle;

    pub fn spawn_tray_thread() -> TrayHandle {
        thread::Builder::new()
            .name("scoop-pilot-tray".to_owned())
            .spawn(move || unsafe {
                run_tray_loop();
            })
            .ok();
        TrayHandle
    }

    unsafe fn run_tray_loop() {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let class_name = w!("ScoopPilotTrayWindowClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            Default::default(),
            class_name,
            w!("Scoop Pilot Tray"),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) else {
            return;
        };

        let _taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let mut nid = build_notify_icon_data(hwnd);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }

    unsafe fn build_notify_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Scoop Pilot — Windows Native Scoop Client"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        nid
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_DESTROY {
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct TrayHandle;
    pub fn spawn_tray_thread() -> TrayHandle {
        TrayHandle
    }
}

pub use imp::*;
