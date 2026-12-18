//! `rdp-app`: ArkeRDP application layer built on GPUI and Arke's visual architecture.

mod editor;
mod palette;
mod single_instance;
mod workspace;

use gpui::{App, AppContext, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use rdp_core::{AppStore, ThemeMode};
use rdp_ui::{bind_input_keys, theme};
use workspace::{
    CloseActiveTab, DismissOverlay, FocusSearch, NewConnection, OpenPalette, OpenSettings,
    ProbeAll, RdpWorkspace, ToggleSidebar,
};

pub fn run() {
    install_panic_hook();

    if std::env::args().any(|a| a == "--after-update") {
        std::thread::sleep(std::time::Duration::from_millis(700));
    }

    let Some(_instance_guard) = single_instance::acquire_or_activate_existing() else {
        return;
    };
    rdp_platform::cleanup_old_binary();

    let store = AppStore::load_default().unwrap_or_else(|e| {
        log::error!("Failed to load AppStore, falling back to temp store: {e}");
        AppStore::load_from_dir(std::env::temp_dir().join("ArkeRDP"))
            .expect("fallback store creation")
    });

    rdp_platform::set_close_to_tray(store.settings.close_to_tray);
    apply_initial_theme(&store);

    let _tray_guard = rdp_platform::TrayGuard::start(|| {});

    gpui_platform::application().run(move |cx: &mut App| {
        bind_input_keys(cx);
        bind_app_keys(cx);

        let appearance = if store.settings.use_mica && is_windows_11() {
            gpui::WindowBackgroundAppearance::MicaBackdrop
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        };

        let bounds = WindowBounds::Windowed(gpui::Bounds::centered(
            None,
            size(px(1220.), px(780.)),
            cx,
        ));

        let opts = WindowOptions {
            window_bounds: Some(bounds),
            titlebar: Some(TitlebarOptions {
                title: Some("ArkeRDP".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_decorations: Some(gpui::WindowDecorations::Client),
            window_background: appearance,
            focus: true,
            show: true,
            window_min_size: Some(size(px(860.), px(560.))),
            ..Default::default()
        };

        let initial_store = store;
        let _ = cx.open_window(opts, |window, cx| {
            apply_window_icon(window);
            let sys_dark = matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            );
            theme::apply_theme_mode(initial_store.settings.theme, sys_dark);
            let view = cx.new(|cx| RdpWorkspace::new(initial_store, window, cx));
            let view_for_close = view.clone();
            window.on_window_should_close(cx, move |_window, cx| {
                if rdp_platform::close_to_tray() && !rdp_platform::is_force_quit() {
                    let v = view_for_close.clone();
                    cx.spawn(async move |cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.prepare_hide_to_tray(cx);
                        });
                        rdp_platform::hide_main_window_to_tray();
                    })
                    .detach();
                    return false;
                }
                true
            });
            view
        });

        cx.activate(true);
    });
}

fn apply_initial_theme(store: &AppStore) {
    theme::set_density(store.settings.density);
    theme::set_accent(store.settings.accent_rgb);
    theme::set_scale(store.settings.scale_pct);
    theme::set_sidebar_collapsed(store.settings.sidebar_collapsed);
    theme::set_sidebar_base(store.settings.sidebar_width);
    theme::set_mica(store.settings.use_mica && is_windows_11());
    let dark = matches!(store.settings.theme, ThemeMode::Dark | ThemeMode::DarkGray);
    theme::apply_theme_mode(store.settings.theme, dark);
}

fn bind_app_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("ctrl-n", NewConnection, None),
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("f5", ProbeAll, None),
        KeyBinding::new("escape", DismissOverlay, None),
    ]);
}

#[cfg(windows)]
fn is_windows_11() -> bool {
    // Windows 11 starts at build 22000; Mica requires 22000+.
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    unsafe {
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // RtlGetVersion via ntdll avoids manifest version lie.
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn RtlGetVersion(lp_version_information: *mut OSVERSIONINFOW) -> i32;
        }
        if RtlGetVersion(&mut info) == 0 {
            return info.dwMajorVersion >= 10 && info.dwBuildNumber >= 22000;
        }
    }
    true
}

#[cfg(not(windows))]
fn is_windows_11() -> bool {
    false
}

#[cfg(windows)]
fn apply_window_icon(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SendMessageW,
        WM_SETICON,
    };
    use windows::core::PCWSTR;

    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        let hwnd = HWND(win32.hwnd.get() as *mut c_void);
        unsafe {
            if let Ok(hinst) = GetModuleHandleW(None) {
                let res_id = PCWSTR(1usize as *const u16);
                if let Ok(icon) =
                    LoadImageW(Some(hinst.into()), res_id, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED)
                {
                    let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(icon.0 as isize)));
                    let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(icon.0 as isize)));
                }
            }
        }
    }
}

#[cfg(not(windows))]
fn apply_window_icon(_window: &gpui::Window) {}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let dir = rdp_core::AppStore::default_data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let bt = std::backtrace::Backtrace::force_capture();
        let msg = format!("ArkeRDP panic:\n{info}\n\nBacktrace:\n{bt}\n");
        let _ = std::fs::write(dir.join("crash.log"), msg);
    }));
}
