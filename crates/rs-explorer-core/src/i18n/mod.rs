mod locales;

use crate::entry::DriveKind;

pub use locales::strings_for;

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
}

/// Detect the active UI locale from optional `RS_EXPLORER_LANG` override or Windows UI language.
#[must_use]
pub fn system_locale() -> UiLocale {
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
}

impl UiStrings {
    #[must_use]
    pub fn known_folder_label(&self, id: &str) -> &'static str {
        match id {
            "desktop" => self.folder_desktop,
            "downloads" => self.folder_downloads,
            "documents" => self.folder_documents,
            "pictures" => self.folder_pictures,
            "music" => self.folder_music,
            "videos" => self.folder_videos,
            _ => self.folder_profile,
        }
    }

    #[must_use]
    pub const fn drive_kind_label(&self, kind: DriveKind) -> &'static str {
        match kind {
            DriveKind::Fixed => self.drive_local,
            DriveKind::Removable => self.drive_removable,
            DriveKind::Network => self.drive_network,
            DriveKind::CdRom => self.drive_cdrom,
            DriveKind::RamDisk => self.drive_ram,
            DriveKind::Unknown => self.drive_unknown,
        }
    }

    #[must_use]
    pub fn search_placeholder_in(&self, title: &str) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("在 {title} 中搜索"),
            UiLocale::ZhTw => format!("搜尋 {title}"),
            UiLocale::JaJp => format!("{title} の検索"),
            UiLocale::KoKr => format!("{title} 검색"),
            UiLocale::DeDe => format!("{title} durchsuchen"),
            UiLocale::RuRu => format!("Поиск: {title}"),
            UiLocale::EnUs => format!("Search {title}"),
        }
    }

    #[must_use]
    pub fn items_count(&self, count: usize) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("{count} 个项目"),
            UiLocale::ZhTw => format!("{count} 個項目"),
            UiLocale::JaJp => format!("{count} 個の項目"),
            UiLocale::KoKr => format!("{count}개 항목"),
            UiLocale::DeDe => {
                if count == 1 {
                    "1 Element".to_string()
                } else {
                    format!("{count} Elemente")
                }
            }
            UiLocale::RuRu => format!("Элементов: {count}"),
            UiLocale::EnUs => {
                if count == 1 {
                    "1 item".to_string()
                } else {
                    format!("{count} items")
                }
            }
        }
    }

    #[must_use]
    pub fn selected_items(&self, count: usize, size_text: Option<&str>) -> String {
        let base = match self.locale {
            UiLocale::ZhCn => format!("选中 {count} 个项目"),
            UiLocale::ZhTw => format!("已選取 {count} 個項目"),
            UiLocale::JaJp => format!("{count} 個の項目を選択"),
            UiLocale::KoKr => format!("{count}개 항목 선택됨"),
            UiLocale::DeDe => format!("{count} ausgewählt"),
            UiLocale::RuRu => format!("Выбрано: {count}"),
            UiLocale::EnUs => {
                if count == 1 {
                    "1 item selected".to_string()
                } else {
                    format!("{count} items selected")
                }
            }
        };
        match size_text {
            Some(sz) if !sz.is_empty() => format!("{base}  {sz}"),
            _ => base,
        }
    }

    #[must_use]
    pub fn free_of_total(&self, free: &str, total: &str) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("{free} 可用，共 {total}"),
            UiLocale::ZhTw => format!("{free} 可用，共 {total}"),
            UiLocale::JaJp => format!("空き領域 {free} / {total}"),
            UiLocale::KoKr => format!("{total} 중 {free} 사용 가능"),
            UiLocale::DeDe => format!("{free} frei von {total}"),
            UiLocale::RuRu => format!("{free} свободно из {total}"),
            UiLocale::EnUs => format!("{free} free of {total}"),
        }
    }

    #[must_use]
    pub fn file_type_with_ext(&self, ext_upper: &str) -> String {
        format!("{ext_upper} {}", self.type_ext_suffix)
    }

    #[must_use]
    pub fn skin_switched(&self, name: &str) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("已切换皮肤: {name}"),
            UiLocale::ZhTw => format!("已切換外觀: {name}"),
            UiLocale::JaJp => format!("テーマを変更しました: {name}"),
            UiLocale::KoKr => format!("테마 변경됨: {name}"),
            UiLocale::DeDe => format!("Design gewechselt: {name}"),
            UiLocale::RuRu => format!("Тема изменена: {name}"),
            UiLocale::EnUs => format!("Switched skin: {name}"),
        }
    }

    #[must_use]
    pub fn created_folder(&self, name: &str) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("已创建文件夹 {name}"),
            UiLocale::ZhTw => format!("已建立資料夾 {name}"),
            UiLocale::JaJp => format!("フォルダーを作成しました: {name}"),
            UiLocale::KoKr => format!("폴더를 만들었습니다: {name}"),
            UiLocale::DeDe => format!("Ordner erstellt: {name}"),
            UiLocale::RuRu => format!("Создана папка: {name}"),
            UiLocale::EnUs => format!("Created folder {name}"),
        }
    }

    #[must_use]
    pub fn renamed_to(&self, name: &str) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("已重命名为 {name}"),
            UiLocale::ZhTw => format!("已重新命名為 {name}"),
            UiLocale::JaJp => format!("名前を変更しました: {name}"),
            UiLocale::KoKr => format!("이름 변경됨: {name}"),
            UiLocale::DeDe => format!("Umbenannt in {name}"),
            UiLocale::RuRu => format!("Переименовано в {name}"),
            UiLocale::EnUs => format!("Renamed to {name}"),
        }
    }

    #[must_use]
    pub fn deleted_items(&self, count: usize, permanent: bool) -> String {
        match (self.locale, permanent) {
            (UiLocale::ZhCn, true) => format!("已永久删除 {count} 个项目"),
            (UiLocale::ZhCn, false) => format!("已移入回收站 ({count} 项)"),
            (UiLocale::ZhTw, true) => format!("已永久刪除 {count} 個項目"),
            (UiLocale::ZhTw, false) => format!("已移至資源回收筒 ({count} 項)"),
            (UiLocale::JaJp, true) => format!("{count} 個の項目を完全に削除しました"),
            (UiLocale::JaJp, false) => format!("{count} 個の項目をごみ箱に移動しました"),
            (UiLocale::KoKr, true) => format!("{count}개 항목을 영구 삭제했습니다"),
            (UiLocale::KoKr, false) => format!("{count}개 항목을 휴지통으로 이동했습니다"),
            (UiLocale::DeDe, true) => format!("{count} Element(e) endgültig gelöscht"),
            (UiLocale::DeDe, false) => format!("{count} Element(e) in den Papierkorb verschoben"),
            (UiLocale::RuRu, true) => format!("Удалено безвозвратно: {count}"),
            (UiLocale::RuRu, false) => format!("Перемещено в корзину: {count}"),
            (UiLocale::EnUs, true) => format!("Permanently deleted {count} item(s)"),
            (UiLocale::EnUs, false) => format!("Moved {count} item(s) to Recycle Bin"),
        }
    }

    #[must_use]
    pub fn clipboard_items(&self, count: usize, is_cut: bool) -> String {
        match (self.locale, is_cut) {
            (UiLocale::ZhCn, false) => format!("已复制 {count} 个项目"),
            (UiLocale::ZhCn, true) => format!("已剪切 {count} 个项目"),
            (UiLocale::ZhTw, false) => format!("已複製 {count} 個項目"),
            (UiLocale::ZhTw, true) => format!("已剪下 {count} 個項目"),
            (UiLocale::JaJp, false) => format!("{count} 個の項目をコピーしました"),
            (UiLocale::JaJp, true) => format!("{count} 個の項目を切り取りました"),
            (UiLocale::KoKr, false) => format!("{count}개 항목을 복사했습니다"),
            (UiLocale::KoKr, true) => format!("{count}개 항목을 잘라냈습니다"),
            (UiLocale::DeDe, false) => format!("{count} Element(e) kopiert"),
            (UiLocale::DeDe, true) => format!("{count} Element(e) ausgeschnitten"),
            (UiLocale::RuRu, false) => format!("Скопировано: {count}"),
            (UiLocale::RuRu, true) => format!("Вырезано: {count}"),
            (UiLocale::EnUs, false) => format!("Copied {count} item(s)"),
            (UiLocale::EnUs, true) => format!("Cut {count} item(s)"),
        }
    }

    #[must_use]
    pub fn pasted_items(&self, count: usize) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("已粘贴 {count} 个项目"),
            UiLocale::ZhTw => format!("已貼上 {count} 個項目"),
            UiLocale::JaJp => format!("{count} 個の項目を貼り付けました"),
            UiLocale::KoKr => format!("{count}개 항목을 붙여넣었습니다"),
            UiLocale::DeDe => format!("{count} Element(e) eingefügt"),
            UiLocale::RuRu => format!("Вставлено: {count}"),
            UiLocale::EnUs => format!("Pasted {count} item(s)"),
        }
    }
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
