use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_RELEASES_LATEST_WEB: &str = "https://github.com/mrzhangpng/arkerdp/releases/latest";
pub const REPO_API_LATEST: &str = "https://api.github.com/repos/mrzhangpng/arkerdp/releases/latest";
pub const REPO_RELEASES_URL: &str = "https://github.com/mrzhangpng/arkerdp/releases";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub download_url: String,
    pub asset_name: String,
    pub asset_size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate { latest_tag: String },
    Available(ReleaseInfo),
    NoReleasesYet,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = fs::remove_file(old);
        }
        let new_tmp = exe.with_extension("exe.new");
        if new_tmp.exists() {
            let _ = fs::remove_file(new_tmp);
        }
    }
}

/// Checks GitHub's latest release using the web redirect (`/releases/latest` -> `/releases/tag/vX.Y.Z`)
/// so shared proxy/NAT IPs never hit `api.github.com`'s 60 req/hr unauthenticated 403 rate limit.
pub fn check_latest_release() -> Result<UpdateCheckResult, String> {
    if let Some(tag_name) = resolve_latest_tag_via_web()? {
        let latest_ver = tag_name.trim().trim_start_matches(['v', 'V']).to_owned();
        if !is_newer_version(&latest_ver, CURRENT_VERSION) {
            return Ok(UpdateCheckResult::UpToDate {
                latest_tag: tag_name,
            });
        }

        let asset_name = "arkerdp-x86_64-windows.exe".to_owned();
        let download_url = format!(
            "https://github.com/mrzhangpng/arkerdp/releases/download/{tag_name}/{asset_name}"
        );
        let html_url = format!("https://github.com/mrzhangpng/arkerdp/releases/tag/{tag_name}");

        // Best-effort metadata enrichment from API (non-fatal if rate-limited with 403).
        let (title, notes, asset_size) = match check_via_api() {
            Ok(Some(api_info)) if api_info.tag_name == tag_name => {
                (api_info.title, api_info.notes, api_info.asset_size)
            }
            _ => {
                let sz = probe_content_length(&download_url).unwrap_or(0);
                (format!("ArkeRDP {tag_name}"), String::new(), sz)
            }
        };

        return Ok(UpdateCheckResult::Available(ReleaseInfo {
            tag_name,
            version: latest_ver,
            title,
            notes,
            html_url,
            download_url,
            asset_name,
            asset_size,
        }));
    }

    Ok(UpdateCheckResult::NoReleasesYet)
}

fn check_via_api() -> Result<Option<ReleaseInfo>, String> {
    let (status, bytes) = http_get_bytes(
        REPO_API_LATEST,
        "Accept: application/vnd.github+json\r\nUser-Agent: ArkeRDP-Updater\r\n",
    )?;
    if status < 200 || status >= 300 {
        return Ok(None);
    }
    let rel: GhRelease =
        serde_json::from_slice(&bytes).map_err(|e| format!("解析 Release JSON 失败: {e}"))?;
    let latest_ver = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_owned();
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("arkerdp-x86_64-windows.exe"))
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        });

    let Some(asset) = asset else {
        return Ok(None);
    };

    Ok(Some(ReleaseInfo {
        tag_name: rel.tag_name,
        version: latest_ver,
        title: rel.name,
        notes: rel.body,
        html_url: rel.html_url,
        download_url: asset.browser_download_url.clone(),
        asset_name: asset.name.clone(),
        asset_size: asset.size,
    }))
}

fn extract_tag_from_location(location: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = location.find(marker)?;
    let rest = &location[idx + marker.len()..];
    let tag = rest.split(['?', '#', '/']).next()?.trim();
    (!tag.is_empty()).then(|| tag.to_owned())
}

