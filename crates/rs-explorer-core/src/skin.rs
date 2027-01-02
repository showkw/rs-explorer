pub mod high_contrast;

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Built-in default skin id matching native Windows 11 23H2 File Explorer.
pub const DEFAULT_SKIN_ID: &str = "windows11-native";
/// Built-in opaque skin id optimized for remote desktop / crisp contrast.
pub const CRISP_SKIN_ID: &str = "windows-crisp";
/// Built-in deep-ocean blue accent skin id.
pub const OCEAN_SKIN_ID: &str = "fluent-ocean";
/// Canonical author tag for built-in skins shipped with `rs-explorer`.
pub const BUILTIN_SKIN_AUTHOR: &str = "rs-explorer";

/// Window backdrop preference controllable per skin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackdropKind {
    #[default]
    MicaAlt,
    Mica,
    Opaque,
}

/// Hex RGBA palette (e.g. `#191919F2` or `#FFFFFF`) for one color mode of a skin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkinPalette {
    pub window_bg: String,
    pub titlebar_bg: String,
    pub toolbar_bg: String,
    pub commandbar_bg: String,
    pub sidebar_bg: String,
    pub content_bg: String,
    pub tab_active_bg: String,
    pub tab_hover_bg: String,
    pub surface_bg: String,
    pub input_bg: String,
    pub row_hover_bg: String,
    pub row_selected_bg: String,
    pub row_selected_hover_bg: String,
    pub border: String,
    pub border_subtle: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub text_muted: String,
    pub accent: String,
    pub accent_soft: String,
    pub folder_tint: String,
    pub danger: String,
    pub drive_track: String,
    pub drive_fill: String,
    pub drive_warn: String,
    pub close_hover_bg: String,
}

/// Geometry & typography tokens customizable by external skins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinMetrics {
    pub ui_font: String,
    pub icon_font: String,
    pub row_height: f32,
    pub corner_radius: f32,
    pub tab_radius: f32,
}

impl Default for SkinMetrics {
    fn default() -> Self {
        Self {
            ui_font: crate::i18n::system_locale().default_ui_font().to_string(),
            icon_font: "Segoe Fluent Icons".to_string(),
            row_height: 28.0,
            corner_radius: 6.0,
            tab_radius: 8.0,
        }
    }
}

/// Complete replaceable theme skin definition loadable from JSON files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeSkin {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    #[serde(default)]
    pub backdrop: BackdropKind,
    #[serde(default)]
    pub metrics: SkinMetrics,
    pub light: SkinPalette,
    pub dark: SkinPalette,
}

impl ThemeSkin {
    /// Localized display name for built-in skins across all 7 UI languages, while preserving
    /// any user-authored or renamed custom JSON skin name verbatim.
    #[must_use]
    pub fn display_name_for(&self, strings: &crate::i18n::UiStrings) -> &str {
        if self.author == BUILTIN_SKIN_AUTHOR {
            match (self.id.as_str(), self.name.as_str()) {
                (DEFAULT_SKIN_ID, "Windows 11 Native" | "Windows 11 原生") => {
                    return strings.skin_win11_native;
                }
                (CRISP_SKIN_ID, "Crisp Solid (RDP)" | "清爽纯色 (远程优化)") => {
                    return strings.skin_crisp_opaque;
                }
                (OCEAN_SKIN_ID, "Fluent Ocean" | "深海晴空") => {
                    return strings.skin_fluent_ocean;
                }
                _ => {}
            }
        } else if self.author == high_contrast::HIGH_CONTRAST_AUTHOR
            && self.id == high_contrast::HIGH_CONTRAST_SKIN_ID
        {
            match self.name.as_str() {
                high_contrast::HIGH_CONTRAST_DARK_NAME => return strings.skin_high_contrast_dark,
                high_contrast::HIGH_CONTRAST_LIGHT_NAME => return strings.skin_high_contrast_light,
                _ => {}
            }
        }
        &self.name
    }

