use crate::model::{ConnectionProfile, DisplayMode, ResolutionPreset};

/// Decodes raw `.rdp` file bytes (UTF-8 or UTF-16 LE with/without BOM) into a `ConnectionProfile`.
pub fn parse_rdp(bytes: &[u8], fallback_name: &str, new_id: impl Into<String>) -> Option<ConnectionProfile> {
    let text = decode_rdp_text(bytes)?;
    let mut host = String::new();
    let mut port: u16 = 3389;
    let mut username = String::new();
    let mut domain = String::new();
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    let mut screen_mode_id: Option<u32> = None;
    let mut smart_sizing = true;
    let mut redirect_clipboard = true;
    let mut redirect_drives = false;
    let mut redirect_audio = true;
    let mut enable_nla = true;
    let mut color_depth: u8 = 32;
    let mut gateway_host = String::new();

    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        // Format: `key:type:value` (type is `s` or `i`)
        let mut parts = line.splitn(3, ':');
        let Some(key) = parts.next() else { continue };
        let Some(_kind) = parts.next() else { continue };
        let Some(val) = parts.next() else { continue };
        let val = val.trim();

        match key.to_ascii_lowercase().as_str() {
            "full address" => {
                let (h, p) = split_host_port(val);
                host = h;
                if let Some(p) = p {
                    port = p;
                }
            }
            "server port" => {
                if let Ok(p) = val.parse::<u16>() {
                    port = p;
                }
            }
            "username" => username = val.to_owned(),
            "domain" => domain = val.to_owned(),
            "desktopwidth" => width = val.parse::<u32>().ok(),
            "desktopheight" => height = val.parse::<u32>().ok(),
            "screen mode id" => screen_mode_id = val.parse::<u32>().ok(),
            "smart sizing" => smart_sizing = val != "0",
            "redirectclipboard" => redirect_clipboard = val != "0",
            "redirectdrives" => redirect_drives = val != "0",
            "audiomode" => redirect_audio = val != "2",
            "enablecredsspsupport" => enable_nla = val != "0",
            "session bpp" => {
                if let Ok(bpp) = val.parse::<u8>() {
                    color_depth = bpp;
                }
            }
            "gatewayhostname" => gateway_host = val.to_owned(),
            _ => {}
        }
    }

    if host.is_empty() {
        return None;
    }

    let name = if fallback_name.trim().is_empty() {
        host.clone()
    } else {
        fallback_name.trim().to_owned()
    };

    let mut profile = ConnectionProfile::new(new_id, name, host);
    profile.port = port;
    profile.username = username;
    profile.domain = domain;
    profile.smart_sizing = smart_sizing;
    profile.redirect_clipboard = redirect_clipboard;
    profile.redirect_drives = redirect_drives;
    profile.redirect_audio = redirect_audio;
    profile.enable_nla = enable_nla;
    profile.color_depth = color_depth;
    profile.gateway_host = gateway_host;
    if screen_mode_id == Some(2) {
        profile.display_mode = DisplayMode::Fullscreen;
    }
    if let (Some(w), Some(h)) = (width, height) {
        profile.resolution = match (w, h) {
            (1280, 720) => ResolutionPreset::Hd1280x720,
            (1920, 1080) => ResolutionPreset::Fhd1920x1080,
            (2560, 1440) => ResolutionPreset::Qhd2560x1440,
            _ => ResolutionPreset::Custom { width: w, height: h },
        };
    }
    Some(profile)
}

/// Generates standard `.rdp` text content for launching `mstsc.exe` or exporting a profile.
pub fn export_rdp(profile: &ConnectionProfile, force_fullscreen: bool) -> String {
    export_rdp_with_size(profile, force_fullscreen, None)
}

/// Generates `.rdp` text with an optional fallback `(width, height)` when `resolution` is `FitWindow`.
pub fn export_rdp_with_size(
    profile: &ConnectionProfile,
    force_fullscreen: bool,
    fit_fallback: Option<(u32, u32)>,
) -> String {
    let mut lines = Vec::with_capacity(18);
    let screen_mode = if force_fullscreen || profile.display_mode == DisplayMode::Fullscreen {
        2
    } else {
        1
    };
    lines.push(format!("screen mode id:i:{screen_mode}"));
    lines.push(format!("full address:s:{}", profile.target_address()));
    lines.push(format!("server port:i:{}", profile.port));

    let user = profile.qualified_username();
    if !user.is_empty() {
        lines.push(format!("username:s:{user}"));
    }
    if !profile.domain.trim().is_empty() {
        lines.push(format!("domain:s:{}", profile.domain.trim()));
    }
    let dims = profile
        .resolution
        .dimensions()
        .or(fit_fallback);
    if let Some((w, h)) = dims {
        lines.push(format!("desktopwidth:i:{}", w.max(800)));
        lines.push(format!("desktopheight:i:{}", h.max(600)));
    }
    lines.push(format!("session bpp:i:{}", profile.color_depth));
    lines.push(format!("smart sizing:i:{}", i32::from(profile.smart_sizing)));
    lines.push(format!("redirectclipboard:i:{}", i32::from(profile.redirect_clipboard)));
    lines.push(format!("redirectdrives:i:{}", i32::from(profile.redirect_drives)));
    lines.push(format!("audiomode:i:{}", if profile.redirect_audio { 0 } else { 2 }));
    lines.push(format!("enablecredsspsupport:i:{}", i32::from(profile.enable_nla)));
    lines.push("prompt for credentials:i:0".to_owned());
    lines.push("authentication level:i:2".to_owned());
    if !profile.gateway_host.trim().is_empty() {
        lines.push(format!("gatewayhostname:s:{}", profile.gateway_host.trim()));
        lines.push("gatewayusagemethod:i:2".to_owned());
    }
    lines.join("\r\n") + "\r\n"
}

pub fn split_host_port(raw: &str) -> (String, Option<u16>) {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') {
        if let Some(end) = trimmed.find(']') {
            let host = trimmed[1..end].to_owned();
            let port = trimmed[end + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok());
            return (host, port);
        }
    }
    if let Some((h, p)) = trimmed.rsplit_once(':')
        && !h.contains(':')
        && let Ok(port) = p.parse::<u16>()
    {
        return (h.to_owned(), Some(port));
    }
    (trimmed.to_owned(), None)
}

fn decode_rdp_text(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&u16s).ok();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&u16s).ok();
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_rdp_file() {
        let mut p = ConnectionProfile::new("1", "Prod DB", "10.0.0.15");
        p.port = 13389;
        p.username = "Administrator".into();
        p.resolution = ResolutionPreset::Fhd1920x1080;
        p.redirect_drives = true;
        let text = export_rdp(&p, false);
        let parsed = parse_rdp(text.as_bytes(), "Prod DB", "2").unwrap();
        assert_eq!(parsed.host, "10.0.0.15");
        assert_eq!(parsed.port, 13389);
        assert_eq!(parsed.username, "Administrator");
        assert_eq!(parsed.resolution, ResolutionPreset::Fhd1920x1080);
        assert!(parsed.redirect_drives);
    }
}
