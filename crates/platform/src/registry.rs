use rdp_core::{AppStore, ConnectionProfile};

/// Imports Windows built-in `mstsc` recent 10 connections from Registry:
/// - `HKCU\Software\Microsoft\Terminal Server Client\Default` (`MRU0`..`MRU9`)
/// - `HKCU\Software\Microsoft\Terminal Server Client\Servers\<host>` (`UsernameHint`)
pub fn import_windows_mru_connections() -> Vec<ConnectionProfile> {
    #[cfg(windows)]
    {
        win_impl::read_mru_connections()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use rdp_core::rdp_file::split_host_port;
    use std::collections::BTreeMap;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_reg_sz(hkey: HKEY, value_name: &str) -> Option<String> {
        let name_w = to_wide(value_name);
        let mut reg_type = REG_SZ;
        let mut byte_len: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut reg_type as *mut _ as *mut _),
                None,
                Some(&mut byte_len),
            )
        };
        if status != ERROR_SUCCESS || byte_len < 2 {
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut byte_len),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let char_len = (byte_len as usize) / 2;
        let s = String::from_utf16_lossy(&buf[..char_len]);
        let trimmed = s.trim_end_matches('\0').trim().to_owned();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    fn open_hkcu(subkey: &str) -> Option<HKEY> {
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_w.as_ptr()),
                Some(0),
                KEY_READ,
                &mut hkey,
            )
        };
        if status == ERROR_SUCCESS {
            Some(hkey)
        } else {
            None
        }
    }

    pub fn read_mru_connections() -> Vec<ConnectionProfile> {
        let mut discovered: BTreeMap<String, ConnectionProfile> = BTreeMap::new();

        // 1. Read MRU0..MRU9 order
        if let Some(default_key) =
            open_hkcu(r"Software\Microsoft\Terminal Server Client\Default")
        {
            for idx in 0..10 {
                let name = format!("MRU{idx}");
                if let Some(raw_addr) = read_reg_sz(default_key, &name) {
                    let (host, port_opt) = split_host_port(&raw_addr);
                    if !host.is_empty() {
                        let key = raw_addr.to_ascii_lowercase();
                        let mut profile =
                            ConnectionProfile::new(AppStore::next_id("mru"), host.clone(), host);
                        if let Some(p) = port_opt {
                            profile.port = p;
                        }
                        profile.tags.push("系统MRU导入".to_owned());
                        discovered.entry(key).or_insert(profile);
                    }
                }
            }
            unsafe {
                let _ = RegCloseKey(default_key);
            }
        }

        // 2. Read Servers subkeys for UsernameHint & extra saved hosts
        let servers_path = r"Software\Microsoft\Terminal Server Client\Servers";
        if let Some(servers_key) = open_hkcu(servers_path) {
            let mut idx = 0u32;
            loop {
                let mut name_buf = vec![0u16; 260];
                let mut name_len = name_buf.len() as u32;
                let status = unsafe {
                    RegEnumKeyExW(
                        servers_key,
                        idx,
                        Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                        &mut name_len,
                        None,
                        None,
                        None,
                        None,
                    )
                };
                if status != ERROR_SUCCESS {
                    break;
                }
                idx += 1;
                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let full_sub = format!(r"{servers_path}\{sub_name}");
                let username_hint = open_hkcu(&full_sub).and_then(|hk| {
                    let u = read_reg_sz(hk, "UsernameHint");
                    unsafe {
                        let _ = RegCloseKey(hk);
                    }
                    u
                });

                let (host, port_opt) = split_host_port(&sub_name);
                if host.is_empty() {
                    continue;
                }
                let key = sub_name.to_ascii_lowercase();
                let entry = discovered.entry(key).or_insert_with(|| {
                    let mut p =
                        ConnectionProfile::new(AppStore::next_id("reg"), host.clone(), host);
                    if let Some(port) = port_opt {
                        p.port = port;
                    }
                    p.tags.push("系统注册表".to_owned());
                    p
                });
                if let Some(u) = username_hint
                    && entry.username.is_empty()
                {
                    if let Some((dom, usr)) = u.split_once('\\') {
                        entry.domain = dom.to_owned();
                        entry.username = usr.to_owned();
                    } else {
                        entry.username = u;
                    }
                }
            }
            unsafe {
                let _ = RegCloseKey(servers_key);
            }
        }

        discovered.into_values().collect()
    }
}