    /// Localized display name resolved for the currently active UI language.
    #[must_use]
    pub fn display_name(&self) -> &str {
        self.display_name_for(crate::i18n::current_strings())
    }
}

/// Parse `#RRGGBB` or `#RRGGBBAA` into packed `0xRRGGBBAA` u32.
#[must_use]
pub fn parse_hex_rgba(hex: &str, fallback: u32) -> u32 {
    let clean = hex.trim().trim_start_matches('#');
    match clean.len() {
        6 => u32::from_str_radix(clean, 16)
            .map(|rgb| (rgb << 8) | 0xFF)
            .unwrap_or(fallback),
        8 => u32::from_str_radix(clean, 16).unwrap_or(fallback),
        _ => fallback,
    }
}

/// Directory storing user-installed skins: `%APPDATA%\rs-explorer\themes`.
#[must_use]
pub fn default_themes_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("rs-explorer").join("themes");
    }
    std::env::temp_dir().join("rs-explorer").join("themes")
}

/// Built-in skins shipped out of the box, with faithful Windows 11 native first.
#[must_use]
pub fn builtin_skins() -> Vec<ThemeSkin> {
    vec![
        windows11_native_skin(),
        windows_crisp_opaque_skin(),
        fluent_ocean_skin(),
    ]
}

/// Discover built-in skins plus any valid `*.json` skins placed in `themes_dir`.
/// Custom skins with the same `id` override built-in ones, allowing full customization.
#[must_use]
pub fn load_all_skins(themes_dir: &Path) -> Vec<ThemeSkin> {
    let mut skins = builtin_skins();

    if let Ok(rd) = fs::read_dir(themes_dir) {
        let mut custom_paths: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                    && !p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().ends_with(".example.json"))
            })
            .collect();
        custom_paths.sort();

        for path in custom_paths {
            match fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<ThemeSkin>(&b).ok())
            {
                Some(custom) => {
                    if let Some(slot) = skins.iter_mut().find(|s| s.id == custom.id) {
                        *slot = custom;
                    } else {
                        skins.push(custom);
                    }
                }
                None => {
                    log::warn!("跳过无法解析的皮肤文件: {}", path.display());
                }
            }
        }
    }

    skins
}

/// Ensure `%APPDATA%\rs-explorer\themes` exists and carries an up-to-date example skin template.
pub fn ensure_theme_template(themes_dir: &Path) {
    if fs::create_dir_all(themes_dir).is_err() {
        return;
    }
    let example = themes_dir.join("windows11-native.example.json");
    if !example.exists()
        && let Ok(bytes) = serde_json::to_vec_pretty(&windows11_native_skin())
    {
        let _ = fs::write(example, bytes);
    }
}

