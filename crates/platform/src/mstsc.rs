use crate::credential::sync_windows_credman;
use rdp_core::{ConnectionProfile, export_rdp_with_size};
use std::fs;
use std::path::Path;
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LaunchError {
    #[error("Host is empty")]
    EmptyHost,
    #[error("Failed to write temporary .rdp file: {0}")]
    Io(#[from] std::io::Error),
    #[error("Credential sync error: {0}")]
    Credential(#[from] crate::credential::CredentialError),
}

/// Syncs credentials to Windows Credential Manager (if saved) and launches native `mstsc.exe`.
pub fn launch_external_mstsc(
    data_dir: &Path,
    profile: &ConnectionProfile,
    fullscreen: bool,
) -> Result<(), LaunchError> {
    if profile.host.trim().is_empty() {
        return Err(LaunchError::EmptyHost);
    }

    if profile.has_saved_password {
        sync_windows_credman(data_dir, profile)?;
    }

    let rdp_dir = data_dir.join("runtime_rdp");
    fs::create_dir_all(&rdp_dir)?;
    let safe_id: String = profile
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let rdp_path = rdp_dir.join(format!("{safe_id}.rdp"));
    let screen_dims = current_screen_dimensions();
    let mut content = export_rdp_with_size(profile, fullscreen, Some(screen_dims));
    // Maximize windowed mstsc by default (`showCmd = 3`) and enable dynamic resolution scaling.
    if !fullscreen && profile.display_mode != rdp_core::DisplayMode::Fullscreen {
        let (sw, sh) = screen_dims;
        content.push_str(&format!("winposstr:s:0,3,0,0,{sw},{sh}\r\n"));
    }
    content.push_str("dynamic resolution:i:1\r\n");
    fs::write(&rdp_path, content)?;

    let mut cmd = Command::new("mstsc.exe");
    cmd.arg(&rdp_path);
    if fullscreen {
        cmd.arg("/f");
    }
    cmd.spawn()?;
    Ok(())
}

fn current_screen_dimensions() -> (u32, u32) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w >= 800 && h >= 600 {
            return (w as u32, h as u32);
        }
    }
    (1920, 1080)
}
