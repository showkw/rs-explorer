use std::collections::{BTreeMap, HashSet};

use rs_explorer_core::entry::{CalendarBounds, FileEntry};
use rs_explorer_core::i18n::{UiStrings, current_strings};
use rs_explorer_core::sort::GroupBy;

/// Single virtualized row rendered by Details view when `GroupBy` is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayRow {
    GroupHeader {
        key: String,
        label: String,
        count: usize,
        collapsed: bool,
    },
    Entry {
        visible_row: usize,
    },
}

/// Partition `visible_indices` into native Windows 11 collapsible group buckets.
#[must_use]
pub fn build_display_rows(
    entries: &[FileEntry],
    visible_indices: &[usize],
    group_by: GroupBy,
    collapsed: &HashSet<String>,
) -> Vec<DisplayRow> {
    if group_by == GroupBy::None {
        return (0..visible_indices.len())
            .map(|visible_row| DisplayRow::Entry { visible_row })
            .collect();
    }
    let bounds = CalendarBounds::now();
    build_display_rows_at(entries, visible_indices, group_by, collapsed, bounds)
}

/// Deterministic variant of [`build_display_rows`] taking explicit calendar bounds for unit tests.
#[must_use]
pub fn build_display_rows_at(
    entries: &[FileEntry],
    visible_indices: &[usize],
    group_by: GroupBy,
    collapsed: &HashSet<String>,
    bounds: CalendarBounds,
) -> Vec<DisplayRow> {
    let s = current_strings();
    let mut buckets: BTreeMap<(u8, String), (String, String, Vec<usize>)> = BTreeMap::new();

    for (vis_row, &entry_idx) in visible_indices.iter().enumerate() {
        let Some(entry) = entries.get(entry_idx) else {
            continue;
        };
        let (order, key, label) = classify_entry(entry, group_by, s, bounds);
        buckets
            .entry((order, key.clone()))
            .or_insert_with(|| (key, label, Vec::new()))
            .2
            .push(vis_row);
    }

    let mut out = Vec::with_capacity(visible_indices.len() + buckets.len());
    for (_, (key, label, rows)) in buckets {
        let is_collapsed = collapsed.contains(&key);
        out.push(DisplayRow::GroupHeader {
            key,
            label,
            count: rows.len(),
            collapsed: is_collapsed,
        });
        if !is_collapsed {
            for visible_row in rows {
                out.push(DisplayRow::Entry { visible_row });
            }
        }
    }
    out
}

fn classify_entry(
    entry: &FileEntry,
    group_by: GroupBy,
    s: &UiStrings,
    bounds: CalendarBounds,
) -> (u8, String, String) {
    match group_by {
        GroupBy::None => (0, String::new(), String::new()),
        GroupBy::Name => classify_name(entry, s),
        GroupBy::Modified => classify_modified(entry.modified_unix_secs, s, bounds),
        GroupBy::Kind => classify_kind(entry, s),
        GroupBy::Size => classify_size(entry, s),
    }
}

fn classify_name(entry: &FileEntry, s: &UiStrings) -> (u8, String, String) {
    let first = entry
        .pinyin_initials
        .bytes()
        .next()
        .or_else(|| entry.display_label().bytes().next());
    match first {
        Some(b'0'..=b'9') => (0, "name_09".to_string(), "0 - 9".to_string()),
        Some(b'a'..=b'h' | b'A'..=b'H') => (1, "name_ah".to_string(), "A - H".to_string()),
        Some(b'i'..=b'p' | b'I'..=b'P') => (2, "name_ip".to_string(), "I - P".to_string()),
        Some(b'q'..=b'z' | b'Q'..=b'Z') => (3, "name_qz".to_string(), "Q - Z".to_string()),
        _ => (4, "name_other".to_string(), s.grp_other.to_string()),
    }
}

fn classify_modified(
    modified_unix_secs: Option<i64>,
    s: &UiStrings,
    b: CalendarBounds,
) -> (u8, String, String) {
    let Some(ts) = modified_unix_secs else {
        return (9, "mod_none".to_string(), s.grp_unspecified.to_string());
    };

    if ts >= b.today_start {
        (0, "mod_today".to_string(), s.grp_today.to_string())
    } else if ts >= b.yesterday_start {
        (1, "mod_yesterday".to_string(), s.grp_yesterday.to_string())
    } else if ts >= b.this_week_start {
        (
            2,
            "mod_this_week".to_string(),
            s.grp_earlier_week.to_string(),
        )
    } else if ts >= b.last_week_start {
        (3, "mod_last_week".to_string(), s.grp_last_week.to_string())
    } else if ts >= b.this_month_start {
        (
            4,
            "mod_this_month".to_string(),
            s.grp_earlier_month.to_string(),
        )
    } else if ts >= b.last_month_start {
        (
            5,
            "mod_last_month".to_string(),
            s.grp_last_month.to_string(),
        )
    } else if ts >= b.this_year_start {
        (
            6,
            "mod_this_year".to_string(),
            s.grp_earlier_year.to_string(),
        )
    } else {
        (7, "mod_older".to_string(), s.grp_older.to_string())
    }
}

