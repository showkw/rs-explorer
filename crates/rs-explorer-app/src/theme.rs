use gpui::{
    AnyElement, Hsla, IntoElement, ParentElement, SharedString, Styled, WindowAppearance, div,
    hsla, px, rgba,
};
use rs_explorer_core::config::ThemePreference;
use rs_explorer_core::skin::{SkinPalette, ThemeSkin, parse_hex_rgba};

/// Official Windows 11 `Segoe Fluent Icons` Unicode codepoints matching stock File Explorer.
pub mod fluent_icons {
    pub const BACK: &str = "\u{E72B}";
    pub const FORWARD: &str = "\u{E72A}";
    pub const UP: &str = "\u{E74A}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SEARCH: &str = "\u{E721}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const ADD: &str = "\u{E710}";
    pub const ADD_CIRCLE: &str = "\u{ECC8}";
    pub const CLOSE: &str = "\u{E711}";
    pub const PIN: &str = "\u{E718}";
    /// Solid 45-degree filled thumbtack matching Windows 11 Quick Access pinned indicator.
    pub const PIN_SOLID: &str = "\u{E840}";
    pub const SHARE: &str = "\u{E72D}";
    pub const FILTER: &str = "\u{E71C}";
    pub const PREVIEW_PANE: &str = "\u{E89F}";
    pub const VIEW_LIST: &str = "\u{E8FD}";
    pub const VIEW_GRID_XL: &str = "\u{E8A9}";
    pub const VIEW_GRID_LG: &str = "\u{F0E2}";
    pub const VIEW_GRID_MD: &str = "\u{E80A}";
    pub const VIEW_TILES: &str = "\u{ECA5}";
    pub const VIEW_CONTENT: &str = "\u{E8A1}";
    pub const STAR: &str = "\u{E734}";
    pub const STAR_FILL: &str = "\u{E735}";
    pub const PEOPLE: &str = "\u{E716}";
    pub const CHECKMARK: &str = "\u{E73E}";
    pub const CHECKBOX: &str = "\u{E739}";
    pub const CHECKBOX_CHECKED: &str = "\u{E73A}";
    pub const LINK_COPY: &str = "\u{E71B}";
    pub const SORT: &str = "\u{E8CB}";
    pub const OPEN_NEW_TAB: &str = "\u{E8A7}";
    pub const OPEN_NEW_WINDOW: &str = "\u{E8A7}";
    pub const FOLDER_OPEN: &str = "\u{E838}";
    pub const EXTRACT: &str = "\u{E8DE}";
    pub const CHROME_MIN: &str = "\u{E921}";
    pub const CHROME_MAX: &str = "\u{E922}";
    pub const CHROME_RESTORE: &str = "\u{E923}";
    pub const CHROME_CLOSE: &str = "\u{E8BB}";
    pub const CUT: &str = "\u{E8C6}";
    pub const COPY: &str = "\u{E8C8}";
    pub const PASTE: &str = "\u{E77F}";
    pub const RENAME: &str = "\u{E8AC}";
    pub const DELETE: &str = "\u{E74D}";
    pub const PROPERTIES: &str = "\u{E946}";
    pub const TERMINAL: &str = "\u{E756}";
    pub const EYE: &str = "\u{E890}";
    pub const PALETTE: &str = "\u{E790}";
    pub const THEME_LIGHT: &str = "\u{E706}";
    pub const THEME_DARK: &str = "\u{E708}";
    pub const THEME_AUTO: &str = "\u{E793}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const SLIDERS: &str = "\u{E9E9}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const DATABASE: &str = "\u{E74E}";
    pub const RESET: &str = "\u{E777}";
    pub const SHIELD: &str = "\u{E72E}";
    pub const BOOK: &str = "\u{E82D}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const DESKTOP: &str = "\u{E7F4}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const DOCUMENT: &str = "\u{E8A5}";
    pub const PICTURES: &str = "\u{E91B}";
    pub const MUSIC: &str = "\u{EC4F}";
    pub const VIDEOS: &str = "\u{E714}";
    pub const HOME: &str = "\u{E80F}";
    pub const THIS_PC: &str = "\u{E7F8}";
    pub const HARD_DRIVE: &str = "\u{EDA2}";
    pub const USB_DRIVE: &str = "\u{E88E}";
    pub const NETWORK_DRIVE: &str = "\u{E8CE}";
    pub const CLOUD: &str = "\u{E753}";
    pub const CHECK_SOLID: &str = "\u{EC61}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const GLOBE: &str = "\u{E774}";
}