#[must_use]
pub fn windows11_native_skin() -> ThemeSkin {
    ThemeSkin {
        id: DEFAULT_SKIN_ID.to_string(),
        name: "Windows 11 Native".to_string(),
        author: BUILTIN_SKIN_AUTHOR.to_string(),
        version: "1.0.0".to_string(),
        backdrop: BackdropKind::MicaAlt,
        metrics: SkinMetrics::default(),
        light: SkinPalette {
            window_bg: "#E8EDF4D4".into(),
            titlebar_bg: "#E8EDF4A6".into(),
            toolbar_bg: "#F7F8FAFC".into(),
            commandbar_bg: "#F9FAFBFC".into(),
            sidebar_bg: "#F3F5F8E8".into(),
            content_bg: "#FFFFFFFF".into(),
            tab_active_bg: "#F7F8FAFF".into(),
            tab_hover_bg: "#0000000B".into(),
            surface_bg: "#FCFCFCFF".into(),
            input_bg: "#FFFFFFFF".into(),
            row_hover_bg: "#00000008".into(),
            row_selected_bg: "#CCE8FF88".into(),
            row_selected_hover_bg: "#B8DFFFAA".into(),
            border: "#E2E6ECFF".into(),
            border_subtle: "#EAECEFDF".into(),
            text_primary: "#1A1A1AFF".into(),
            text_secondary: "#5C5C5CFF".into(),
            text_muted: "#767676FF".into(),
            accent: "#0067C0FF".into(),
            accent_soft: "#0067C024".into(),
            folder_tint: "#E3A81BFF".into(),
            danger: "#C42B1CFF".into(),
            drive_track: "#E5E7EBFF".into(),
            drive_fill: "#26A0DAFF".into(),
            drive_warn: "#DA2626FF".into(),
            close_hover_bg: "#C42B1CFF".into(),
        },
        dark: SkinPalette {
            window_bg: "#1C1C1CD0".into(),
            titlebar_bg: "#161616A6".into(),
            toolbar_bg: "#262626F5".into(),
            commandbar_bg: "#202020F0".into(),
            sidebar_bg: "#1E1E1ED0".into(),
            content_bg: "#191919F8".into(),
            tab_active_bg: "#262626FF".into(),
            tab_hover_bg: "#FFFFFF12".into(),
            surface_bg: "#2B2B2BF2".into(),
            input_bg: "#2E2E2EFF".into(),
            row_hover_bg: "#FFFFFF0F".into(),
            row_selected_bg: "#4CC2FF2A".into(),
            row_selected_hover_bg: "#4CC2FF3C".into(),
            border: "#FFFFFF1C".into(),
            border_subtle: "#FFFFFF0F".into(),
            text_primary: "#F3F3F3FF".into(),
            text_secondary: "#C5C5C5FF".into(),
            text_muted: "#919191FF".into(),
            accent: "#60CDFFFF".into(),
            accent_soft: "#60CDFF24".into(),
            folder_tint: "#F6C94EFF".into(),
            danger: "#FF6B6BFF".into(),
            drive_track: "#FFFFFF1E".into(),
            drive_fill: "#26A0DAFF".into(),
            drive_warn: "#E81123FF".into(),
            close_hover_bg: "#C42B1CFF".into(),
        },
    }
}

fn windows_crisp_opaque_skin() -> ThemeSkin {
    let mut skin = windows11_native_skin();
    skin.id = CRISP_SKIN_ID.to_string();
    skin.name = "Crisp Solid (RDP)".to_string();
    skin.backdrop = BackdropKind::Opaque;
    skin.light.window_bg = "#F3F3F3FF".into();
    skin.light.titlebar_bg = "#E7EAEEFF".into();
    skin.light.sidebar_bg = "#F7F8FAFF".into();
    skin.dark.window_bg = "#191919FF".into();
    skin.dark.titlebar_bg = "#141414FF".into();
    skin.dark.sidebar_bg = "#1E1E1EFF".into();
    skin
}

