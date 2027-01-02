mod format;
mod locales;
mod strings;

use std::sync::atomic::{AtomicU8, Ordering};

pub use locales::strings_for;
pub use strings::UiStrings;

static RUNTIME_LOCALE_OVERRIDE: AtomicU8 = AtomicU8::new(0);

/// Supported native UI display languages detected from the Windows user UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiLocale {
    ZhCn,
    ZhTw,
    EnUs,
    JaJp,
    KoKr,
    DeDe,
    RuRu,
}

impl UiLocale {
    /// Map a Win32 `LANGID` (from `GetUserDefaultUILanguage`) to a supported [`UiLocale`].
    #[must_use]
    pub const fn from_lang_id(lang_id: u16) -> Self {
        let primary = lang_id & 0x03FF;
        let sub = (lang_id >> 10) & 0x003F;
        match primary {
            0x04 => match sub {
                // Traditional Chinese: Taiwan (0x01), Hong Kong (0x03), Macao (0x05).
                0x01 | 0x03 | 0x05 => Self::ZhTw,
                _ => Self::ZhCn,
            },
            0x11 => Self::JaJp,
            0x12 => Self::KoKr,
            0x07 => Self::DeDe,
            0x19 => Self::RuRu,
            _ => Self::EnUs,
        }
    }

    /// Parse a BCP-47 / POSIX language tag (e.g. `"zh-CN"`, `"zh_TW"`, `"en-US"`, `"ja"`).
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        let norm = tag.trim().to_ascii_lowercase().replace('_', "-");
        if norm.starts_with("zh-tw")
            || norm.starts_with("zh-hk")
            || norm.starts_with("zh-mo")
            || norm.starts_with("zh-hant")
        {
            Self::ZhTw
        } else if norm.starts_with("zh") {
            Self::ZhCn
        } else if norm.starts_with("ja") {
            Self::JaJp
        } else if norm.starts_with("ko") {
            Self::KoKr
        } else if norm.starts_with("de") {
            Self::DeDe
        } else if norm.starts_with("ru") {
            Self::RuRu
        } else {
            Self::EnUs
        }
    }

    /// Default UI font family matched to the active Windows display language.
    #[must_use]
    pub const fn default_ui_font(self) -> &'static str {
        match self {
            Self::ZhCn => "Microsoft YaHei UI",
            Self::ZhTw => "Microsoft JhengHei UI",
            Self::JaJp => "Yu Gothic UI",
            Self::KoKr => "Malgun Gothic",
            Self::EnUs | Self::DeDe | Self::RuRu => "Segoe UI Variable Text",
        }
    }

    /// Canonical BCP-47 language tag stored in `config.json`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::EnUs => "en-US",
            Self::JaJp => "ja-JP",
            Self::KoKr => "ko-KR",
            Self::DeDe => "de-DE",
            Self::RuRu => "ru-RU",
        }
    }

    /// Native display name of the language shown in the Settings language picker.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::EnUs => "English",
            Self::JaJp => "日本語",
            Self::KoKr => "한국어",
            Self::DeDe => "Deutsch",
            Self::RuRu => "Русский",
        }
    }

    /// All 7 built-in external JSON locales in canonical display order.
    pub const ALL: [Self; 7] = [
        Self::ZhCn,
        Self::ZhTw,
        Self::EnUs,
        Self::JaJp,
        Self::KoKr,
        Self::DeDe,
        Self::RuRu,
    ];

    const fn to_code(self) -> u8 {
        match self {
            Self::ZhCn => 1,
            Self::ZhTw => 2,
            Self::EnUs => 3,
            Self::JaJp => 4,
            Self::KoKr => 5,
            Self::DeDe => 6,
            Self::RuRu => 7,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::ZhCn),
            2 => Some(Self::ZhTw),
            3 => Some(Self::EnUs),
            4 => Some(Self::JaJp),
            5 => Some(Self::KoKr),
            6 => Some(Self::DeDe),
            7 => Some(Self::RuRu),
            _ => None,
        }
    }
}

/// Set or clear an instant in-process UI language override (used by Settings without restart).
pub fn set_runtime_locale(locale: Option<UiLocale>) {
    RUNTIME_LOCALE_OVERRIDE.store(locale.map_or(0, UiLocale::to_code), Ordering::Release);
}

