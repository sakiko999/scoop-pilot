//! Win32 native host integration: single-instance mutex, WINDOWPLACEMENT persistence,
//! SC_MINIMIZE routing, and always-on-top window level management.

#[cfg(windows)]
mod imp {
    use scoop_view_logic::WindowRect;
    use std::mem::size_of;
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, HWND_NOTOPMOST, HWND_TOPMOST, PostMessageW, SC_MINIMIZE,
        SW_SHOWMAXIMIZED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WINDOWPLACEMENT,
        WM_SYSCOMMAND,
    };
    use windows::core::w;

    pub struct SingleInstanceGuard {
        handle: HANDLE,
    }

    impl SingleInstanceGuard {
        pub fn acquire() -> Option<Self> {
            unsafe {
                let handle = CreateMutexW(None, false, w!(r"Local\ScoopPilotSingleInstanceMutex"))
                    .ok()?;
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(handle);
                    return None;
                }
                Some(Self { handle })
            }
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }

    /// Argus Guide §2.2: Route custom minimize button through `WM_SYSCOMMAND` / `SC_MINIMIZE`
    /// so DWM and window subclasses observe standard minimize transitions.
    pub fn minimize_via_syscommand(hwnd: HWND) {
        unsafe {
            let _ = PostMessageW(
                hwnd,
                WM_SYSCOMMAND,
                windows::Win32::Foundation::WPARAM(SC_MINIMIZE as usize),
                windows::Win32::Foundation::LPARAM(0),
            );
        }
    }

    pub fn set_always_on_top(hwnd: HWND, on_top: bool) {
        let insert_after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Captures the normal window rectangle & maximized state via `GetWindowPlacement`
    /// (Argus Guide §2.4).
    pub fn capture_window_placement(hwnd: HWND) -> Option<WindowRect> {
        let mut wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe {
            GetWindowPlacement(hwnd, &mut wp).ok()?;
        }
        let r = wp.rcNormalPosition;
        let width = (r.right - r.left).max(640) as u32;
        let height = (r.bottom - r.top).max(480) as u32;
        Some(WindowRect {
            x: r.left,
            y: r.top,
            width,
            height,
            maximized: wp.showCmd == SW_SHOWMAXIMIZED.0 as u32,
        })
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct SingleInstanceGuard;

    impl SingleInstanceGuard {
        pub fn acquire() -> Option<Self> {
            Some(Self)
        }
    }
}

pub use imp::*;
