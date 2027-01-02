use super::*;
use crate::skin::parse_hex_rgba;

fn packed_to_rgb(rgba: u32) -> (u8, u8, u8) {
    (
        ((rgba >> 24) & 0xFF) as u8,
        ((rgba >> 16) & 0xFF) as u8,
        ((rgba >> 8) & 0xFF) as u8,
    )
}

fn hc_black_colors() -> HighContrastColors {
    // Classic Windows High Contrast Black (`#000000` bg, `#FFFFFF` text, `#1AEBFF` highlight).
    HighContrastColors {
        window: rgb_to_colorref(0x00, 0x00, 0x00),
        window_text: rgb_to_colorref(0xFF, 0xFF, 0xFF),
        highlight: rgb_to_colorref(0x1A, 0xEB, 0xFF),
        highlight_text: rgb_to_colorref(0x00, 0x00, 0x00),
        gray_text: rgb_to_colorref(0x3F, 0xF2, 0x3F),
        hotlight: rgb_to_colorref(0xFF, 0xFF, 0x00),
        face: rgb_to_colorref(0x00, 0x00, 0x00),
        btn_text: rgb_to_colorref(0xFF, 0xFF, 0xFF),
    }
}

fn hc_white_colors() -> HighContrastColors {
    // Classic Windows High Contrast White (`#FFFFFF` bg, `#000000` text, `#37006E` highlight).
    HighContrastColors {
        window: rgb_to_colorref(0xFF, 0xFF, 0xFF),
        window_text: rgb_to_colorref(0x00, 0x00, 0x00),
        highlight: rgb_to_colorref(0x37, 0x00, 0x6E),
        highlight_text: rgb_to_colorref(0xFF, 0xFF, 0xFF),
        gray_text: rgb_to_colorref(0x60, 0x00, 0x00),
        hotlight: rgb_to_colorref(0x00, 0x00, 0x9F),
        face: rgb_to_colorref(0xFF, 0xFF, 0xFF),
        btn_text: rgb_to_colorref(0x00, 0x00, 0x00),
    }
}

#[test]
fn colorref_bgr_conversion_round_trips() {
    let bgr = rgb_to_colorref(0x1A, 0xEB, 0xFF);
    assert_eq!(bgr, 0x00FF_EB1A);
    assert_eq!(colorref_to_rgb(bgr), (0x1A, 0xEB, 0xFF));
}

#[test]
fn builds_high_contrast_black_skin_with_opaque_backdrop_and_crisp_contrast() {
    let colors = hc_black_colors();
    assert!(is_dark_high_contrast(&colors));

    let skin = build_high_contrast_skin_from_colors(colors);
    assert_eq!(skin.id, HIGH_CONTRAST_SKIN_ID);
    assert_eq!(skin.backdrop, BackdropKind::Opaque);
    assert_eq!(skin.light, skin.dark);

    let p = &skin.dark;
    assert_eq!(p.window_bg, "#000000FF");
    assert_eq!(p.content_bg, "#000000FF");
    assert_eq!(p.text_primary, "#FFFFFFFF");
    assert_eq!(p.accent, "#1AEBFFFF");
    assert_eq!(p.accent_soft, "#1AEBFFFF");
    assert_eq!(p.border, "#FFFFFFFF");
    assert_eq!(p.text_muted, "#3FF23FFF");
    assert_eq!(p.folder_tint, "#FFFF00FF");

    // Verify selected and hover rows preserve high contrast for primary text & accent.
    let text_rgb = packed_to_rgb(parse_hex_rgba(&p.text_primary, 0));
    let bg_rgb = packed_to_rgb(parse_hex_rgba(&p.window_bg, 0));
    let border_rgb = packed_to_rgb(parse_hex_rgba(&p.border, 0));
    let accent_rgb = packed_to_rgb(parse_hex_rgba(&p.accent, 0));
    let sel_rgb = packed_to_rgb(parse_hex_rgba(&p.row_selected_bg, 0));
    let hover_rgb = packed_to_rgb(parse_hex_rgba(&p.row_hover_bg, 0));

    assert!(contrast_ratio(text_rgb, bg_rgb) >= 20.0);
    assert!(contrast_ratio(border_rgb, bg_rgb) >= 7.0);
    assert!(contrast_ratio(accent_rgb, bg_rgb) >= 7.0);
    assert!(contrast_ratio(text_rgb, sel_rgb) >= 7.0);
    assert!(contrast_ratio(accent_rgb, sel_rgb) >= 3.0);
    assert!(contrast_ratio(text_rgb, hover_rgb) >= 7.0);
    assert_ne!(sel_rgb, bg_rgb);
    assert_ne!(hover_rgb, bg_rgb);
}

