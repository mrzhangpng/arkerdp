use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Theme mode matching Arke's three built-in looks plus system sync.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
    DarkGray,
}

/// UI density matching Arke's Compact / Standard / Comfortable rows & frame spacing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

/// How an RDP session is opened when launched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    /// Embedded as a tab inside the ArkeRDP window via MsRdpClient ActiveX.
    #[default]
    Embedded,
    /// Launched in an external Windows `mstsc.exe` window.
    ExternalMstsc,
    /// Launched in external `mstsc.exe` full-screen mode.
    Fullscreen,
}

/// Resolution template for a connection profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResolutionPreset {
    #[default]
    FitWindow,
    Hd1280x720,
    Fhd1920x1080,
    Qhd2560x1440,
    Custom {
        width: u32,
        height: u32,
    },
}

impl ResolutionPreset {
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match *self {
            Self::FitWindow => None,
            Self::Hd1280x720 => Some((1280, 720)),
            Self::Fhd1920x1080 => Some((1920, 1080)),
            Self::Qhd2560x1440 => Some((2560, 1440)),
            Self::Custom { width, height } => Some((width.max(640), height.max(480))),
        }
    }

    pub fn label(&self) -> String {
        match *self {
            Self::FitWindow => "自适应窗口".to_owned(),
            Self::Hd1280x720 => "1280 × 720".to_owned(),
            Self::Fhd1920x1080 => "1920 × 1080".to_owned(),
            Self::Qhd2560x1440 => "2560 × 1440".to_owned(),
            Self::Custom { width, height } => format!("{width} × {height}"),
        }
    }
}

/// Visual layout mode for the main connections list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewLayout {
    #[default]
    List,
    Grid,
}

/// Live TCP connectivity probe state for a host (runtime only, not persisted).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LatencyState {
    #[default]
    Unknown,
    Checking,
    Online(u32),
    Offline,
}

#[derive(Clone, Debug, Default)]
pub struct HostStatus {
    pub latency: LatencyState,
    pub checked_at_unix: Option<u64>,
}

/// A named group / workspace folder for organizing RDP servers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color_hex: Option<u32>,
    #[serde(default)]
    pub order: i32,
}

/// A single saved RDP connection profile (unlimited count).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_rdp_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub resolution: ResolutionPreset,
    #[serde(default = "default_true")]
    pub smart_sizing: bool,
    #[serde(default = "default_true")]
    pub redirect_clipboard: bool,
    #[serde(default)]
    pub redirect_drives: bool,
    #[serde(default = "default_true")]
    pub redirect_audio: bool,
    #[serde(default = "default_true")]
    pub enable_nla: bool,
    #[serde(default = "default_bpp")]
    pub color_depth: u8,
    #[serde(default)]
    pub gateway_host: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub has_saved_password: bool,
    #[serde(default)]
    pub use_count: u64,
    #[serde(default)]
    pub last_connected_unix: Option<u64>,
    #[serde(default)]
    pub created_at_unix: u64,
    #[serde(default)]
    pub updated_at_unix: u64,
}

const fn default_rdp_port() -> u16 {
    3389
}

const fn default_true() -> bool {
    true
}

const fn default_bpp() -> u8 {
    32
}

impl ConnectionProfile {
    pub fn new(id: impl Into<String>, name: impl Into<String>, host: impl Into<String>) -> Self {
        let now = unix_now();
        Self {
            id: id.into(),
            name: name.into(),
            host: host.into(),
            port: 3389,
            username: String::new(),
            domain: String::new(),
            group_id: None,
            tags: Vec::new(),
            favorite: false,
            display_mode: DisplayMode::Embedded,
            resolution: ResolutionPreset::FitWindow,
            smart_sizing: true,
            redirect_clipboard: true,
            redirect_drives: false,
            redirect_audio: true,
            enable_nla: true,
            color_depth: 32,
            gateway_host: String::new(),
            notes: String::new(),
            has_saved_password: false,
            use_count: 0,
            last_connected_unix: None,
            created_at_unix: now,
            updated_at_unix: now,
        }
    }

    /// Host:port target string used for RDP / Windows Credential Manager (`TERMSRV/<host>`).
    pub fn target_address(&self) -> String {
        if self.port == 3389 {
            self.host.trim().to_owned()
        } else {
            format!("{}:{}", self.host.trim(), self.port)
        }
    }

    /// Full username formatted as `DOMAIN\user` if domain is set.
    pub fn qualified_username(&self) -> String {
        let u = self.username.trim();
        let d = self.domain.trim();
        if d.is_empty() || u.contains('\\') || u.contains('@') {
            u.to_owned()
        } else if u.is_empty() {
            String::new()
        } else {
            format!("{d}\\{u}")
        }
    }
}

/// Application preferences persisted alongside connections.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub density: Density,
    #[serde(default)]
    pub accent_rgb: Option<u32>,
    #[serde(default = "default_true")]
    pub use_mica: bool,
    #[serde(default = "default_scale")]
    pub scale_pct: u32,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_sidebar_w")]
    pub sidebar_width: f32,
    #[serde(default)]
    pub view_layout: ViewLayout,
    #[serde(default = "default_true")]
    pub probe_on_startup: bool,
    #[serde(default = "default_true")]
    pub auto_sync_windows_credman: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
}

const fn default_scale() -> u32 {
    100
}

const fn default_sidebar_w() -> f32 {
    248.0
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            density: Density::Standard,
            accent_rgb: None,
            use_mica: true,
            scale_pct: 100,
            sidebar_collapsed: false,
            sidebar_width: 248.0,
            view_layout: ViewLayout::List,
            probe_on_startup: true,
            auto_sync_windows_credman: true,
            close_to_tray: true,
        }
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