/// Downloads the release `.exe`, swaps it into place, launches the updated binary, and returns `Ok(exe_path)`.
pub fn download_and_apply_update(download_url: &str) -> Result<PathBuf, String> {
    let current_exe =
        std::env::current_exe().map_err(|e| format!("获取当前程序路径失败: {e}"))?;
    let new_exe = current_exe.with_extension("exe.new");
    let old_exe = current_exe.with_extension("exe.old");

    let (status, bytes) = http_get_bytes(download_url, "User-Agent: ArkeRDP-Updater\r\n")?;
    if status < 200 || status >= 300 {
        return Err(format!("下载安装包失败，HTTP 状态码 {status}"));
    }
    if bytes.len() < 512 * 1024 || !bytes.starts_with(b"MZ") {
        return Err("下载的文件不是有效的 Windows 可执行程序".to_owned());
    }

    fs::write(&new_exe, &bytes).map_err(|e| format!("写入更新包失败: {e}"))?;
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    // Rename running exe -> .old, move .new -> current_exe, then launch new binary.
    fs::rename(&current_exe, &old_exe).map_err(|e| {
        let _ = fs::remove_file(&new_exe);
        format!("重命名旧程序失败（请确认目录有写入权限）: {e}")
    })?;
    if let Err(e) = fs::rename(&new_exe, &current_exe) {
        let _ = fs::rename(&old_exe, &current_exe);
        return Err(format!("替换为新版本失败: {e}"));
    }

    std::process::Command::new(&current_exe)
        .arg("--after-update")
        .spawn()
        .map_err(|e| format!("启动新版本失败: {e}"))?;

    Ok(current_exe)
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.split(['-', '+']).next().unwrap_or(s);
        let mut parts = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(latest) > parse(current)
}

#[cfg(windows)]
fn resolve_latest_tag_via_web() -> Result<Option<String>, String> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        WINHTTP_QUERY_LOCATION,
    };

    let (status, location, _) = winhttp_request(
        "HEAD",
        REPO_RELEASES_LATEST_WEB,
        "User-Agent: ArkeRDP-Updater\r\n",
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        false,
        Some(WINHTTP_QUERY_LOCATION),
    )?;

    if status == 404 {
        return Ok(None);
    }
    if (300..400).contains(&status) {
        if let Some(loc) = location {
            return Ok(extract_tag_from_location(&loc));
        }
        return Ok(None);
    }
    if status >= 400 {
        return Err(format!("访问 GitHub Releases 页面返回状态码 {status}"));
    }
    Ok(None)
}

#[cfg(windows)]
fn probe_content_length(url: &str) -> Option<u64> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_CONTENT_LENGTH,
    };
    let (status, header, _) = winhttp_request(
        "HEAD",
        url,
        "User-Agent: ArkeRDP-Updater\r\n",
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
        false,
        Some(WINHTTP_QUERY_CONTENT_LENGTH),
    )
    .ok()?;
    if (200..300).contains(&status) {
        header.and_then(|s| s.trim().parse::<u64>().ok())
    } else {
        None
    }
}

#[cfg(windows)]
fn http_get_bytes(url: &str, extra_headers: &str) -> Result<(u32, Vec<u8>), String> {
    use windows::Win32::Networking::WinHttp::WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
    let (status, _, body) = winhttp_request(
        "GET",
        url,
        extra_headers,
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
        true,
        None,
    )?;
    Ok((status, body))
}

