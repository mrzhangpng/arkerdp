use rdp_core::ConnectionProfile;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Windows API error: {0}")]
    Win32(String),
}

fn secrets_path(data_dir: &Path) -> PathBuf {
    data_dir.join("secrets.dpapi.json")
}

#[cfg(windows)]
mod win_impl {
    use super::CredentialError;
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Credentials::{
        CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
        CredWriteW,
    };
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::{PCWSTR, PWSTR};

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn dpapi_encrypt(plain: &str) -> Result<String, CredentialError> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let bytes = plain.as_bytes();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(
                &in_blob,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
            .map_err(|e| CredentialError::Win32(format!("CryptProtectData: {e}")))?;

            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let encoded = base64_encode(slice);
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut c_void)));
            Ok(encoded)
        }
    }

    pub fn dpapi_decrypt(encoded: &str) -> Result<String, CredentialError> {
        if encoded.is_empty() {
            return Ok(String::new());
        }
        let raw = base64_decode(encoded)
            .ok_or_else(|| CredentialError::Win32("Invalid base64 DPAPI blob".to_owned()))?;
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: raw.len() as u32,
            pbData: raw.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
            .map_err(|e| CredentialError::Win32(format!("CryptUnprotectData: {e}")))?;

            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let result = String::from_utf8_lossy(slice).into_owned();
            let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut c_void)));
            Ok(result)
        }
    }

    /// Writes `TERMSRV/<host>` into Windows Credential Manager so external `mstsc.exe` signs in without prompting.
    pub fn write_termsrv_credential(
        host: &str,
        username: &str,
        password: &str,
    ) -> Result<(), CredentialError> {
        let host = host.trim();
        if host.is_empty() || username.trim().is_empty() || password.is_empty() {
            return Ok(());
        }
        let target = format!("TERMSRV/{host}");
        let mut target_w = to_wide(&target);
        let mut user_w = to_wide(username.trim());
        let pass_utf16: Vec<u16> = password.encode_utf16().collect();
        let pass_bytes_len = (pass_utf16.len() * 2) as u32;

        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target_w.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: Default::default(),
            CredentialBlobSize: pass_bytes_len,
            CredentialBlob: pass_utf16.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(user_w.as_mut_ptr()),
        };

        unsafe {
            CredWriteW(&cred, 0)
                .map_err(|e| CredentialError::Win32(format!("CredWriteW({target}): {e}")))
        }
    }

    pub fn delete_termsrv_credential(host: &str) {
        let target = format!("TERMSRV/{}", host.trim());
        let target_w = to_wide(&target);
        unsafe {
            let _ = CredDeleteW(PCWSTR(target_w.as_ptr()), CRED_TYPE_GENERIC, Some(0));
        }
    }

    fn base64_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn base64_decode(input: &str) -> Option<Vec<u8>> {
        let val = |c: u8| -> Option<u32> {
            match c {
                b'A'..=b'Z' => Some((c - b'A') as u32),
                b'a'..=b'z' => Some((c - b'a' + 26) as u32),
                b'0'..=b'9' => Some((c - b'0' + 52) as u32),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        };
        let bytes: Vec<u8> = input
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        if bytes.len() % 4 != 0 {
            return None;
        }
        let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
        for chunk in bytes.chunks_exact(4) {
            let a = val(chunk[0])?;
            let b = val(chunk[1])?;
            let c = if chunk[2] == b'=' { None } else { Some(val(chunk[2])?) };
            let d = if chunk[3] == b'=' { None } else { Some(val(chunk[3])?) };
            let n = (a << 18) | (b << 12) | (c.unwrap_or(0) << 6) | d.unwrap_or(0);
            out.push(((n >> 16) & 0xff) as u8);
            if c.is_some() {
                out.push(((n >> 8) & 0xff) as u8);
            }
            if d.is_some() {
                out.push((n & 0xff) as u8);
            }
        }
        Some(out)
    }
}

fn load_map(data_dir: &Path) -> Result<HashMap<String, String>, CredentialError> {
    let path = secrets_path(data_dir);
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

fn save_map(data_dir: &Path, map: &HashMap<String, String>) -> Result<(), CredentialError> {
    fs::create_dir_all(data_dir)?;
    let bytes = serde_json::to_vec_pretty(map)?;
    fs::write(secrets_path(data_dir), bytes)?;
    Ok(())
}

/// Encrypts and stores a password per profile ID using Windows DPAPI (current user scoped).
pub fn save_profile_secret(
    data_dir: &Path,
    profile_id: &str,
    password: &str,
) -> Result<(), CredentialError> {
    let mut map = load_map(data_dir)?;
    if password.is_empty() {
        map.remove(profile_id);
    } else {
        #[cfg(windows)]
        let enc = win_impl::dpapi_encrypt(password)?;
        #[cfg(not(windows))]
        let enc = password.to_owned();
        map.insert(profile_id.to_owned(), enc);
    }
    save_map(data_dir, &map)
}

pub fn load_profile_secret(
    data_dir: &Path,
    profile_id: &str,
) -> Result<Option<String>, CredentialError> {
    let map = load_map(data_dir)?;
    let Some(enc) = map.get(profile_id) else {
        return Ok(None);
    };
    #[cfg(windows)]
    {
        Ok(Some(win_impl::dpapi_decrypt(enc)?))
    }
    #[cfg(not(windows))]
    {
        Ok(Some(enc.clone()))
    }
}

pub fn delete_profile_secret(data_dir: &Path, profile_id: &str) -> Result<(), CredentialError> {
    let mut map = load_map(data_dir)?;
    if map.remove(profile_id).is_some() {
        save_map(data_dir, &map)?;
    }
    Ok(())
}

/// Syncs the profile's stored password to Windows Credential Manager (`TERMSRV/<host>`) so `mstsc.exe` auto-authenticates.
pub fn sync_windows_credman(
    data_dir: &Path,
    profile: &ConnectionProfile,
) -> Result<(), CredentialError> {
    #[cfg(windows)]
    {
        let user = profile.qualified_username();
        if let Some(pwd) = load_profile_secret(data_dir, &profile.id)?
            && !pwd.is_empty()
            && !user.is_empty()
        {
            win_impl::write_termsrv_credential(&profile.host, &user, &pwd)?;
            if profile.port != 3389 {
                win_impl::write_termsrv_credential(&profile.target_address(), &user, &pwd)?;
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (data_dir, profile);
    }
    Ok(())
}

pub fn remove_windows_credman(profile: &ConnectionProfile) {
    #[cfg(windows)]
    {
        win_impl::delete_termsrv_credential(&profile.host);
        if profile.port != 3389 {
            win_impl::delete_termsrv_credential(&profile.target_address());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = profile;
    }
}
