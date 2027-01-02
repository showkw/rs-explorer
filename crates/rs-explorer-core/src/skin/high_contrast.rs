//! Windows High-Contrast accessibility mode detection and accessible [`ThemeSkin`] synthesis.
//!
//! Queries `SystemParametersInfoW(SPI_GETHIGHCONTRAST)` and `GetSysColor` to detect when Windows
//! High Contrast / Contrast Themes are enabled and synthesizes an opaque, WCAG-verified
//! [`ThemeSkin`] honoring the active OS system colors with crisp borders and focus rings.

use crate::skin::{BackdropKind, SkinMetrics, SkinPalette, ThemeSkin};

/// Built-in identifier for the dynamically synthesized Windows High Contrast skin.
pub const HIGH_CONTRAST_SKIN_ID: &str = "windows-high-contrast";
/// Canonical author tag for the dynamically synthesized Windows High Contrast skin.
pub const HIGH_CONTRAST_AUTHOR: &str = "Windows System";
/// Canonical untranslated name for dark Windows High Contrast themes (localized via `display_name`).
pub const HIGH_CONTRAST_DARK_NAME: &str = "Windows High Contrast (Dark)";
/// Canonical untranslated name for light Windows High Contrast themes (localized via `display_name`).
pub const HIGH_CONTRAST_LIGHT_NAME: &str = "Windows High Contrast (Light)";

/// Snapshot of Windows system colors (`0x00BBGGRR` Win32 `COLORREF` values from `GetSysColor`)
/// used to synthesize an accessible high-contrast [`ThemeSkin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighContrastColors {
    /// `COLOR_WINDOW`: primary window and file-list background (`COLORREF`).
    pub window: u32,
    /// `COLOR_WINDOWTEXT`: primary foreground text (`COLORREF`).
    pub window_text: u32,
    /// `COLOR_HIGHLIGHT`: selected item / focus accent (`COLORREF`).
    pub highlight: u32,
    /// `COLOR_HIGHLIGHTTEXT`: foreground text on solid highlight (`COLORREF`).
    pub highlight_text: u32,
    /// `COLOR_GRAYTEXT`: disabled / muted text (`COLORREF`).
    pub gray_text: u32,
    /// `COLOR_HOTLIGHT`: hyperlink / active interactive accent (`COLORREF`).
    pub hotlight: u32,
    /// `COLOR_3DFACE`: toolbar / sidebar / button surface face (`COLORREF`).
    pub face: u32,
    /// `COLOR_BTNTEXT`: button text and crisp structural outline (`COLORREF`).
    pub btn_text: u32,
}

/// Encode RGB bytes `(r, g, b)` into a Win32 `COLORREF` (`0x00BBGGRR`).
#[must_use]
pub const fn rgb_to_colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Decode a Win32 `COLORREF` (`0x00BBGGRR`) into RGB bytes `(r, g, b)`.
#[must_use]
pub const fn colorref_to_rgb(colorref: u32) -> (u8, u8, u8) {
    (
        (colorref & 0xFF) as u8,
        ((colorref >> 8) & 0xFF) as u8,
        ((colorref >> 16) & 0xFF) as u8,
    )
}

/// Format RGB bytes as an opaque `#RRGGBBFF` hex color token.
#[must_use]
pub fn rgb_to_hex_rgba(rgb: (u8, u8, u8), alpha: u8) -> String {
    format!("#{:02X}{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2, alpha)
}

/// Compute WCAG 2.1 relative luminance in `[0.0, 1.0]` for an sRGB triple.
#[must_use]
pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    fn channel(v: u8) -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
}

/// Compute WCAG 2.1 contrast ratio in `[1.0, 21.0]` between two sRGB triples.
#[must_use]
pub fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Return `true` when the primary window background in `colors` has dark perceived polarity.
///
/// Uses the WCAG midpoint luminance threshold `sqrt(1.05 * 0.05) - 0.05 ≈ 0.1791`, where
/// contrast against white equals contrast against black.
#[must_use]
pub fn is_dark_high_contrast(colors: &HighContrastColors) -> bool {
    relative_luminance(colorref_to_rgb(colors.window)) < 0.1791
}

