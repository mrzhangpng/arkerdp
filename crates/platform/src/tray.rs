use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static FORCE_QUIT: AtomicBool = AtomicBool::new(false);

pub fn set_close_to_tray(enabled: bool) {
    CLOSE_TO_TRAY.store(enabled, Ordering::Relaxed);
}

pub fn close_to_tray() -> bool {
    CLOSE_TO_TRAY.load(Ordering::Relaxed)
}

pub fn is_force_quit() -> bool {
    FORCE_QUIT.load(Ordering::Relaxed)
}

pub fn request_force_quit() {
    FORCE_QUIT.store(true, Ordering::Relaxed);
}

pub fn show_main_window() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
        };
        use windows::core::w;

        if let Ok(hwnd) = FindWindowW(None, w!("ArkeRDP"))
            && !hwnd.0.is_null()
        {
            let _ = ShowWindow(hwnd, SW_SHOW);
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn hide_main_window_to_tray() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_HIDE, ShowWindow};
        use windows::core::w;

        if let Ok(hwnd) = FindWindowW(None, w!("ArkeRDP"))
            && !hwnd.0.is_null()
        {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        crate::trim_process_working_set();
    }
}

pub struct TrayGuard {
    #[cfg(windows)]
    tray_hwnd_raw: Arc<std::sync::atomic::AtomicIsize>,
}

impl TrayGuard {
    pub fn start(on_quit: impl Fn() + Send + Sync + 'static) -> Self {
        #[cfg(windows)]
        {
            let tray_hwnd_raw = Arc::new(std::sync::atomic::AtomicIsize::new(0));
            let holder = tray_hwnd_raw.clone();
            let on_quit = Arc::new(on_quit);
            std::thread::spawn(move || {
                win_impl::run_tray_loop(holder, on_quit);
            });
            Self { tray_hwnd_raw }
        }
        #[cfg(not(windows))]
        {
            let _ = on_quit;
            Self {}
        }
    }
}

#[cfg(windows)]
impl Drop for TrayGuard {
    fn drop(&mut self) {
        let raw = self.tray_hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                use std::ffi::c_void;
                use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                let _ = PostMessageW(
                    Some(HWND(raw as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

#[cfg(windows)]
mod win_impl {
    use super::{hide_main_window_to_tray, request_force_quit, show_main_window};
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
        DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, IDI_APPLICATION,
        IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadIconW, LoadImageW, MF_SEPARATOR, MF_STRING,
        MSG, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
        TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
        WM_RBUTTONUP, WNDCLASSW,
    };
    use windows::core::{GUID, PCWSTR, w};

    const TRAY_CALLBACK_MSG: u32 = WM_APP + 1;
    const TRAY_ICON_ID: u32 = 1;
    const NIM_ADD: u32 = 0x0000_0000;
    const NIM_DELETE: u32 = 0x0000_0002;
    const NIF_MESSAGE: u32 = 0x0000_0001;
    const NIF_ICON: u32 = 0x0000_0002;
    const NIF_TIP: u32 = 0x0000_0004;

    const CMD_SHOW: u32 = 1001;
    const CMD_HIDE: u32 = 1002;
    const CMD_EXIT: u32 = 1003;

    #[repr(C)]
    struct NOTIFYICONDATAW {
        cb_size: u32,
        hwnd: HWND,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: HICON,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_timeout_or_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: GUID,
        h_balloon_icon: HICON,
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconW(dwmessage: u32, lpdata: *const NOTIFYICONDATAW) -> i32;
    }

    static TASKBAR_CREATED_MSG: OnceLock<u32> = OnceLock::new();
    static QUIT_CALLBACK: OnceLock<Arc<dyn Fn() + Send + Sync>> = OnceLock::new();

    fn load_tray_icon() -> HICON {
        unsafe {
            if let Ok(hinst) = GetModuleHandleW(None) {
                let res_id = PCWSTR(1usize as *const u16);
                if let Ok(h) = LoadImageW(
                    Some(hinst.into()),
                    res_id,
                    IMAGE_ICON,
                    16,
                    16,
                    LR_DEFAULTSIZE | LR_SHARED,
                ) {
                    return HICON(h.0);
                }
            }
            LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
        }
    }

    fn build_nid(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
        let mut tip = [0u16; 128];
        let text = "ArkeRDP — 远程桌面管理";
        for (i, ch) in text.encode_utf16().take(127).enumerate() {
            tip[i] = ch;
        }
        NOTIFYICONDATAW {
            cb_size: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hwnd,
            u_id: TRAY_ICON_ID,
            u_flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            u_callback_message: TRAY_CALLBACK_MSG,
            h_icon: icon,
            sz_tip: tip,
            dw_state: 0,
            dw_state_mask: 0,
            sz_info: [0; 256],
            u_timeout_or_version: 0,
            sz_info_title: [0; 64],
            dw_info_flags: 0,
            guid_item: GUID::zeroed(),
            h_balloon_icon: HICON::default(),
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let taskbar_msg = *TASKBAR_CREATED_MSG.get_or_init(|| unsafe {
            RegisterWindowMessageW(w!("TaskbarCreated"))
        });

        if msg == taskbar_msg && taskbar_msg != 0 {
            let icon = load_tray_icon();
            let nid = build_nid(hwnd, icon);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            }
            return LRESULT(0);
        }

        match msg {
            TRAY_CALLBACK_MSG => {
                let event = (lparam.0 as u32) & 0xFFFF;
                if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
                    show_main_window();
                } else if event == WM_RBUTTONUP {
                    show_context_menu(hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let nid = build_nid(hwnd, HICON::default());
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                unsafe {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn show_context_menu(tray_hwnd: HWND) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW as usize, w!("显示主窗口 ArkeRDP"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_HIDE as usize, w!("隐藏到系统托盘"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT as usize, w!("退出 ArkeRDP"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(tray_hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                None,
                tray_hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            match cmd.0 as u32 {
                CMD_SHOW => show_main_window(),
                CMD_HIDE => hide_main_window_to_tray(),
                CMD_EXIT => {
                    request_force_quit();
                    let nid = build_nid(tray_hwnd, HICON::default());
                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                    if let Some(cb) = QUIT_CALLBACK.get() {
                        cb();
                    }
                    std::process::exit(0);
                }
                _ => {}
            }
        }
    }

    pub fn run_tray_loop(holder: Arc<AtomicIsize>, on_quit: Arc<dyn Fn() + Send + Sync>) {
        let _ = QUIT_CALLBACK.set(on_quit);
        let _ = TASKBAR_CREATED_MSG.get_or_init(|| unsafe {
            RegisterWindowMessageW(w!("TaskbarCreated"))
        });

        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: w!("ArkeRdpTrayClass"),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                Default::default(),
                w!("ArkeRdpTrayClass"),
                w!("ArkeRdpTray"),
                Default::default(),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst.into()),
                None,
            ) else {
                return;
            };

            holder.store(hwnd.0 as isize, Ordering::Relaxed);
            let icon = load_tray_icon();
            let nid = build_nid(hwnd, icon);
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            let _ = DestroyIcon(icon);
        }
    }
}
