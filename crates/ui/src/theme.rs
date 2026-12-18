//! Design tokens matching Arke's `theme.rs`:
//! - Two color layers: raw `Palette` (`LIGHT`, `DARK`, `GRAY`) and semantic functions.
//! - Scales for spacing (`s_2`..`s_32`), heights (`h_ctl`, `h_row`, `h_bar`), radii (`r_4`, `r_8`, `r_12`).
//! - Typography roles (`type_page_title`, `type_nav_group`, `type_mono`, etc.).

use gpui::{FontWeight, Hsla, Pixels, Rgba, Styled, px};
use rdp_core::{Density, ThemeMode};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const WINDOWS_UI_FONT: &str = "Segoe UI Variable Text";
const WINDOWS_MONO_FONT: &str = "Cascadia Mono";

pub const FW_STRONG: FontWeight = FontWeight::SEMIBOLD;

pub fn ui_font() -> gpui::SharedString {
    WINDOWS_UI_FONT.into()
}

pub fn mono_font() -> gpui::SharedString {
    WINDOWS_MONO_FONT.into()
}

pub(crate) fn ui_font_features() -> gpui::FontFeatures {
    static FEATURES: OnceLock<gpui::FontFeatures> = OnceLock::new();
    FEATURES
        .get_or_init(|| gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".to_owned(), 1)])))
        .clone()
}

pub trait UiFont: Styled + Sized {
    #[must_use]
    fn ui_font(mut self) -> Self {
        let style = self.text_style();
        style.font_family = Some(ui_font());
        style.font_features = Some(ui_font_features());
        self
    }
}

impl<T: Styled> UiFont for T {}

// --- Interface scale & density ---

static SCALE_PCT: AtomicU32 = AtomicU32::new(100);
static ROOM: AtomicU32 = AtomicU32::new(1);
static SIDEBAR_COLLAPSED: AtomicBool = AtomicBool::new(false);
static SIDEBAR_BASE: AtomicU32 = AtomicU32::new(0);
static IS_DARK: AtomicBool = AtomicBool::new(false);
static DARK_GRAY: AtomicBool = AtomicBool::new(false);
static MICA: AtomicBool = AtomicBool::new(true);
static ACCENT_RGB: AtomicU32 = AtomicU32::new(u32::MAX);
static LOOK: AtomicU32 = AtomicU32::new(0);

pub const SCALES: [u32; 5] = [90, 100, 110, 125, 150];
pub const SIDEBAR_W_BASE: f32 = 248.;
pub const SIDEBAR_MIN: f32 = 188.;
pub const SIDEBAR_MAX: f32 = 380.;

pub fn set_scale(pct: u32) -> bool {
    let pct = pct.clamp(80, 150);
    if SCALE_PCT.swap(pct, Ordering::Relaxed) == pct {
        return false;
    }
    LOOK.fetch_add(1, Ordering::Relaxed);
    true
}

pub fn scale_pct() -> u32 {
    SCALE_PCT.load(Ordering::Relaxed)
}

pub fn scaled_px(base: f32) -> Pixels {
    px(base * scale_pct() as f32 / 100.)
}

macro_rules! scaled {
    ($name:ident, $base:expr) => {
        #[inline]
        pub fn $name() -> Pixels {
            scaled_px($base)
        }
    };
}

scaled!(fs_11, 11.);
scaled!(fs_12, 12.);
scaled!(fs_13, 13.);
scaled!(fs_14, 14.);
scaled!(fs_15, 15.);
scaled!(fs_20, 20.);
scaled!(fs_24, 24.);

scaled!(s_2, 2.);
scaled!(s_4, 4.);
scaled!(s_6, 6.);
scaled!(s_8, 8.);
scaled!(s_12, 12.);
scaled!(s_16, 16.);
scaled!(s_20, 20.);
scaled!(s_24, 24.);
scaled!(s_32, 32.);

scaled!(h_row, 34.);
scaled!(h_row_compact, 24.);
scaled!(h_row_comfortable, 42.);
scaled!(h_ctl, 32.);
scaled!(h_ctl_md, 30.);
scaled!(h_ctl_sm, 26.);
scaled!(h_ctl_xs, 24.);
scaled!(h_bar, 48.);
scaled!(h_tab_bar, 38.);
scaled!(rail_w, 52.);

scaled!(icon_sm, 12.);
scaled!(icon, 16.);
scaled!(icon_lg, 20.);
scaled!(icon_empty, 32.);

scaled!(r_4, 4.);
scaled!(r_8, 8.);
scaled!(r_12, 12.);
pub const R_FULL: Pixels = px(999.);

scaled!(dialog_w, 460.);
scaled!(dialog_w_wide, 560.);

pub fn set_density(density: Density) -> bool {
    let room = match density {
        Density::Compact => 0,
        Density::Standard => 1,
        Density::Comfortable => 2,
    };
    if ROOM.swap(room, Ordering::Relaxed) == room {
        return false;
    }
    LOOK.fetch_add(1, Ordering::Relaxed);
    true
}

fn by_room(compact: f32, standard: f32, comfortable: f32) -> Pixels {
    scaled_px(match ROOM.load(Ordering::Relaxed) {
        0 => compact,
        2 => comfortable,
        _ => standard,
    })
}

pub fn h_row_list() -> Pixels {
    by_room(26., 38., 46.)
}

pub fn h_row_side() -> Pixels {
    by_room(26., 32., 34.)
}

pub fn paper_gap() -> Pixels {
    by_room(2., 4., 8.)
}

pub fn r_paper() -> Pixels {
    by_room(6., 8., 12.)
}

pub fn set_sidebar_collapsed(collapsed: bool) -> bool {
    let changed = SIDEBAR_COLLAPSED.swap(collapsed, Ordering::Relaxed) != collapsed;
    if changed {
        LOOK.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

pub fn sidebar_collapsed() -> bool {
    SIDEBAR_COLLAPSED.load(Ordering::Relaxed)
}

pub fn set_sidebar_base(base: f32) -> bool {
    let bits = if base <= 0. {
        0
    } else {
        base.clamp(SIDEBAR_MIN, SIDEBAR_MAX).to_bits()
    };
    if SIDEBAR_BASE.swap(bits, Ordering::Relaxed) == bits {
        return false;
    }
    LOOK.fetch_add(1, Ordering::Relaxed);
    true
}

pub fn sidebar_width() -> Pixels {
    if sidebar_collapsed() {
        rail_w()
    } else {
        let bits = SIDEBAR_BASE.load(Ordering::Relaxed);
        scaled_px(if bits == 0 {
            SIDEBAR_W_BASE
        } else {
            f32::from_bits(bits)
        })
    }
}

// --- Type roles ---

pub fn type_page_title<E: Styled>(el: E) -> E {
    el.text_size(fs_24())
        .font_weight(FW_STRONG)
        .text_color(text())
}

pub fn type_window_title<E: Styled>(el: E) -> E {
    el.text_size(fs_20())
        .font_weight(FW_STRONG)
        .text_color(text())
}

pub fn type_dialog_title<E: Styled>(el: E) -> E {
    el.text_size(fs_15())
        .font_weight(FW_STRONG)
        .text_color(text())
}

pub fn type_page_section<E: Styled>(el: E) -> E {
    el.text_size(fs_15())
        .font_weight(FW_STRONG)
        .text_color(text())
}

pub fn type_nav_group<E: Styled>(el: E) -> E {
    el.text_size(fs_14())
        .font_weight(FW_STRONG)
        .text_color(text())
}

pub fn type_card_heading<E: Styled>(el: E) -> E {
    el.text_size(fs_13())
        .font_weight(FW_STRONG)
        .text_color(text_muted())
}

pub fn type_panel_label<E: Styled>(el: E) -> E {
    el.text_size(fs_12())
        .font_weight(FW_STRONG)
        .text_color(text_muted())
}

pub fn type_dense<E: Styled>(el: E) -> E {
    el.text_size(fs_13()).text_color(text())
}

pub fn type_caption<E: Styled>(el: E) -> E {
    el.text_size(fs_12()).text_color(text_subtle())
}

pub fn type_detail<E: Styled>(el: E) -> E {
    el.text_size(fs_12()).text_color(text_muted())
}

pub fn type_mono<E: Styled>(el: E) -> E {
    el.font_family(mono_font())
        .text_size(fs_12())
        .text_color(text_muted())
}

// --- Raw layer (Arke LIGHT / DARK / GRAY) ---

pub(crate) struct Palette {
    ground: Rgba,
    surface: Rgba,
    overlay: Rgba,
    ink: Rgba,
    signal: Rgba,
    danger: Rgba,
    danger_surface: Rgba,
    synced: Rgba,
    on_signal: Rgba,
    veil: Rgba,
    a_muted: f32,
    a_subtle: f32,
    a_disabled: f32,
    a_line: f32,
    a_line_strong: f32,
    a_wash: f32,
    a_wash_strong: f32,
    a_signal_wash: f32,
    a_selected: f32,
    a_fill_disabled: f32,
}

const fn hex(v: u32) -> Rgba {
    Rgba {
        r: ((v >> 16) & 0xff) as f32 / 255.,
        g: ((v >> 8) & 0xff) as f32 / 255.,
        b: (v & 0xff) as f32 / 255.,
        a: 1.,
    }
}

const LIGHT: Palette = Palette {
    ground: hex(0xf3f3f3),
    surface: hex(0xfbfbfb),
    overlay: hex(0xffffff),
    ink: hex(0x1b1b1b),
    signal: hex(0xc2410c),
    danger: hex(0xc4314b),
    danger_surface: hex(0xfde7e9),
    synced: hex(0x107c10),
    on_signal: hex(0xffffff),
    veil: hex(0x141414),
    a_muted: 0.78,
    a_subtle: 0.63,
    a_disabled: 0.36,
    a_line: 0.10,
    a_line_strong: 0.22,
    a_wash: 0.045,
    a_wash_strong: 0.08,
    a_signal_wash: 0.12,
    a_selected: 0.12,
    a_fill_disabled: 0.12,
};

const DARK: Palette = Palette {
    ground: hex(0x101012),
    surface: hex(0x18191b),
    overlay: hex(0x222326),
    ink: hex(0xcdd0d5),
    signal: hex(0xfb923c),
    danger: hex(0xf07a8c),
    danger_surface: hex(0x331e20),
    synced: hex(0x6ccb5f),
    on_signal: hex(0x1a0f0a),
    veil: hex(0x000000),
    a_muted: 0.77,
    a_subtle: 0.58,
    a_disabled: 0.34,
    a_line: 0.08,
    a_line_strong: 0.16,
    a_wash: 0.045,
    a_wash_strong: 0.08,
    a_signal_wash: 0.16,
    a_selected: 0.18,
    a_fill_disabled: 0.10,
};

const GRAY: Palette = Palette {
    ground: hex(0x1c1c1c),
    surface: hex(0x272727),
    overlay: hex(0x353535),
    ink: hex(0xf3f3f3),
    danger_surface: hex(0x442726),
    a_muted: 0.70,
    a_subtle: 0.52,
    a_disabled: 0.32,
    a_line: 0.09,
    a_line_strong: 0.20,
    a_wash: 0.05,
    a_wash_strong: 0.09,
    a_signal_wash: 0.15,
    a_selected: 0.20,
    a_fill_disabled: 0.11,
    ..DARK
};

pub const ARKE_ACCENT: u32 = 0x00c2_410c;

pub const ACCENT_PRESETS: [(&str, u32); 10] = [
    ("Arke 橙", ARKE_ACCENT),
    ("微软蓝", 0x0078d4),
    ("靛蓝", 0x5b5fc7),
    ("紫罗兰", 0x8e4ec6),
    ("品红", 0xd6338a),
    ("珊瑚红", 0xd13438),
    ("琥珀", 0xc27c0e),
    ("森绿", 0x2e8b3a),
    ("青碧", 0x0e8a8a),
    ("石墨", 0x69797e),
];

pub fn apply_theme_mode(mode: ThemeMode, system_is_dark: bool) {
    let (dark, gray) = match mode {
        ThemeMode::System => (system_is_dark, false),
        ThemeMode::Light => (false, false),
        ThemeMode::Dark => (true, false),
        ThemeMode::DarkGray => (true, true),
    };
    IS_DARK.store(dark, Ordering::Relaxed);
    DARK_GRAY.store(gray, Ordering::Relaxed);
    LOOK.fetch_add(1, Ordering::Relaxed);
}

pub fn set_accent(rgb: Option<u32>) {
    ACCENT_RGB.store(rgb.unwrap_or(u32::MAX), Ordering::Relaxed);
    LOOK.fetch_add(1, Ordering::Relaxed);
}

pub fn set_mica(on: bool) {
    MICA.store(on, Ordering::Relaxed);
    LOOK.fetch_add(1, Ordering::Relaxed);
}

pub fn mica() -> bool {
    MICA.load(Ordering::Relaxed)
}

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

pub fn look() -> u32 {
    LOOK.load(Ordering::Relaxed)
}

fn p() -> &'static Palette {
    if !is_dark() {
        &LIGHT
    } else if DARK_GRAY.load(Ordering::Relaxed) {
        &GRAY
    } else {
        &DARK
    }
}

fn alpha(mut c: Rgba, a: f32) -> Rgba {
    c.a = a;
    c
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

// --- Semantic color tokens ---

pub fn frame() -> Rgba {
    let pal = p();
    if mica() {
        let a = if is_dark() { 0.72 } else { 0.55 };
        alpha(pal.ground, a)
    } else {
        pal.ground
    }
}

pub fn paper() -> Rgba {
    let pal = p();
    if mica() {
        let a = if is_dark() { 0.88 } else { 0.88 };
        alpha(pal.surface, a)
    } else {
        pal.surface
    }
}

pub fn card() -> Rgba {
    let pal = p();
    if is_dark() {
        mix(pal.surface, pal.overlay, 0.45)
    } else {
        pal.overlay
    }
}

pub fn surface() -> Rgba {
    p().overlay
}

pub fn overlay() -> Rgba {
    p().overlay
}

pub fn veil() -> Rgba {
    alpha(p().veil, if is_dark() { 0.55 } else { 0.28 })
}

pub fn text() -> Rgba {
    p().ink
}

pub fn text_muted() -> Rgba {
    alpha(p().ink, p().a_muted)
}

pub fn text_subtle() -> Rgba {
    alpha(p().ink, p().a_subtle)
}

pub fn text_disabled() -> Rgba {
    alpha(p().ink, p().a_disabled)
}

pub fn line() -> Rgba {
    alpha(p().ink, p().a_line)
}

pub fn line_strong() -> Rgba {
    alpha(p().ink, p().a_line_strong)
}

pub fn wash() -> Rgba {
    alpha(p().ink, p().a_wash)
}

pub fn wash_strong() -> Rgba {
    alpha(p().ink, p().a_wash_strong)
}

pub fn fill_disabled() -> Rgba {
    alpha(p().ink, p().a_fill_disabled)
}

pub fn text_on_disabled() -> Rgba {
    text_disabled()
}

fn luminance(c: Rgba) -> f32 {
    let lin = |v: f32| {
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

fn contrast_ratio(fg: Rgba, bg: Rgba) -> f32 {
    let a = luminance(fg);
    let b = luminance(bg);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn signal() -> Rgba {
    let raw = ACCENT_RGB.load(Ordering::Relaxed);
    if raw == u32::MAX {
        p().signal
    } else {
        let base = hex(raw & 0x00ff_ffff);
        let pal = p();
        let target_contrast = 4.6;
        let mut c = base;
        if is_dark() {
            let mut t = 0.0f32;
            while (contrast_ratio(c, pal.surface) < target_contrast
                || contrast_ratio(c, pal.ground) < target_contrast)
                && t < 0.78
            {
                t += 0.04;
                c = mix(base, hex(0xffffff), t);
            }
        } else {
            let mut t = 0.0f32;
            while (contrast_ratio(c, pal.surface) < target_contrast
                || contrast_ratio(c, pal.ground) < target_contrast)
                && t < 0.78
            {
                t += 0.04;
                c = mix(base, hex(0x000000), t);
            }
        }
        c
    }
}

pub fn on_signal() -> Rgba {
    let s = signal();
    let lum = 0.2126 * s.r + 0.7152 * s.g + 0.0722 * s.b;
    if lum > 0.48 {
        hex(0x161210)
    } else {
        p().on_signal
    }
}

pub fn signal_line() -> Rgba {
    signal()
}

pub fn signal_wash() -> Rgba {
    alpha(signal(), p().a_signal_wash)
}

pub fn list_selection() -> Rgba {
    alpha(signal(), p().a_selected)
}

pub fn accent_hover() -> Rgba {
    let s = signal();
    if is_dark() {
        mix(s, hex(0xffffff), 0.10)
    } else {
        mix(s, hex(0x000000), 0.10)
    }
}

pub fn accent_pressed() -> Rgba {
    let s = signal();
    if is_dark() {
        mix(s, hex(0x000000), 0.14)
    } else {
        mix(s, hex(0x000000), 0.20)
    }
}

pub fn danger() -> Rgba {
    p().danger
}

pub fn danger_surface() -> Rgba {
    p().danger_surface
}

pub fn synced() -> Rgba {
    p().synced
}

pub fn synced_wash() -> Rgba {
    alpha(p().synced, if is_dark() { 0.16 } else { 0.12 })
}

pub fn accent_from_hsla(c: Rgba) -> Hsla {
    c.into()
}
