//! Ensures only a single `ArkeRDP` process runs at a time; a second launch activates the
//! existing window and exits immediately without allocating a second GPUI/DirectX instance.

#[cfg(windows)]
pub struct SingleInstanceGuard {
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(not(windows))]
pub struct SingleInstanceGuard;

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Attempts to acquire the primary instance lock.
/// Returns `Some(guard)` if this process is the primary instance, or `None` if an existing
/// instance was found and brought to the foreground.
pub fn acquire_or_activate_existing() -> Option<SingleInstanceGuard> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
        };
        use windows::core::w;

        let Ok(handle) = (unsafe { CreateMutexW(None, false, w!("Local\\ArkeRDP_SingleInstance")) })
        else {
            return Some(SingleInstanceGuard {
                handle: windows::Win32::Foundation::HANDLE::default(),
            });
        };

        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
                if let Ok(hwnd) = FindWindowW(None, w!("ArkeRDP"))
                    && !hwnd.0.is_null()
                {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                        hwnd,
                        windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
                    );
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            return None;
        }

        Some(SingleInstanceGuard { handle })
    }
    #[cfg(not(windows))]
    {
        Some(SingleInstanceGuard)
    }
}
