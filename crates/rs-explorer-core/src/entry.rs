use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate, TimeZone, Timelike,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::sort::compute_pinyin_initials;

/// Logical kind of a filesystem entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileKind {
    Directory,
    File,
    SymlinkDir,
    SymlinkFile,
}

impl FileKind {
    #[inline]
    pub const fn is_dir(self) -> bool {
        matches!(self, Self::Directory | Self::SymlinkDir)
    }
}

/// Windows Cloud Files / OneDrive sync status decoded directly from `dwFileAttributes`
/// (zero extra COM or disk I/O).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CloudSyncState {
    #[default]
    None,
    /// Online-only placeholder (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`).
    CloudOnly,
    /// Locally hydrated file (`FILE_ATTRIBUTE_UNPINNED` without recall flag).
    LocallyAvailable,
    /// Always kept on this device (`FILE_ATTRIBUTE_PINNED`).
    AlwaysPinned,
}

/// Decode OneDrive / Windows Cloud Files status directly from Win32 `dwFileAttributes`.
#[inline]
#[must_use]
pub const fn parse_cloud_sync_state(raw_attr: u32) -> CloudSyncState {
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
    const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

    if (raw_attr & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
        || ((raw_attr & FILE_ATTRIBUTE_RECALL_ON_OPEN) != 0
            && (raw_attr & FILE_ATTRIBUTE_UNPINNED) != 0)
    {
        CloudSyncState::CloudOnly
    } else if (raw_attr & FILE_ATTRIBUTE_PINNED) != 0 {
        CloudSyncState::AlwaysPinned
    } else if (raw_attr & FILE_ATTRIBUTE_UNPINNED) != 0 {
        CloudSyncState::LocallyAvailable
    } else {
        CloudSyncState::None
    }
}

/// Bitflag-like Windows file attribute summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntryAttributes {
    pub hidden: bool,
    pub system: bool,
    pub readonly: bool,
    pub reparse_point: bool,
    pub cloud_state: CloudSyncState,
}

/// Single entry inside a directory listing.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    /// Optional OS-localized display name from `desktop.ini` / Shell (e.g. `Users` -> `用户`).
    pub display_name: Option<String>,
    pub path: PathBuf,
    pub extension: String,
    pub kind: FileKind,
    /// `None` for directories or fast MFT index hits whose size has not been queried yet.
    pub size: Option<u64>,
    pub modified_unix_secs: Option<i64>,
    pub created_unix_secs: Option<i64>,
    pub attributes: EntryAttributes,
    /// Precomputed ASCII-lowercased name for zero-allocation filtering.
    pub name_lower: String,
    /// Precomputed Chinese Pinyin initials + ASCII alphanumerics for instant jump & search.
    pub pinyin_initials: String,
}

impl FileEntry {
    #[must_use]
    pub fn new(
        name: String,
        path: PathBuf,
        kind: FileKind,
        size: Option<u64>,
        modified_unix_secs: Option<i64>,
        attributes: EntryAttributes,
    ) -> Self {
        Self::new_with_display(name, None, path, kind, size, modified_unix_secs, attributes)
    }

    #[must_use]
    pub fn new_with_display(
        name: String,
        display_name: Option<String>,
        path: PathBuf,
        kind: FileKind,
        size: Option<u64>,
        modified_unix_secs: Option<i64>,
        attributes: EntryAttributes,
    ) -> Self {
        let extension = if kind.is_dir() {
            String::new()
        } else {
            extract_extension(&name)
        };
        let display_clean = display_name.filter(|d| !d.is_empty() && d != &name);
        let name_lower = match &display_clean {
            Some(disp) => format!("{} {}", fast_lowercase(&name), fast_lowercase(disp)),
            None => fast_lowercase(&name),
        };
        let pinyin_initials = match &display_clean {
            Some(disp) => compute_pinyin_initials(disp),
            None => compute_pinyin_initials(&name),
        };
        Self {
            name,
            display_name: display_clean,
            path,
            extension,
            kind,
            size,
            modified_unix_secs,
            created_unix_secs: None,
            attributes,
            name_lower,
            pinyin_initials,
        }
    }

    /// Attach OS creation timestamp (`ftCreationTime`) when enumerated via Win32.
    #[inline]
    #[must_use]
    pub const fn with_created(mut self, created_unix_secs: Option<i64>) -> Self {
        self.created_unix_secs = created_unix_secs;
        self
    }