fn fluent_ocean_skin() -> ThemeSkin {
    let mut skin = windows11_native_skin();
    skin.id = OCEAN_SKIN_ID.to_string();
    skin.name = "Fluent Ocean".to_string();
    skin.light.accent = "#0F6CBDFF".into();
    skin.light.row_selected_bg = "#CBE6FFBA".into();
    skin.dark.window_bg = "#0F1722DC".into();
    skin.dark.titlebar_bg = "#0B121BB8".into();
    skin.dark.toolbar_bg = "#15202FF6".into();
    skin.dark.commandbar_bg = "#121C29F2".into();
    skin.dark.sidebar_bg = "#101925DA".into();
    skin.dark.content_bg = "#0E1621FA".into();
    skin.dark.tab_active_bg = "#15202FFF".into();
    skin.dark.accent = "#38BDF8FF".into();
    skin.dark.row_selected_bg = "#38BDF82C".into();
    skin
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn hex_parser_handles_rgb_and_rgba() {
        assert_eq!(parse_hex_rgba("#0067C0", 0), 0x0067_C0FF);
        assert_eq!(parse_hex_rgba("#191919F2", 0), 0x1919_19F2);
        assert_eq!(parse_hex_rgba("invalid", 0x1234_5678), 0x1234_5678);
    }

    #[test]
    fn loads_external_skin_and_overrides_matching_id() {
        let dir = tempdir().expect("tempdir");
        ensure_theme_template(dir.path());
        assert!(dir.path().join("windows11-native.example.json").exists());

        let mut custom = windows11_native_skin();
        custom.id = "community-nord".to_string();
        custom.name = "Nord 社区皮肤".to_string();
        fs::write(
            dir.path().join("nord.json"),
            serde_json::to_vec_pretty(&custom).expect("serialize"),
        )
        .expect("write");

        let all = load_all_skins(dir.path());
        assert!(all.iter().any(|s| s.id == DEFAULT_SKIN_ID));
        assert!(
            all.iter()
                .any(|s| s.id == "community-nord" && s.name == "Nord 社区皮肤")
        );
    }

    #[test]
    fn builtin_skins_localize_across_all_seven_languages_while_preserving_custom_names() {
        use crate::i18n::{UiLocale, strings_for};

        let builtins = builtin_skins();
        assert_eq!(builtins.len(), 3);

        let mut hc_dark = windows11_native_skin();
        hc_dark.id = high_contrast::HIGH_CONTRAST_SKIN_ID.to_string();
        hc_dark.author = high_contrast::HIGH_CONTRAST_AUTHOR.to_string();
        hc_dark.name = high_contrast::HIGH_CONTRAST_DARK_NAME.to_string();

        let mut hc_light = hc_dark.clone();
        hc_light.name = high_contrast::HIGH_CONTRAST_LIGHT_NAME.to_string();

        let en = strings_for(UiLocale::EnUs);
        assert_eq!(builtins[0].display_name_for(en), "Windows 11 Native");
        assert_eq!(builtins[1].display_name_for(en), "Crisp Solid (RDP)");
        assert_eq!(builtins[2].display_name_for(en), "Fluent Ocean");
        assert_eq!(hc_dark.display_name_for(en), "Windows High Contrast (Dark)");
        assert_eq!(
            hc_light.display_name_for(en),
            "Windows High Contrast (Light)"
        );

        let zh = strings_for(UiLocale::ZhCn);
        assert_eq!(builtins[0].display_name_for(zh), "Windows 11 原生");
        assert_eq!(builtins[1].display_name_for(zh), "清爽纯色 (远程优化)");
        assert_eq!(builtins[2].display_name_for(zh), "深海晴空");
        assert_eq!(hc_dark.display_name_for(zh), "Windows 高对比度 (深色)");
        assert_eq!(hc_light.display_name_for(zh), "Windows 高对比度 (浅色)");

        // All 7 locales must return non-empty names and non-CJK locales must never leak Han chars.
        for locale in UiLocale::ALL {
            let s = strings_for(locale);
            for sk in builtins
                .iter()
                .chain(std::iter::once(&hc_dark))
                .chain(std::iter::once(&hc_light))
            {
                let label = sk.display_name_for(s);
                assert!(!label.trim().is_empty(), "empty skin label in {locale:?}");
                if matches!(locale, UiLocale::EnUs | UiLocale::DeDe | UiLocale::RuRu) {
                    assert!(
                        !label
                            .chars()
                            .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
                        "CJK leaked into {locale:?} skin label: {label}"
                    );
                }
            }
        }

        // Legacy serialized template names still localize cleanly across languages.
        let mut legacy = windows11_native_skin();
        legacy.name = "Windows 11 原生".to_string();
        assert_eq!(legacy.display_name_for(en), "Windows 11 Native");

        // User-renamed override (even sharing id + author) and custom skins keep custom names.
        let mut renamed_override = windows11_native_skin();
        renamed_override.name = "My Custom Win11".to_string();
        assert_eq!(renamed_override.display_name_for(en), "My Custom Win11");
        assert_eq!(renamed_override.display_name_for(zh), "My Custom Win11");

        let mut custom = windows11_native_skin();
        custom.id = "community-nord".to_string();
        custom.author = "community".to_string();
        custom.name = "Nord Aurora".to_string();
        assert_eq!(custom.display_name_for(zh), "Nord Aurora");
    }
}
