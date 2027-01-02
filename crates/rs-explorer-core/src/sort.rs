use pinyin::ToPinyin;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

use crate::entry::FileEntry;

/// Grouping mode matching Windows 11 File Explorer "Group by" menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GroupBy {
    #[default]
    None,
    Name,
    Modified,
    Kind,
    Size,
}

/// Sortable columns matching Windows File Explorer Details view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortColumn {
    #[default]
    Name,
    Modified,
    Created,
    Kind,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

impl SortDirection {
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// Pure-Rust zero-allocation natural comparison aligned with Windows `StrCmpLogicalW`.
///
/// Compares ASCII case-insensitively and treats consecutive ASCII digit runs as integers
/// (e.g. `file2.txt` < `file10.txt`), using digit-run length as tie-breaker for leading zeros.
#[must_use]
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0usize, 0usize);

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let a_start = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let b_start = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }

            let a_num = trim_leading_zeros(&ab[a_start..i]);
            let b_num = trim_leading_zeros(&bb[b_start..j]);

            match a_num.len().cmp(&b_num.len()) {
                Ordering::Equal => match a_num.cmp(b_num) {
                    Ordering::Equal => {
                        // Shorter raw digit run (fewer leading zeros) orders first on tie.
                        match (i - a_start).cmp(&(j - b_start)) {
                            Ordering::Equal => {}
                            ord => return ord,
                        }
                    }
                    ord => return ord,
                },
                ord => return ord,
            }
        } else if ab[i] < 128 && bb[j] < 128 {
            let ca = ab[i].to_ascii_lowercase();
            let cb = bb[j].to_ascii_lowercase();
            match ca.cmp(&cb) {
                Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
                ord => return ord,
            }
        } else {
            let ca = a[i..].chars().next().unwrap_or('\0');
            let cb = b[j..].chars().next().unwrap_or('\0');
            let mut la = ca.to_lowercase();
            let mut lb = cb.to_lowercase();
            loop {
                match (la.next(), lb.next()) {
                    (Some(x), Some(y)) => match x.cmp(&y) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    },
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (None, None) => break,
                }
            }
            i += ca.len_utf8();
            j += cb.len_utf8();
        }
    }

    ab.len().cmp(&bb.len())
}

#[inline]
fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_nonzero = digits.iter().position(|&b| b != b'0');
    match first_nonzero {
        Some(idx) => &digits[idx..],
        None => b"0",
    }
}

/// Fast zero-allocation natural comparison for two pre-lowercased ASCII byte slices.
#[inline]
#[must_use]
pub fn natural_cmp_prelower_ascii(ab: &[u8], bb: &[u8]) -> Ordering {
    let (mut i, mut j) = (0usize, 0usize);
    while i < ab.len() && j < bb.len() {
        let ca = ab[i];
        let cb = bb[j];
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let a_start = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let b_start = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let a_num = trim_leading_zeros(&ab[a_start..i]);
            let b_num = trim_leading_zeros(&bb[b_start..j]);
            match a_num.len().cmp(&b_num.len()) {
                Ordering::Equal => match a_num.cmp(b_num) {
                    Ordering::Equal => match (i - a_start).cmp(&(j - b_start)) {
                        Ordering::Equal => {}
                        ord => return ord,
                    },
                    ord => return ord,
                },
                ord => return ord,
            }
        } else if ca == cb {
            i += 1;
            j += 1;
        } else {
            return ca.cmp(&cb);
        }
    }
    ab.len().cmp(&bb.len())
}

#[inline]
fn compare_entry_names(a: &FileEntry, b: &FileEntry) -> Ordering {
    if a.display_name.is_none()
        && b.display_name.is_none()
        && a.name_lower.is_ascii()
        && b.name_lower.is_ascii()
    {
        return natural_cmp_prelower_ascii(a.name_lower.as_bytes(), b.name_lower.as_bytes());
    }
    natural_cmp(a.display_label(), b.display_label())
}

/// Extract Chinese Pinyin initials (first ASCII letter of each Han character) plus ASCII
/// alphanumerics in lowercase, enabling native Windows-style jump & quick filter for CJK names.
#[must_use]
pub fn compute_pinyin_initials(name: &str) -> String {
    if name.is_ascii() {
        let mut out = String::with_capacity(name.len());
        for &b in name.as_bytes() {
            if b.is_ascii_alphanumeric() {
                out.push(b.to_ascii_lowercase() as char);
            }
        }
        return out;
    }
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if let Some(py) = ch.to_pinyin()
            && let Some(first) = py.plain().bytes().next()
        {
            out.push(first.to_ascii_lowercase() as char);
        }
    }
    out
}

