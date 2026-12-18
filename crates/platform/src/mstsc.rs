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
    // When resolution is FitWindow, give mstsc a comfortable 1600x960 default instead of Windows' tiny 800x600 fallback.
    let content = export_rdp_with_size(profile, fullscreen, Some((1600, 960)));
    fs::write(&rdp_path, content)?;

    Command::new("mstsc.exe").arg(&rdp_path).spawn()?;
    Ok(())
}