    /// Label rendered in the Name column (localized Shell display name when present, else filename).
    #[inline]
    #[must_use]
    pub fn display_label(&self) -> &str {
        self.display_name.as_deref().unwrap_or(self.name.as_str())
    }

    #[inline]
    pub fn is_dir(&self) -> bool {
        self.kind.is_dir()
    }

    /// Windows marks folders carrying a custom `desktop.ini` (`IconResource` / localized name)
    /// with `FILE_ATTRIBUTE_READONLY` or `FILE_ATTRIBUTE_SYSTEM` so normal folders pay zero I/O.
    #[inline]
    #[must_use]
    pub fn has_custom_folder_icon(&self) -> bool {
        self.is_dir() && (self.attributes.readonly || self.attributes.system)
    }

    /// Stem portion highlighted by Windows Explorer on inline F2 rename.
    #[must_use]
    pub fn rename_selection_end(&self) -> usize {
        if self.is_dir() {
            return self.name.len();
        }
        match self.name.rfind('.') {
            Some(dot_idx) if dot_idx > 0 => dot_idx,
            _ => self.name.len(),
        }
    }

    /// Human-readable file type column text matching the active Windows display language.
    #[must_use]
    pub fn type_label(&self) -> String {
        self.type_label_for(crate::i18n::system_locale())
    }

    /// Human-readable file type column text formatted for an explicit [`crate::i18n::UiLocale`].
    #[must_use]
    pub fn type_label_for(&self, locale: crate::i18n::UiLocale) -> String {
        let s = crate::i18n::strings_for(locale);
        match self.kind {
            FileKind::Directory => s.type_folder.to_string(),
            FileKind::SymlinkDir => s.type_symlink_dir.to_string(),
            FileKind::SymlinkFile => s.type_symlink_file.to_string(),
            FileKind::File => {
                if self.extension.is_empty() {
                    s.type_file.to_string()
                } else {
                    s.file_type_with_ext(&self.extension.to_uppercase())
                }
            }
        }
    }
}

/// Logical drive descriptor for the "This PC" navigation section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    pub root_path: PathBuf,
    pub letter: String,
    pub label: String,
    pub drive_kind: DriveKind,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl DriveInfo {
    #[must_use]
    pub fn display_name(&self) -> String {
        if self.label.is_empty() {
            format!("{} ({})", self.drive_kind.default_label(), self.letter)
        } else {
            format!("{} ({})", self.label, self.letter)
        }
    }

    #[must_use]
    pub fn used_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        let used = self.total_bytes.saturating_sub(self.free_bytes);
        (used as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    CdRom,
    RamDisk,
    Unknown,
}

impl DriveKind {
    #[must_use]
    pub fn default_label(self) -> &'static str {
        self.localized_label(crate::i18n::system_locale())
    }

    #[must_use]
    pub fn localized_label(self, locale: crate::i18n::UiLocale) -> &'static str {
        crate::i18n::strings_for(locale).drive_kind_label(self)
    }
}

/// Known or user-pinned folder displayed under Quick Access in the sidebar and Home view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAccessItem {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    pub subtitle: String,
    pub is_pinned: bool,
}

/// Recent file entry read verbatim (read-only) from Windows Recent history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFileItem {
    pub name: String,
    pub path: PathBuf,
    pub extension: String,
    pub location_label: String,
    pub accessed_unix_secs: Option<i64>,
    pub is_dir: bool,
}

#[inline]
fn fast_lowercase(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        s.to_lowercase()
    }
}

fn extract_extension(name: &str) -> String {
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < name.len() => fast_lowercase(&name[idx + 1..]),
        _ => String::new(),
    }
}

/// Format byte sizes in concise Windows Explorer style.
#[must_use]
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else if (bytes as f64) < GB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else if (bytes as f64) < TB {
        format!("{:.2} GB", bytes as f64 / GB)
    } else {
        format!("{:.2} TB", bytes as f64 / TB)
    }
}

/// Format file size for the Details view Size column matching native Windows Explorer
/// (always rounded up to whole KB with thousands separators, e.g. `0 KB`, `12 KB`, `1,024 KB`).
#[must_use]
pub fn format_list_size(bytes: u64) -> String {
    let kb = if bytes == 0 { 0 } else { bytes.div_ceil(1024) };
    let digits = kb.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let grouped: String = out.chars().rev().collect();
    format!("{grouped} KB")
}