/// Currently active in-process UI language override (`None` = follow OS / `RS_EXPLORER_LANG`).
#[must_use]
pub fn runtime_locale_override() -> Option<UiLocale> {
    UiLocale::from_code(RUNTIME_LOCALE_OVERRIDE.load(Ordering::Acquire))
}

/// Detect the active UI locale from runtime override, `RS_EXPLORER_LANG`, or Windows UI language.
#[must_use]
pub fn system_locale() -> UiLocale {
    if let Some(over) = runtime_locale_override() {
        return over;
    }
    if let Ok(override_tag) = std::env::var("RS_EXPLORER_LANG")
        && !override_tag.trim().is_empty()
    {
        return UiLocale::from_tag(&override_tag);
    }
    detect_os_locale()
}

#[cfg(windows)]
fn detect_os_locale() -> UiLocale {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    // SAFETY: `GetUserDefaultUILanguage` is a stateless Win32 query returning a `u16` LANGID.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    UiLocale::from_lang_id(lang_id)
}

#[cfg(not(windows))]
fn detect_os_locale() -> UiLocale {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key)
            && !val.trim().is_empty()
        {
            return UiLocale::from_tag(&val);
        }
    }
    UiLocale::EnUs
}

/// Active localized string table for the current Windows UI language.
#[must_use]
pub fn current_strings() -> &'static UiStrings {
    strings_for(system_locale())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_windows_lang_ids_and_tags_accurately() {
        assert_eq!(UiLocale::from_lang_id(0x0804), UiLocale::ZhCn);
        assert_eq!(UiLocale::from_lang_id(0x0404), UiLocale::ZhTw);
        assert_eq!(UiLocale::from_lang_id(0x0C04), UiLocale::ZhTw);
        assert_eq!(UiLocale::from_lang_id(0x0409), UiLocale::EnUs);
        assert_eq!(UiLocale::from_lang_id(0x0411), UiLocale::JaJp);
        assert_eq!(UiLocale::from_lang_id(0x0412), UiLocale::KoKr);
        assert_eq!(UiLocale::from_lang_id(0x0407), UiLocale::DeDe);
        assert_eq!(UiLocale::from_lang_id(0x0419), UiLocale::RuRu);

        assert_eq!(UiLocale::from_tag("en-US"), UiLocale::EnUs);
        assert_eq!(UiLocale::from_tag("zh_CN"), UiLocale::ZhCn);
        assert_eq!(UiLocale::from_tag("zh-Hant-TW"), UiLocale::ZhTw);
        assert_eq!(UiLocale::from_tag("ja-JP"), UiLocale::JaJp);
    }

    #[test]
    fn provides_distinct_native_prompts_for_english_and_chinese() {
        let en = strings_for(UiLocale::EnUs);
        let zh = strings_for(UiLocale::ZhCn);
        assert_eq!(en.empty_folder, "This folder is empty.");
        assert_eq!(zh.empty_folder, "此文件夹为空。");
        assert_eq!(en.home, "Home");
        assert_eq!(zh.home, "主文件夹");
        assert_eq!(en.items_count(1), "1 item");
        assert_eq!(en.items_count(5), "5 items");
        assert_eq!(zh.items_count(5), "5 个项目");

        assert_eq!(en.app_display_name, "RS File Explorer");
        assert_eq!(zh.app_display_name, "RS 文件资源管理器");
        assert_eq!(en.indexed_count(42), "42 indexed");
        assert_eq!(zh.indexed_count(42), "已索引 42 项");

        // Validate ALL 7 external JSON locale dictionaries deserialize cleanly with no empty labels.
        for locale in [
            UiLocale::ZhCn,
            UiLocale::ZhTw,
            UiLocale::EnUs,
            UiLocale::JaJp,
            UiLocale::KoKr,
            UiLocale::DeDe,
            UiLocale::RuRu,
        ] {
            let s = strings_for(locale);
            assert!(!s.home.is_empty());
            assert!(!s.app_display_name.is_empty());
            assert!(!s.app_display_name.starts_with('@'));
            assert!(!s.tray_quit.is_empty());
            assert!(!s.set_autostart_title.is_empty());
            assert!(!s.set_tray_title.is_empty());
            assert!(!s.filter_all.is_empty());
            assert!(!s.cmd_select_all.is_empty());
            assert!(!s.cmd_new_zip.is_empty());
            assert!(!s.cmd_preview_short.is_empty());
        }
    }
}