/// Resolved runtime GPU color & metric tokens materialized from a [`ThemeSkin`].
#[derive(Debug, Clone)]
pub struct ExplorerTheme {
    pub skin_id: String,
    pub skin_name: String,
    pub is_dark: bool,
    pub ui_font: SharedString,
    pub icon_font: SharedString,
    pub row_height: f32,
    pub corner_radius: f32,
    pub tab_radius: f32,
    pub window_bg: Hsla,
    pub titlebar_bg: Hsla,
    pub toolbar_bg: Hsla,
    pub commandbar_bg: Hsla,
    pub sidebar_bg: Hsla,
    pub content_bg: Hsla,
    pub surface_bg: Hsla,
    pub tab_active_bg: Hsla,
    pub tab_hover_bg: Hsla,
    pub input_bg: Hsla,
    pub row_hover_bg: Hsla,
    pub row_selected_bg: Hsla,
    pub row_selected_hover_bg: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub folder_tint: Hsla,
    pub danger: Hsla,
    pub drive_track: Hsla,
    pub drive_fill: Hsla,
    pub drive_warn: Hsla,
    pub close_hover_bg: Hsla,
}

impl ExplorerTheme {
    #[must_use]
    pub fn from_skin(skin: &ThemeSkin, pref: ThemePreference, system: WindowAppearance) -> Self {
        let is_dark = match pref {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let p: &SkinPalette = if is_dark { &skin.dark } else { &skin.light };
        let c = |hex: &str, fallback: u32| -> Hsla { rgba(parse_hex_rgba(hex, fallback)).into() };

        Self {
            skin_id: skin.id.clone(),
            skin_name: skin.display_name().to_string(),
            is_dark,
            ui_font: skin.metrics.ui_font.clone().into(),
            icon_font: skin.metrics.icon_font.clone().into(),
            row_height: skin.metrics.row_height.clamp(24.0, 44.0),
            corner_radius: skin.metrics.corner_radius.clamp(0.0, 12.0),
            tab_radius: skin.metrics.tab_radius.clamp(0.0, 12.0),
            window_bg: c(&p.window_bg, 0x1C1C_1CD0),
            titlebar_bg: c(&p.titlebar_bg, 0x1616_16A6),
            toolbar_bg: c(&p.toolbar_bg, 0x2626_26F5),
            commandbar_bg: c(&p.commandbar_bg, 0x2020_20F0),
            sidebar_bg: c(&p.sidebar_bg, 0x1E1E_1ED0),
            content_bg: c(&p.content_bg, 0x1919_19F8),
            surface_bg: c(&p.surface_bg, 0x2B2B_2BF8),
            tab_active_bg: c(&p.tab_active_bg, 0x2626_26FF),
            tab_hover_bg: c(&p.tab_hover_bg, 0xFFFF_FF12),
            input_bg: c(&p.input_bg, 0x2E2E_2EFF),
            row_hover_bg: c(&p.row_hover_bg, 0xFFFF_FF0F),
            row_selected_bg: c(&p.row_selected_bg, 0x4CC2_FF2A),
            row_selected_hover_bg: c(&p.row_selected_hover_bg, 0x4CC2_FF3C),
            border: c(&p.border, 0xFFFF_FF1C),
            border_subtle: c(&p.border_subtle, 0xFFFF_FF0F),
            text_primary: c(&p.text_primary, 0xF3F3_F3FF),
            text_secondary: c(&p.text_secondary, 0xC5C5_C5FF),
            text_muted: c(&p.text_muted, 0x9191_91FF),
            accent: c(&p.accent, 0x60CD_FFFF),
            accent_soft: c(&p.accent_soft, 0x60CD_FF24),
            folder_tint: c(&p.folder_tint, 0xF6C9_4EFF),
            danger: c(&p.danger, 0xFF6B_6BFF),
            drive_track: c(&p.drive_track, 0xFFFF_FF1E),
            drive_fill: c(&p.drive_fill, 0x26A0_DAFF),
            drive_warn: c(&p.drive_warn, 0xE811_23FF),
            close_hover_bg: c(&p.close_hover_bg, 0xC42B_1CFF),
        }
    }

    #[must_use]
    pub fn transparent() -> Hsla {
        hsla(0.0, 0.0, 0.0, 0.0)
    }
}

/// Native Windows 11 WinUI 3 checkbox box visual (unchecked empty square, accent-filled white
/// checkmark when selected, or accent-filled horizontal bar for partial header selection).
pub fn win11_checkbox_box(checked: bool, indeterminate: bool, theme: &ExplorerTheme) -> AnyElement {
    let active = checked || indeterminate;
    let white: Hsla = rgba(0xFFFF_FFFF).into();
    let base = div()
        .w(px(15.0))
        .h(px(15.0))
        .flex_none()
        .rounded(px(3.5))
        .border_1()
        .border_color(if active { theme.accent } else { theme.border })
        .bg(if active { theme.accent } else { theme.input_bg })
        .flex()
        .items_center()
        .justify_center();

    if checked {
        base.font_family(theme.icon_font.clone())
            .text_size(px(9.5))
            .text_color(white)
            .child(fluent_icons::CHECKMARK)
            .into_any_element()
    } else if indeterminate {
        base.child(div().w(px(7.0)).h(px(1.5)).rounded(px(1.0)).bg(white))
            .into_any_element()
    } else {
        base.into_any_element()
    }
}