/// True local-calendar midnight timestamps for Windows 11 "Group by Date Modified" buckets
/// (accurate across 28/29/30/31-day months, leap years, year rollovers, and DST transitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarBounds {
    pub today_start: i64,
    pub yesterday_start: i64,
    pub this_week_start: i64,
    pub last_week_start: i64,
    pub this_month_start: i64,
    pub last_month_start: i64,
    pub this_year_start: i64,
}

impl CalendarBounds {
    #[must_use]
    pub fn now() -> Self {
        Self::from_local_date(Local::now().date_naive())
    }

    #[must_use]
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Self {
        let d =
            NaiveDate::from_ymd_opt(year, month, day).unwrap_or_else(|| Local::now().date_naive());
        Self::from_local_date(d)
    }

    #[must_use]
    pub fn from_local_date(today: NaiveDate) -> Self {
        let midnight = |d: NaiveDate| -> i64 {
            let naive = d.and_hms_opt(0, 0, 0).expect("valid midnight");
            Local
                .from_local_datetime(&naive)
                .earliest()
                .or_else(|| Local.from_local_datetime(&naive).latest())
                .map_or_else(|| naive.and_utc().timestamp(), |dt| dt.timestamp())
        };
        let yesterday = today - ChronoDuration::days(1);
        let mon_offset = i64::from(today.weekday().num_days_from_monday());
        let this_week = today - ChronoDuration::days(mon_offset);
        let last_week = this_week - ChronoDuration::days(7);
        let this_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        let (prev_y, prev_m) = if today.month() == 1 {
            (today.year() - 1, 12)
        } else {
            (today.year(), today.month() - 1)
        };
        let last_month = NaiveDate::from_ymd_opt(prev_y, prev_m, 1).unwrap_or(this_month);
        let this_year = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(this_month);
        Self {
            today_start: midnight(today),
            yesterday_start: midnight(yesterday),
            this_week_start: midnight(this_week),
            last_week_start: midnight(last_week),
            this_month_start: midnight(this_month),
            last_month_start: midnight(last_month),
            this_year_start: midnight(this_year),
        }
    }
}

/// Format Unix timestamp into Windows Explorer local date/time style (`2026/5/26 15:21`).
#[must_use]
pub fn format_timestamp(unix_secs: Option<i64>) -> String {
    let Some(secs) = unix_secs else {
        return String::new();
    };
    let Some(utc) = DateTime::from_timestamp(secs, 0) else {
        return String::new();
    };
    let local: DateTime<Local> = utc.with_timezone(&Local);
    format!(
        "{}/{}/{} {}:{:02}",
        local.year(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotted_folder_has_no_extension_and_selects_full_name() {
        let dir = FileEntry::new(
            "v1.2.3-release".to_string(),
            PathBuf::from(r"C:\v1.2.3-release"),
            FileKind::Directory,
            None,
            None,
            EntryAttributes::default(),
        );
        assert!(dir.extension.is_empty());
        assert_eq!(dir.type_label_for(crate::i18n::UiLocale::ZhCn), "文件夹");
        assert_eq!(
            dir.type_label_for(crate::i18n::UiLocale::EnUs),
            "File folder"
        );
        assert_eq!(
            dir.type_label(),
            dir.type_label_for(crate::i18n::system_locale())
        );
        assert_eq!(dir.rename_selection_end(), dir.name.len());
    }

    #[test]
    fn file_rename_selection_excludes_extension_but_keeps_dotfiles() {
        let regular = FileEntry::new(
            "report.final.pdf".to_string(),
            PathBuf::from(r"C:\report.final.pdf"),
            FileKind::File,
            Some(4096),
            None,
            EntryAttributes::default(),
        );
        assert_eq!(regular.extension, "pdf");
        assert_eq!(
            &regular.name[..regular.rename_selection_end()],
            "report.final"
        );

        let dotfile = FileEntry::new(
            ".gitignore".to_string(),
            PathBuf::from(r"C:\.gitignore"),
            FileKind::File,
            Some(128),
            None,
            EntryAttributes::default(),
        );
        assert!(dotfile.extension.is_empty());
        assert_eq!(dotfile.rename_selection_end(), dotfile.name.len());
    }

    #[test]
    fn size_formatting_scales_cleanly() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_list_size(0), "0 KB");
        assert_eq!(format_list_size(1), "1 KB");
        assert_eq!(format_list_size(112_230), "110 KB");
        assert_eq!(format_list_size(1_048_576), "1,024 KB");
    }
}
