mod format;
mod locales;

use std::sync::atomic::{AtomicU8, Ordering};

pub use locales::strings_for;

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

/// Complete localized UI string catalog matching Windows 11 File Explorer conventions.
#[derive(Debug, Clone, Copy)]
pub struct UiStrings {
    pub locale: UiLocale,
    // Virtual locations & navigation sections
    pub home: &'static str,
    pub quick_access: &'static str,
    pub this_pc: &'static str,
    pub devices_and_drives: &'static str,
    pub local_storage: &'static str,
    pub recent_files: &'static str,
    pub favorites: &'static str,
    pub shared: &'static str,
    pub gallery: &'static str,
    pub network: &'static str,
    pub linux_wsl: &'static str,
    pub no_favorites: &'static str,
    pub col_date_accessed: &'static str,
    pub col_file_location: &'static str,
    // Known folders
    pub folder_desktop: &'static str,
    pub folder_downloads: &'static str,
    pub folder_documents: &'static str,
    pub folder_pictures: &'static str,
    pub folder_music: &'static str,
    pub folder_videos: &'static str,
    pub folder_profile: &'static str,
    // Drive kind defaults
    pub drive_local: &'static str,
    pub drive_removable: &'static str,
    pub drive_network: &'static str,
    pub drive_cdrom: &'static str,
    pub drive_ram: &'static str,
    pub drive_unknown: &'static str,
    // File type labels
    pub type_folder: &'static str,
    pub type_symlink_dir: &'static str,
    pub type_symlink_file: &'static str,
    pub type_file: &'static str,
    pub type_ext_suffix: &'static str,
    // Address bar, search & rename inputs
    pub address_placeholder: &'static str,
    pub rename_placeholder: &'static str,
    // Column headers
    pub col_name: &'static str,
    pub col_modified: &'static str,
    pub col_type: &'static str,
    pub col_size: &'static str,
    // In-folder prompts & status messages
    pub cannot_open_folder: &'static str,
    pub loading_folder: &'static str,
    pub no_matching_items: &'static str,
    pub empty_folder: &'static str,
    pub no_drives_found: &'static str,
    pub fallback_home_toast: &'static str,
    // Command bar & controls
    pub cmd_new: &'static str,
    pub cmd_new_folder: &'static str,
    pub cmd_new_folder_item: &'static str,
    pub cmd_new_shortcut: &'static str,
    pub cmd_new_bmp: &'static str,
    pub cmd_new_text_doc: &'static str,
    pub cmd_new_zip: &'static str,
    pub cmd_sort: &'static str,
    pub cmd_sort_asc: &'static str,
    pub cmd_sort_desc: &'static str,
    pub cmd_group_by: &'static str,
    pub group_none: &'static str,
    pub cmd_view: &'static str,
    pub cmd_compact: &'static str,
    pub cmd_show_extensions: &'static str,
    pub cmd_item_checkboxes: &'static str,
    pub cmd_preview_pane: &'static str,
    pub cmd_preview_short: &'static str,
    pub cmd_details_pane: &'static str,
    pub cmd_filter: &'static str,
    pub filter_all: &'static str,
    pub filter_images: &'static str,
    pub filter_videos: &'static str,
    pub cmd_select_all: &'static str,
    pub cmd_select_none: &'static str,
    pub cmd_invert_selection: &'static str,
    pub cmd_undo: &'static str,
    pub cmd_redo: &'static str,
    pub cmd_properties: &'static str,
    pub cmd_terminal: &'static str,
    pub cmd_hidden_on: &'static str,
    pub cmd_hidden_off: &'static str,
    pub cmd_skin_prefix: &'static str,
    pub view_extra_large: &'static str,
    pub view_large: &'static str,
    pub view_medium: &'static str,
    pub view_small: &'static str,
    pub view_list: &'static str,
    pub view_details: &'static str,
    pub view_tiles: &'static str,
    pub view_content: &'static str,
    pub theme_auto: &'static str,
    pub theme_light: &'static str,
    pub theme_dark: &'static str,
    // Context menu
    pub ctx_open: &'static str,
    pub ctx_open_with: &'static str,
    pub ctx_run_as_admin: &'static str,
    pub ctx_open_new_tab: &'static str,
    pub ctx_open_new_window: &'static str,
    pub ctx_pin_quick_access: &'static str,
    pub ctx_unpin_quick_access: &'static str,
    pub ctx_add_favorite: &'static str,
    pub ctx_remove_favorite: &'static str,
    pub ctx_compress_zip: &'static str,
    pub ctx_extract_all: &'static str,
    pub ctx_create_shortcut: &'static str,
    pub ctx_cut: &'static str,
    pub ctx_copy: &'static str,
    pub ctx_paste: &'static str,
    pub ctx_rename: &'static str,
    pub ctx_delete: &'static str,
    pub ctx_copy_path: &'static str,
    pub ctx_refresh: &'static str,
    pub ctx_open_terminal: &'static str,
    pub ctx_properties: &'static str,
    pub ctx_show_more: &'static str,
    pub ctx_expand: &'static str,
    pub ctx_collapse: &'static str,
    pub ctx_map_net_drive: &'static str,
    pub ctx_disconnect_net_drive: &'static str,
    // Tabs & right panes
    pub tab_duplicate: &'static str,
    pub tab_close_others: &'static str,
    pub tab_close_right: &'static str,
    pub tab_close: &'static str,
    pub preview_select_file: &'static str,
    pub preview_binary: &'static str,
    pub details_path: &'static str,
    pub details_attributes: &'static str,
    // Status bar & search engine
    pub status_searching_deep: &'static str,
    pub status_engine_mft: &'static str,
    pub status_engine_stream: &'static str,
    pub status_loading: &'static str,
    pub status_esc_return: &'static str,
    // Shell operation feedback
    pub msg_clipboard_empty: &'static str,
    pub msg_delete_cancelled: &'static str,
    pub msg_paste_cancelled: &'static str,
    pub msg_context_cmd_done: &'static str,
    pub msg_path_copied: &'static str,
    pub msg_compressed_zip: &'static str,
    pub msg_extracted_zip: &'static str,
    pub msg_nothing_to_undo: &'static str,
    pub msg_nothing_to_redo: &'static str,
    pub msg_pinned_qa: &'static str,
    pub msg_unpinned_qa: &'static str,
    // Name validation errors
    pub err_name_empty: &'static str,
    pub err_name_dots: &'static str,
    pub err_name_trailing: &'static str,
    pub err_name_illegal_char: &'static str,
    pub err_name_reserved: &'static str,
    // Advanced Everything + Flow Launcher search panel
    pub search_panel_title: &'static str,
    pub search_scope_dir: &'static str,
    pub search_scope_drive: &'static str,
    pub search_scope_all: &'static str,
    pub search_opt_fuzzy: &'static str,
    pub search_opt_path: &'static str,
    pub search_opt_case: &'static str,
    pub search_opt_regex: &'static str,
    pub search_chip_folders: &'static str,
    pub search_chip_files: &'static str,
    pub search_chip_docs: &'static str,
    pub search_chip_code: &'static str,
    pub search_chip_archives: &'static str,
    pub search_chip_apps: &'static str,
    pub search_chip_today: &'static str,
    pub search_chip_week: &'static str,
    pub search_chip_month: &'static str,
    pub search_rebuild_index: &'static str,
    pub search_indexing: &'static str,
    pub search_engine_instant: &'static str,
    pub search_engine_everything: &'static str,
    pub search_open_location: &'static str,
    pub search_syntax_hint: &'static str,
    pub search_first_indexing: &'static str,
    pub search_index_ready: &'static str,
    // Promoted Options menu, independent Settings & Argus-style About page
    pub cmd_options: &'static str,
    pub cmd_settings: &'static str,
    pub cmd_about: &'static str,
    pub cmd_win_folder_options: &'static str,
    pub set_search_placeholder: &'static str,
    pub set_nav_appearance: &'static str,
    pub set_nav_general: &'static str,
    pub set_nav_files: &'static str,
    pub set_nav_search: &'static str,
    pub set_nav_shortcuts: &'static str,
    pub set_nav_data: &'static str,
    pub set_lang_title: &'static str,
    pub set_lang_desc: &'static str,
    pub set_lang_system: &'static str,
    pub set_theme_title: &'static str,
    pub set_theme_desc: &'static str,
    pub set_skin_title: &'static str,
    pub set_skin_desc: &'static str,
    pub set_open_dir: &'static str,
    pub set_startup_title: &'static str,
    pub set_startup_desc: &'static str,
    pub set_startup_last: &'static str,
    pub set_show_hidden_title: &'static str,
    pub set_show_super_hidden_title: &'static str,
    pub set_show_ext_title: &'static str,
    pub set_checkboxes_title: &'static str,
    pub set_compact_title: &'static str,
    pub set_default_view_title: &'static str,
    pub set_sync_windows: &'static str,
    pub set_reset_defaults: &'static str,
    pub set_index_dir_title: &'static str,
    pub set_index_dir_desc: &'static str,
    pub set_search_scope_title: &'static str,
    pub set_search_fuzzy_title: &'static str,
    pub set_config_dir_title: &'static str,
    pub set_config_dir_desc: &'static str,
    pub set_on: &'static str,
    pub set_off: &'static str,
    pub about_tagline: &'static str,
    pub about_changelog: &'static str,
    pub about_check_updates: &'static str,
    pub about_docs_title: &'static str,
    pub about_repo_title: &'static str,
    pub about_issues: &'static str,
    pub about_discussions: &'static str,
    pub about_releases: &'static str,
    pub about_section_support: &'static str,
    pub about_diag_title: &'static str,
    pub about_diag_desc: &'static str,
    pub about_copy_diag: &'static str,
    pub about_diag_copied: &'static str,
    pub about_engine_title: &'static str,
    pub about_engine_desc: &'static str,
    pub about_license_title: &'static str,
    pub about_license_desc: &'static str,
    pub about_view_license: &'static str,
    pub about_notices_title: &'static str,
    pub about_view_notices: &'static str,
    // Group By buckets & Quick Look overlay
    pub grp_today: &'static str,
    pub grp_yesterday: &'static str,
    pub grp_earlier_week: &'static str,
    pub grp_last_week: &'static str,
    pub grp_earlier_month: &'static str,
    pub grp_last_month: &'static str,
    pub grp_earlier_year: &'static str,
    pub grp_older: &'static str,
    pub grp_other: &'static str,
    pub grp_unspecified: &'static str,
    pub grp_size_empty: &'static str,
    pub grp_size_tiny: &'static str,
    pub grp_size_small: &'static str,
    pub grp_size_medium: &'static str,
    pub grp_size_large: &'static str,
    pub grp_size_huge: &'static str,
    pub quick_look_title: &'static str,
    pub quick_look_close: &'static str,
    pub set_restore_tabs_title: &'static str,
    pub set_restore_tabs_desc: &'static str,
    pub set_expand_tree_title: &'static str,
    pub set_expand_tree_desc: &'static str,
    pub search_history_label: &'static str,
    pub search_history_clear: &'static str,
    pub details_dimensions: &'static str,
    // Async transfer engine, EXIF details, Windows Libraries & custom columns
    pub xfer_copying: &'static str,
    pub xfer_moving: &'static str,
    pub xfer_paused: &'static str,
    pub xfer_pause: &'static str,
    pub xfer_resume: &'static str,
    pub xfer_cancel: &'static str,
    pub xfer_conflict_title: &'static str,
    pub xfer_replace: &'static str,
    pub xfer_skip: &'static str,
    pub xfer_keep_both: &'static str,
    pub xfer_apply_all: &'static str,
    pub xfer_done_copy: &'static str,
    pub xfer_done_move: &'static str,
    pub xfer_cancelled: &'static str,
    pub exif_camera: &'static str,
    pub exif_date_taken: &'static str,
    pub exif_exposure: &'static str,
    pub exif_focal: &'static str,
    pub libraries: &'static str,
    pub set_show_libraries: &'static str,
    pub set_show_libraries_desc: &'static str,
    pub library_empty: &'static str,
    pub col_created: &'static str,
    pub col_attributes: &'static str,
    pub col_choose: &'static str,
    pub xfer_err_not_found: &'static str,
    pub xfer_err_self_cycle: &'static str,
    pub xfer_err_reparse_dst: &'static str,
    pub xfer_err_type_conflict: &'static str,
    pub xfer_err_dst_changed: &'static str,
    pub xfer_skipped_items: &'static str,
    pub tab_move_new_window: &'static str,
    pub set_win_e_title: &'static str,
    pub set_win_e_desc: &'static str,
    pub set_win_e_enabled: &'static str,
    pub set_win_e_restored: &'static str,
    pub set_single_instance_title: &'static str,
    pub set_single_instance_desc: &'static str,
    pub sc_cat_nav: &'static str,
    pub sc_cat_views: &'static str,
    pub sc_cat_select: &'static str,
    pub sc_cat_files: &'static str,
    pub sc_cat_search: &'static str,
    pub sc_new_close_tab: &'static str,
    pub sc_cycle_tabs: &'static str,
    pub sc_jump_tab_num: &'static str,
    pub sc_new_window: &'static str,
    pub sc_fullscreen: &'static str,
    pub sc_back_fwd_up: &'static str,
    pub sc_focus_address: &'static str,
    pub sc_focus_search: &'static str,
    pub sc_focus_cycle: &'static str,
    pub sc_expand_tree: &'static str,
    pub sc_views_1_8: &'static str,
    pub sc_autofit_cols: &'static str,
    pub sc_nav_arrows: &'static str,
    pub sc_nav_home_end_pg: &'static str,
    pub sc_nav_multi: &'static str,
    pub sc_copy_path: &'static str,
    pub sc_run_admin: &'static str,
    pub sc_ctx_menu_key: &'static str,
    pub sc_alt_dblclick: &'static str,
    pub sc_undo_redo: &'static str,
    pub msg_undone_create: &'static str,
    pub msg_undone_move: &'static str,
    pub msg_undone_copy: &'static str,
    pub msg_redone_move: &'static str,
    pub msg_redone_copy: &'static str,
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
            assert!(!s.filter_all.is_empty());
            assert!(!s.cmd_select_all.is_empty());
            assert!(!s.cmd_new_zip.is_empty());
            assert!(!s.cmd_preview_short.is_empty());
        }
    }
}
