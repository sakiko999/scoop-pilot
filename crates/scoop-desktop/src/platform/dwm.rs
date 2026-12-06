//! Windows 11 22H2 (Build 22621+) Mica backdrop & dark mode DWM synchronization.
//! Follows Argus Guide §2.1: strictly gate Mica on Build >= 22621, automatically
//! fall back to an opaque theme surface on Windows 10 / 21H2 / `--opaque-window`.

#[cfg(windows)]
mod imp {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMSBT_MAINWINDOW,
        DWMSBT_NONE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_DWORD, RegGetValueW,
    };
    use windows::Win32::UI::Controls::MARGINS;
    use windows::core::w;

    pub fn windows_build_number() -> u32 {
        // Read CurrentBuildNumber from registry without requiring deprecated GetVersionExW.
        let mut buf = [0u16; 32];
        let mut size = (buf.len() * 2) as u32;
        let status = unsafe {
            windows::Win32::System::Registry::RegGetValueW(
                windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
                w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
                w!("CurrentBuildNumber"),
                windows::Win32::System::Registry::RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut c_void),
                Some(&mut size),
            )
        };
        if status.is_ok() {
            let len = (size as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..len]);
            if let Ok(build) = s.trim().parse::<u32>() {
                return build;
            }
        }
        0
    }

    pub fn supports_mica() -> bool {
        windows_build_number() >= 22621
    }

    pub fn system_uses_dark_mode() -> bool {
        let mut value: u32 = 1;
        let mut size = size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut value as *mut u32 as *mut c_void),
                Some(&mut size),
            )
        };
        let _ = KEY_READ;
        if status.is_ok() {
            value == 0
        } else {
            true
        }
    }

    pub fn extract_hwnd(source: &impl HasWindowHandle) -> Option<HWND> {
        match source.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut c_void)),
            _ => None,
        }
    }

    pub fn apply_window_backdrop(hwnd: HWND, dark: bool, opaque_window: bool) -> bool {
        let dark_val: i32 = if dark { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
        }

        let enable_mica = !opaque_window && supports_mica();
        let backdrop = if enable_mica {
            DWMSBT_MAINWINDOW.0
        } else {
            DWMSBT_NONE.0
        };

        unsafe {
            if enable_mica {
                let margins = MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            }
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
        }
        enable_mica
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn supports_mica() -> bool {
        false
    }

    pub fn system_uses_dark_mode() -> bool {
        true
    }
}

pub use imp::*;