/// Detect whether Windows High Contrast accessibility mode is currently enabled.
#[cfg(windows)]
#[must_use]
pub fn is_high_contrast_enabled() -> bool {
    use std::ffi::c_void;
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    /// Win32 `HIGHCONTRASTW` ABI layout matching `winuser.h`.
    #[repr(C)]
    struct HighContrastW {
        cb_size: u32,
        dw_flags: u32,
        lpsz_default_scheme: windows_core::PWSTR,
    }

    const HCF_HIGHCONTRASTON: u32 = 0x0000_0001;

    let mut hc = HighContrastW {
        cb_size: std::mem::size_of::<HighContrastW>() as u32,
        dw_flags: 0,
        lpsz_default_scheme: windows_core::PWSTR::null(),
    };

    // SAFETY: `hc` is a valid stack-allocated `HIGHCONTRASTW` with `cb_size` set to
    // `size_of::<HighContrastW>()` as required by `SPI_GETHIGHCONTRAST`. The OS writes
    // `dw_flags`; we never free or dereference `lpsz_default_scheme`.
    let res = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cb_size,
            Some((&mut hc as *mut HighContrastW).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    res.is_ok() && (hc.dw_flags & HCF_HIGHCONTRASTON) != 0
}

/// Non-Windows stub: always returns `false`.
#[cfg(not(windows))]
#[must_use]
pub fn is_high_contrast_enabled() -> bool {
    false
}

/// Read the current Windows system colors via `GetSysColor`.
#[cfg(windows)]
#[must_use]
pub fn read_system_high_contrast_colors() -> HighContrastColors {
    use windows::Win32::Graphics::Gdi::{
        COLOR_3DFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT,
        COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };

    // SAFETY: `GetSysColor` is a read-only Win32 query taking valid predefined `SYS_COLOR_INDEX`
    // constants and returning `0x00BBGGRR` `COLORREF` values.
    unsafe {
        HighContrastColors {
            window: GetSysColor(COLOR_WINDOW),
            window_text: GetSysColor(COLOR_WINDOWTEXT),
            highlight: GetSysColor(COLOR_HIGHLIGHT),
            highlight_text: GetSysColor(COLOR_HIGHLIGHTTEXT),
            gray_text: GetSysColor(COLOR_GRAYTEXT),
            hotlight: GetSysColor(COLOR_HOTLIGHT),
            face: GetSysColor(COLOR_3DFACE),
            btn_text: GetSysColor(COLOR_BTNTEXT),
        }
    }
}

/// Return a synthesized high-contrast [`ThemeSkin`] if Windows High Contrast mode is active,
/// or `None` when standard theming is active.
#[cfg(windows)]
#[must_use]
pub fn system_high_contrast_skin() -> Option<ThemeSkin> {
    if !is_high_contrast_enabled() {
        return None;
    }
    Some(build_high_contrast_skin_from_colors(
        read_system_high_contrast_colors(),
    ))
}

/// Non-Windows stub: always returns `None`.
#[cfg(not(windows))]
#[must_use]
pub fn system_high_contrast_skin() -> Option<ThemeSkin> {
    None
}

/// Return the dark/light polarity (`Some(true)` for dark, `Some(false)` for light) of the
/// active Windows High Contrast theme, or `None` when High Contrast is disabled.
#[cfg(windows)]
#[must_use]
pub fn system_high_contrast_is_dark() -> Option<bool> {
    if !is_high_contrast_enabled() {
        return None;
    }
    let colors = read_system_high_contrast_colors();
    Some(is_dark_high_contrast(&colors))
}

/// Non-Windows stub: always returns `None`.
#[cfg(not(windows))]
#[must_use]
pub fn system_high_contrast_is_dark() -> Option<bool> {
    None
}

/// Alpha-blend `fg` over opaque `bg` with weight `t` in `[0.0, 1.0]`.
fn blend_rgb(fg: (u8, u8, u8), bg: (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| -> u8 {
        ((f64::from(a) * t) + (f64::from(b) * (1.0 - t)))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2))
}

/// Pick the first candidate achieving at least `min_ratio` contrast against `bg`, or fall back.
fn pick_contrasting(
    candidates: &[(u8, u8, u8)],
    bg: (u8, u8, u8),
    min_ratio: f64,
    fallback: (u8, u8, u8),
) -> (u8, u8, u8) {
    for &cand in candidates {
        if contrast_ratio(cand, bg) >= min_ratio {
            return cand;
        }
    }
    fallback
}

/// Synthesize an opaque tinted surface over `bg` using `tint` that preserves at least `min_text_ratio`
/// contrast against `text` (and `min_accent_ratio` against `accent`), preventing unreadable
/// selection/hover rows when text color remains `text_primary`.
fn safe_tinted_surface(
    tint: (u8, u8, u8),
    bg: (u8, u8, u8),
    text: (u8, u8, u8),
    accent: (u8, u8, u8),
    preferred_t: f64,
    min_text_ratio: f64,
    min_accent_ratio: f64,
) -> (u8, u8, u8) {
    let mut t = preferred_t.clamp(0.08, 1.0);
    while t >= 0.08 {
        let candidate = blend_rgb(tint, bg, t);
        if contrast_ratio(candidate, text) >= min_text_ratio
            && contrast_ratio(candidate, accent) >= min_accent_ratio
        {
            return candidate;
        }
        t -= 0.04;
    }
    // Last-resort guaranteed contrast shift away from `bg` toward `text` by 14%.
    blend_rgb(text, bg, 0.14)
}

/// Pure, deterministic builder synthesizing an accessible [`ThemeSkin`] from Windows system
/// [`HighContrastColors`].
///
/// Sets [`BackdropKind::Opaque`] so translucency never muddies high-contrast edges, computes
/// perceived luminance for accurate dark/light polarity, and guarantees crisp border, focus-ring,
/// and selection contrast across both dark (e.g. High Contrast Black / Aquatic) and light
/// (e.g. High Contrast White / Desert) schemes.
#[must_use]
pub fn build_high_contrast_skin_from_colors(colors: HighContrastColors) -> ThemeSkin {
    let window = colorref_to_rgb(colors.window);
    let raw_text = colorref_to_rgb(colors.window_text);
    let raw_highlight = colorref_to_rgb(colors.highlight);
    let raw_gray = colorref_to_rgb(colors.gray_text);
    let raw_hotlight = colorref_to_rgb(colors.hotlight);
    let raw_face = colorref_to_rgb(colors.face);
    let raw_btn_text = colorref_to_rgb(colors.btn_text);

    let is_dark = is_dark_high_contrast(&colors);
    let extreme_fg = if is_dark {
        (0xFF, 0xFF, 0xFF)
    } else {
        (0x00, 0x00, 0x00)
    };

    // Guarantee primary foreground text has WCAG AAA (>= 7:1) contrast against window background.
    let text_primary = pick_contrasting(&[raw_text, raw_btn_text], window, 7.0, extreme_fg);

    // Chrome surface (`COLOR_3DFACE`) is honored when it preserves >= 4.5:1 contrast with text.
    let surface = if contrast_ratio(raw_face, text_primary) >= 4.5 {
        raw_face
    } else {
        window
    };

    // Crisp structural border: full opacity, guaranteed >= 4.5:1 against both window and surface.
    let border = [raw_btn_text, text_primary, raw_highlight]
        .into_iter()
        .find(|&c| contrast_ratio(c, window) >= 4.5 && contrast_ratio(c, surface) >= 4.5)
        .unwrap_or(extreme_fg);
    let border_subtle = pick_contrasting(&[raw_gray, border], window, 3.0, border);

    let text_secondary = pick_contrasting(&[raw_btn_text, text_primary], window, 4.5, text_primary);
    let text_muted = pick_contrasting(
        &[raw_gray, text_secondary, text_primary],
        window,
        3.0,
        text_secondary,
    );

    // Interactive accent & focus ring: honor `COLOR_HIGHLIGHT`, falling back to `COLOR_HOTLIGHT`.
    let accent = pick_contrasting(
        &[raw_highlight, raw_hotlight, text_primary],
        window,
        3.0,
        text_primary,
    );

    // Folder tint honors `COLOR_HOTLIGHT` (e.g. vivid yellow in HC Black, deep blue in HC White).
    let folder_tint = pick_contrasting(&[raw_hotlight, accent, text_primary], window, 3.0, accent);

    // Selection and hover surfaces stay opaque and guarantee readable contrast for both
    // `text_primary` (>= 7:1 where feasible, >= 4.5:1 minimum) and `accent` badges (>= 3:1).
    let row_selected = safe_tinted_surface(accent, window, text_primary, accent, 0.28, 7.0, 3.0);
    let row_selected_hover =
        safe_tinted_surface(accent, window, text_primary, accent, 0.36, 4.5, 3.0);
    let hover_tint = if contrast_ratio(raw_hotlight, window) >= 3.0 {
        raw_hotlight
    } else {
        accent
    };
    let row_hover = safe_tinted_surface(hover_tint, window, text_primary, accent, 0.18, 7.0, 3.0);

    let drive_track = blend_rgb(border, window, 0.25);
    let preferred_danger = if is_dark {
        (0xFF, 0x6B, 0x6B)
    } else {
        (0xB0, 0x00, 0x20)
    };
    let danger = pick_contrasting(&[preferred_danger, text_primary], window, 4.5, extreme_fg);
    let close_hover = (0xC4, 0x2B, 0x1C);

    let hex = |rgb: (u8, u8, u8)| rgb_to_hex_rgba(rgb, 0xFF);

    let palette = SkinPalette {
        window_bg: hex(window),
        titlebar_bg: hex(surface),
        toolbar_bg: hex(surface),
        commandbar_bg: hex(surface),
        sidebar_bg: hex(surface),
        content_bg: hex(window),
        tab_active_bg: hex(window),
        tab_hover_bg: hex(row_hover),
        surface_bg: hex(surface),
        input_bg: hex(window),
        row_hover_bg: hex(row_hover),
        row_selected_bg: hex(row_selected),
        row_selected_hover_bg: hex(row_selected_hover),
        border: hex(border),
        border_subtle: hex(border_subtle),
        text_primary: hex(text_primary),
        text_secondary: hex(text_secondary),
        text_muted: hex(text_muted),
        accent: hex(accent),
        // Full-opacity focus ring so focused rows & active chips remain unmistakably outlined.
        accent_soft: hex(accent),
        folder_tint: hex(folder_tint),
        danger: hex(danger),
        drive_track: hex(drive_track),
        drive_fill: hex(accent),
        drive_warn: hex(danger),
        close_hover_bg: hex(close_hover),
    };

    ThemeSkin {
        id: HIGH_CONTRAST_SKIN_ID.to_string(),
        name: if is_dark {
            HIGH_CONTRAST_DARK_NAME.to_string()
        } else {
            HIGH_CONTRAST_LIGHT_NAME.to_string()
        },
        author: HIGH_CONTRAST_AUTHOR.to_string(),
        version: "1.0.0".to_string(),
        backdrop: BackdropKind::Opaque,
        metrics: SkinMetrics::default(),
        // Populate both `light` and `dark` with the active OS high-contrast palette so user
        // light/dark preference can never override an active Windows High Contrast theme.
        light: palette.clone(),
        dark: palette,
    }
}

#[cfg(test)]
#[path = "high_contrast_tests.rs"]
mod tests;