#[test]
fn builds_high_contrast_white_skin_with_light_polarity_and_crisp_contrast() {
    let colors = hc_white_colors();
    assert!(!is_dark_high_contrast(&colors));

    let skin = build_high_contrast_skin_from_colors(colors);
    assert_eq!(skin.id, HIGH_CONTRAST_SKIN_ID);
    assert_eq!(skin.backdrop, BackdropKind::Opaque);
    assert_eq!(skin.light, skin.dark);

    let p = &skin.light;
    assert_eq!(p.window_bg, "#FFFFFFFF");
    assert_eq!(p.content_bg, "#FFFFFFFF");
    assert_eq!(p.text_primary, "#000000FF");
    assert_eq!(p.accent, "#37006EFF");
    assert_eq!(p.accent_soft, "#37006EFF");
    assert_eq!(p.border, "#000000FF");
    assert_eq!(p.text_muted, "#600000FF");
    assert_eq!(p.folder_tint, "#00009FFF");

    let text_rgb = packed_to_rgb(parse_hex_rgba(&p.text_primary, 0));
    let bg_rgb = packed_to_rgb(parse_hex_rgba(&p.window_bg, 0));
    let accent_rgb = packed_to_rgb(parse_hex_rgba(&p.accent, 0));
    let sel_rgb = packed_to_rgb(parse_hex_rgba(&p.row_selected_bg, 0));

    assert!(contrast_ratio(text_rgb, bg_rgb) >= 20.0);
    assert!(contrast_ratio(accent_rgb, bg_rgb) >= 7.0);
    assert!(contrast_ratio(text_rgb, sel_rgb) >= 7.0);
    assert!(contrast_ratio(accent_rgb, sel_rgb) >= 3.0);
    assert_ne!(sel_rgb, bg_rgb);
}

#[test]
fn classifies_win11_aquatic_and_desert_polarity_accurately() {
    let aquatic = HighContrastColors {
        window: rgb_to_colorref(0x20, 0x20, 0x20),
        window_text: rgb_to_colorref(0xFF, 0xFF, 0xFF),
        highlight: rgb_to_colorref(0x8E, 0xE3, 0xF0),
        highlight_text: rgb_to_colorref(0x26, 0x3B, 0x50),
        gray_text: rgb_to_colorref(0xA6, 0xA6, 0xA6),
        hotlight: rgb_to_colorref(0x75, 0xE9, 0xFC),
        face: rgb_to_colorref(0x20, 0x20, 0x20),
        btn_text: rgb_to_colorref(0xFF, 0xFF, 0xFF),
    };
    assert!(is_dark_high_contrast(&aquatic));
    assert!(
        build_high_contrast_skin_from_colors(aquatic)
            .name
            .contains("Dark")
    );

    let desert = HighContrastColors {
        window: rgb_to_colorref(0xFF, 0xFA, 0xEF),
        window_text: rgb_to_colorref(0x3D, 0x3D, 0x3D),
        highlight: rgb_to_colorref(0x90, 0x39, 0x09),
        highlight_text: rgb_to_colorref(0xFF, 0xF5, 0xE3),
        gray_text: rgb_to_colorref(0x67, 0x67, 0x67),
        hotlight: rgb_to_colorref(0x1C, 0x5E, 0x75),
        face: rgb_to_colorref(0xFF, 0xFA, 0xEF),
        btn_text: rgb_to_colorref(0x20, 0x20, 0x20),
    };
    assert!(!is_dark_high_contrast(&desert));
    assert!(
        build_high_contrast_skin_from_colors(desert)
            .name
            .contains("Light")
    );
}

#[test]
fn degenerate_low_contrast_inputs_still_produce_readable_borders_and_text() {
    let broken = HighContrastColors {
        window: rgb_to_colorref(0x10, 0x10, 0x10),
        window_text: rgb_to_colorref(0x12, 0x12, 0x12),
        highlight: rgb_to_colorref(0x15, 0x15, 0x15),
        highlight_text: rgb_to_colorref(0x10, 0x10, 0x10),
        gray_text: rgb_to_colorref(0x14, 0x14, 0x14),
        hotlight: rgb_to_colorref(0x16, 0x16, 0x16),
        face: rgb_to_colorref(0x11, 0x11, 0x11),
        btn_text: rgb_to_colorref(0x13, 0x13, 0x13),
    };
    let skin = build_high_contrast_skin_from_colors(broken);
    let bg = packed_to_rgb(parse_hex_rgba(&skin.dark.window_bg, 0));
    let fg = packed_to_rgb(parse_hex_rgba(&skin.dark.text_primary, 0));
    let border = packed_to_rgb(parse_hex_rgba(&skin.dark.border, 0));
    let accent = packed_to_rgb(parse_hex_rgba(&skin.dark.accent, 0));
    assert!(contrast_ratio(fg, bg) >= 15.0);
    assert!(contrast_ratio(border, bg) >= 15.0);
    assert!(contrast_ratio(accent, bg) >= 15.0);
}

#[test]
fn live_system_detection_is_internally_consistent() {
    let enabled = is_high_contrast_enabled();
    let skin = system_high_contrast_skin();
    assert_eq!(enabled, skin.is_some());
    if let Some(s) = skin {
        assert_eq!(s.backdrop, BackdropKind::Opaque);
        assert_eq!(s.id, HIGH_CONTRAST_SKIN_ID);
    }
}
