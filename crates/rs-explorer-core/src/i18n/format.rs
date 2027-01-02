use crate::entry::DriveKind;

use super::{UiLocale, UiStrings};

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
    pub fn indexed_count(&self, count: usize) -> String {
        match self.locale {
            UiLocale::ZhCn => format!("已索引 {count} 项"),
            UiLocale::ZhTw => format!("已索引 {count} 項"),
            UiLocale::JaJp => format!("{count} 件インデックス済み"),
            UiLocale::KoKr => format!("{count}개 색인됨"),
            UiLocale::DeDe => format!("{count} indiziert"),
            UiLocale::RuRu => format!("Проиндексировано: {count}"),
            UiLocale::EnUs => format!("{count} indexed"),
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
