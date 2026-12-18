//! `rdp-platform`: Windows integration behind clean Rust APIs.

pub mod credential;
pub mod mstsc;
pub mod picker;
pub mod probe;
pub mod rdp_embed;
pub mod registry;
pub mod tray;
pub mod updater;

pub use credential::{
    delete_profile_secret, load_profile_secret, save_profile_secret, sync_windows_credman,
};
pub use mstsc::launch_external_mstsc;
pub use picker::{
    pick_rdp_files_to_import, pick_rdp_save_path, spawn_pick_rdp_files, spawn_pick_rdp_save,
};
pub use probe::{ProbeUpdate, spawn_batch_probe};
pub use rdp_embed::{
    EmbeddedRdpSession, RdpSessionState, set_window_immersive_dark_mode,
    trim_process_working_set,
};
pub use registry::import_windows_mru_connections;
pub use tray::{
    TrayGuard, close_to_tray, hide_main_window_to_tray, is_force_quit, request_force_quit,
    set_close_to_tray, show_main_window,
};
pub use updater::{
    CURRENT_VERSION, REPO_RELEASES_URL, ReleaseInfo, UpdateCheckResult, check_latest_release,
    cleanup_old_binary, download_and_apply_update,
};
