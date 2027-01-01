use chrono::{DateTime, Local};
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

/// Bitflag-like Windows file attribute summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntryAttributes {
    pub hidden: bool,
    pub system: bool,
    pub readonly: bool,
    pub reparse_point: bool,
}

/// Single entry inside a directory listing.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub extension: String,
    pub kind: FileKind,
    /// `None` for directories or fast MFT index hits whose size has not been queried yet.
    pub size: Option<u64>,
    pub modified_unix_secs: Option<i64>,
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
        let extension = if kind.is_dir() {
            String::new()
        } else {
            extract_extension(&name)
        };
        let name_lower = name.to_lowercase();
        let pinyin_initials = compute_pinyin_initials(&name);
        Self {
            name,
            path,
            extension,
            kind,
            size,
            modified_unix_secs,
            attributes,
            name_lower,
            pinyin_initials,
        }
    }

    #[inline]
    pub fn is_dir(&self) -> bool {
        self.kind.is_dir()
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

    /// Human-readable file type column text matching Windows Explorer conventions.
    #[must_use]
    pub fn type_label(&self) -> String {
        match self.kind {
            FileKind::Directory => "文件夹".to_string(),
            FileKind::SymlinkDir => "目录链接".to_string(),
            FileKind::SymlinkFile => "符号链接".to_string(),
            FileKind::File => {
                if self.extension.is_empty() {
                    "文件".to_string()
                } else {
                    format!("{} 文件", self.extension.to_uppercase())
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
    pub const fn default_label(self) -> &'static str {
        match self {
            Self::Fixed => "本地磁盘",
            Self::Removable => "可移动磁盘",
            Self::Network => "网络驱动器",
            Self::CdRom => "光盘驱动器",
            Self::RamDisk => "内存磁盘",
            Self::Unknown => "磁盘",
        }
    }
}

/// Known user folder displayed under Quick Access in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAccessItem {
    pub id: &'static str,
    pub label: &'static str,
    pub path: PathBuf,
}

fn extract_extension(name: &str) -> String {
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < name.len() => name[idx + 1..].to_lowercase(),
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

/// Format Unix timestamp into Windows-friendly local date/time string.
#[must_use]
pub fn format_timestamp(unix_secs: Option<i64>) -> String {
    let Some(secs) = unix_secs else {
        return String::new();
    };
    let Some(utc) = DateTime::from_timestamp(secs, 0) else {
        return String::new();
    };
    let local: DateTime<Local> = utc.with_timezone(&Local);
    local.format("%Y/%m/%d %H:%M").to_string()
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
        assert_eq!(dir.type_label(), "文件夹");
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
    }
}