#[cfg(windows)]
fn winhttp_request(
    verb: &str,
    url: &str,
    extra_headers: &str,
    redirect_policy: u32,
    read_body: bool,
    query_header_id: Option<u32>,
) -> Result<(u32, Option<String>, Vec<u8>), String> {
    use std::ffi::c_void;
    use windows::Win32::Networking::WinHttp::{
        URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
        WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    };
    use windows::core::{PCWSTR, PWSTR, w};

    struct HandleGuard(*mut c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let url_w: Vec<u16> = url.encode_utf16().collect();
    let mut host_buf = vec![0u16; 256];
    let mut path_buf = vec![0u16; 2048];
    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&url_w, 0, &mut comps)
            .map_err(|e| format!("解析 URL 失败: {e}"))?;
    }

    let host_len = comps.dwHostNameLength as usize;
    let path_len = comps.dwUrlPathLength as usize;
    let mut host_w = host_buf[..host_len].to_vec();
    host_w.push(0);
    let mut path_w = if path_len > 0 {
        path_buf[..path_len].to_vec()
    } else {
        vec![b'/' as u16]
    };
    path_w.push(0);

    let session = unsafe {
        WinHttpOpen(
            w!("ArkeRDP/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err("WinHttpOpen 初始化失败".to_owned());
    }
    let _g_sess = HandleGuard(session);
    unsafe {
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 30_000, 60_000);
    }

    let conn = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), comps.nPort, 0) };
    if conn.is_null() {
        return Err("WinHttpConnect 连接失败".to_owned());
    }
    let _g_conn = HandleGuard(conn);

    let flags = if comps.nScheme.0 == 2 {
        WINHTTP_FLAG_SECURE
    } else {
        Default::default()
    };
    let verb_w: Vec<u16> = verb.encode_utf16().chain(std::iter::once(0)).collect();
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    };
    if req.is_null() {
        return Err("WinHttpOpenRequest 创建请求失败".to_owned());
    }
    let _g_req = HandleGuard(req);

    unsafe {
        let policy = redirect_policy.to_ne_bytes();
        let _ = WinHttpSetOption(Some(req), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy));
    }

    let headers_w: Vec<u16> = extra_headers.encode_utf16().collect();
    let hdr_opt = (!headers_w.is_empty()).then_some(headers_w.as_slice());
    unsafe {
        WinHttpSendRequest(req, hdr_opt, None, 0, 0, 0)
            .map_err(|e| format!("网络请求发送失败: {e}"))?;
        WinHttpReceiveResponse(req, std::ptr::null_mut())
            .map_err(|e| format!("接收响应失败: {e}"))?;
    }

    let mut status_code: u32 = 0;
    let mut status_size = std::mem::size_of::<u32>() as u32;
    let mut idx = 0u32;
    unsafe {
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut status_size,
            &mut idx,
        );
    }

    let queried_header = if let Some(qid) = query_header_id {
        let mut buf = vec![0u16; 1024];
        let mut byte_len = (buf.len() * 2) as u32;
        let mut h_idx = 0u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                req,
                qid,
                PCWSTR::null(),
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut byte_len,
                &mut h_idx,
            )
            .is_ok()
        };
        if ok && byte_len >= 2 {
            let chars = (byte_len as usize) / 2;
            Some(
                String::from_utf16_lossy(&buf[..chars])
                    .trim_end_matches('\0')
                    .to_owned(),
            )
        } else {
            None
        }
    } else {
        None
    };

    let mut body = Vec::new();
    if read_body {
        loop {
            let mut avail: u32 = 0;
            unsafe {
                WinHttpQueryDataAvailable(req, &mut avail)
                    .map_err(|e| format!("读取响应长度失败: {e}"))?;
            }
            if avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            unsafe {
                WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, avail, &mut read)
                    .map_err(|e| format!("读取数据失败: {e}"))?;
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
    }

    Ok((status_code, queried_header, body))
}

#[cfg(not(windows))]
fn resolve_latest_tag_via_web() -> Result<Option<String>, String> {
    Err("Windows only".to_owned())
}

#[cfg(not(windows))]
fn probe_content_length(_url: &str) -> Option<u64> {
    None
}

#[cfg(not(windows))]
fn http_get_bytes(_url: &str, _extra_headers: &str) -> Result<(u32, Vec<u8>), String> {
    Err("Windows only".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_compare_works() {
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(is_newer_version("0.2.0", "0.1.9"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.0.9", "0.1.0"));
    }

    #[test]
    fn extract_tag_from_redirect() {
        assert_eq!(
            extract_tag_from_location("https://github.com/mrzhangpng/arkerdp/releases/tag/v0.1.1"),
            Some("v0.1.1".to_owned())
        );
        assert_eq!(
            extract_tag_from_location("https://github.com/mrzhangpng/arkerdp/releases"),
            None
        );
    }
}