fn classify_kind(entry: &FileEntry, s: &UiStrings) -> (u8, String, String) {
    if entry.is_dir() {
        return (0, "kind_dir".to_string(), s.type_folder.to_string());
    }
    if entry.extension.is_empty() {
        return (2, "kind_file".to_string(), s.type_file.to_string());
    }
    let ext_up = entry.extension.to_ascii_uppercase();
    (
        1,
        format!("kind_{}", entry.extension),
        s.file_type_with_ext(&ext_up),
    )
}

fn classify_size(entry: &FileEntry, s: &UiStrings) -> (u8, String, String) {
    let Some(bytes) = entry.size else {
        return (0, "sz_none".to_string(), s.grp_unspecified.to_string());
    };
    const KB16: u64 = 16 * 1024;
    const MB1: u64 = 1024 * 1024;
    const MB128: u64 = 128 * MB1;
    const GB1: u64 = 1024 * MB1;

    if bytes == 0 {
        (1, "sz_empty".to_string(), s.grp_size_empty.to_string())
    } else if bytes <= KB16 {
        (2, "sz_tiny".to_string(), s.grp_size_tiny.to_string())
    } else if bytes <= MB1 {
        (3, "sz_small".to_string(), s.grp_size_small.to_string())
    } else if bytes <= MB128 {
        (4, "sz_med".to_string(), s.grp_size_medium.to_string())
    } else if bytes <= GB1 {
        (5, "sz_large".to_string(), s.grp_size_large.to_string())
    } else {
        (6, "sz_huge".to_string(), s.grp_size_huge.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rs_explorer_core::entry::{EntryAttributes, FileKind};
    use std::path::PathBuf;

    fn make_entry(name: &str, is_dir: bool, size: Option<u64>, mod_ts: Option<i64>) -> FileEntry {
        FileEntry::new(
            name.to_string(),
            PathBuf::from(format!(r"C:\test\{name}")),
            if is_dir {
                FileKind::Directory
            } else {
                FileKind::File
            },
            size,
            mod_ts,
            EntryAttributes::default(),
        )
    }

    #[test]
    fn groups_by_modified_size_name_and_supports_collapse() {
        let bounds = CalendarBounds::from_ymd(2027, 3, 15);
        let jan31 = CalendarBounds::from_ymd(2027, 1, 31).today_start + 3600;
        let entries = vec![
            make_entry(
                "alpha.rs",
                false,
                Some(2048),
                Some(bounds.today_start + 100),
            ),
            make_entry(
                "zeta.txt",
                false,
                Some(2_000_000),
                Some(bounds.last_month_start + 3600),
            ),
            make_entry("jan31.log", false, Some(100), Some(jan31)),
            make_entry(
                "docs",
                true,
                None,
                Some(bounds.this_year_start - 86_400 * 10),
            ),
        ];
        let vis = vec![0, 1, 2, 3];

        let rows =
            build_display_rows_at(&entries, &vis, GroupBy::Modified, &HashSet::new(), bounds);
        // Jan 31 on Mar 15 must fall in Earlier This Year (`mod_this_year`), NOT Last Month (`mod_last_month`)!
        assert!(
            rows.iter()
                .any(|r| matches!(r, DisplayRow::GroupHeader { key, count: 1, .. } if key == "mod_last_month"))
        );
        assert!(rows.iter().any(
            |r| matches!(r, DisplayRow::GroupHeader { key, count: 1, .. } if key == "mod_this_year")
        ));

        let mut collapsed = HashSet::new();
        collapsed.insert("mod_today".to_string());
        let rows_col = build_display_rows_at(&entries, &vis, GroupBy::Modified, &collapsed, bounds);
        assert_eq!(rows_col.len(), rows.len() - 1);

        let sz_rows = build_display_rows_at(&entries, &vis, GroupBy::Size, &HashSet::new(), bounds);
        assert!(
            sz_rows
                .iter()
                .any(|r| matches!(r, DisplayRow::GroupHeader { key, .. } if key == "sz_tiny"))
        );
        assert!(
            sz_rows
                .iter()
                .any(|r| matches!(r, DisplayRow::GroupHeader { key, .. } if key == "sz_med"))
        );

        let name_rows =
            build_display_rows_at(&entries, &vis, GroupBy::Name, &HashSet::new(), bounds);
        assert!(
            name_rows
                .iter()
                .any(|r| matches!(r, DisplayRow::GroupHeader { key, .. } if key == "name_ah"))
        );
        assert!(
            name_rows
                .iter()
                .any(|r| matches!(r, DisplayRow::GroupHeader { key, .. } if key == "name_qz"))
        );
    }
}