/// Sort directory entries with Windows Explorer semantics:
/// - `SortColumn::Modified` sorts strictly by modification timestamp across both files and folders
///   (newest first on `Desc`, matching Windows 11 Downloads / Date Modified view).
/// - `Name` / `Kind` / `Size` group directories ahead of files, with dotted folder names never
///   misclassified by file extension.
pub fn sort_entries(entries: &mut [FileEntry], column: SortColumn, direction: SortDirection) {
    entries.sort_unstable_by(|a, b| {
        if !matches!(column, SortColumn::Modified | SortColumn::Created) {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => return Ordering::Less,
                (false, true) => return Ordering::Greater,
                _ => {}
            }
        }

        let primary = match column {
            SortColumn::Name => compare_entry_names(a, b),
            SortColumn::Modified => a.modified_unix_secs.cmp(&b.modified_unix_secs),
            SortColumn::Created => a.created_unix_secs.cmp(&b.created_unix_secs),
            SortColumn::Kind => a.extension.cmp(&b.extension),
            SortColumn::Size => a.size.cmp(&b.size),
        };

        let ordered = match direction {
            SortDirection::Asc => primary,
            SortDirection::Desc => primary.reverse(),
        };

        if ordered == Ordering::Equal {
            match (a.is_dir(), b.is_dir()) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => compare_entry_names(a, b),
            }
        } else {
            ordered
        }
    });
}

/// Check if an entry matches an Everything-style query (words, Pinyin, `ext:`, `kind:`, `size:`).
#[must_use]
pub fn entry_matches_query(entry: &FileEntry, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    entry_matches_parsed_query(entry, &crate::search::SearchQuery::parse(query_lower))
}

/// Fast zero-reparse matcher for hot filter loops (parse [`SearchQuery`] once outside the loop).
#[must_use]
pub fn entry_matches_parsed_query(entry: &FileEntry, query: &crate::search::SearchQuery) -> bool {
    if query.is_empty() {
        return true;
    }
    query.matches_entry(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{EntryAttributes, FileKind};
    use std::path::PathBuf;

    #[test]
    fn natural_sort_orders_numeric_segments_logically() {
        let mut names = vec![
            "file10.txt",
            "file2.txt",
            "file1.txt",
            "File20.txt",
            "file02.txt",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec![
                "file1.txt",
                "file2.txt",
                "file02.txt",
                "file10.txt",
                "File20.txt"
            ]
        );
    }

    #[test]
    fn pinyin_initials_support_chinese_quick_jump() {
        assert_eq!(compute_pinyin_initials("我的文档2027"), "wdwd2027");
        assert_eq!(compute_pinyin_initials("桌面"), "zm");
    }

    #[test]
    fn directories_always_stay_above_files_even_on_desc_and_kind_sort() {
        let mut list = vec![
            FileEntry::new(
                "z.txt".into(),
                PathBuf::from(r"C:\z.txt"),
                FileKind::File,
                Some(100),
                Some(200),
                EntryAttributes::default(),
            ),
            FileEntry::new(
                "a.dir.with.dots".into(),
                PathBuf::from(r"C:\a.dir.with.dots"),
                FileKind::Directory,
                None,
                Some(100),
                EntryAttributes::default(),
            ),
            FileEntry::new(
                "b_dir".into(),
                PathBuf::from(r"C:\b_dir"),
                FileKind::Directory,
                None,
                Some(300),
                EntryAttributes::default(),
            ),
        ];

        sort_entries(&mut list, SortColumn::Kind, SortDirection::Desc);
        assert!(list[0].is_dir());
        assert!(list[1].is_dir());
        assert!(!list[2].is_dir());
        assert_eq!(list[0].name, "a.dir.with.dots");

        // Sorting by Modified must order strictly by timestamp across files and folders.
        sort_entries(&mut list, SortColumn::Modified, SortDirection::Desc);
        assert_eq!(list[0].name, "b_dir"); // 300
        assert_eq!(list[1].name, "z.txt"); // 200 (newer file beats older folder!)
        assert_eq!(list[2].name, "a.dir.with.dots"); // 100

        // `$`-prefixed system/hidden folders sort strictly first, and localized display names
        // (e.g. `Users` -> `用户`) sort by display label after ASCII names like Windows Explorer.
        let mut root_dirs = vec![
            FileEntry::new_with_display(
                "Users".into(),
                Some("用户".into()),
                PathBuf::from(r"C:\Users"),
                FileKind::Directory,
                None,
                None,
                EntryAttributes::default(),
            ),
            FileEntry::new(
                "Windows".into(),
                PathBuf::from(r"C:\Windows"),
                FileKind::Directory,
                None,
                None,
                EntryAttributes::default(),
            ),
            FileEntry::new(
                "assets".into(),
                PathBuf::from(r"C:\assets"),
                FileKind::Directory,
                None,
                None,
                EntryAttributes::default(),
            ),
            FileEntry::new(
                "$WinREAgent".into(),
                PathBuf::from(r"C:\$WinREAgent"),
                FileKind::Directory,
                None,
                None,
                EntryAttributes::default(),
            ),
            FileEntry::new(
                "$SysReset".into(),
                PathBuf::from(r"C:\$SysReset"),
                FileKind::Directory,
                None,
                None,
                EntryAttributes::default(),
            ),
        ];
        sort_entries(&mut root_dirs, SortColumn::Name, SortDirection::Asc);
        let labels: Vec<&str> = root_dirs.iter().map(FileEntry::display_label).collect();
        assert_eq!(
            labels,
            vec!["$SysReset", "$WinREAgent", "assets", "Windows", "用户"]
        );
    }
}
