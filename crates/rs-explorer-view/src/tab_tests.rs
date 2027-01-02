use super::*;
use rs_explorer_core::entry::{EntryAttributes, FileKind};

fn make_entry(name: &str, is_dir: bool, hidden: bool, size: u64) -> FileEntry {
    FileEntry::new(
        name.to_string(),
        PathBuf::from(format!(r"C:\test\{name}")),
        if is_dir {
            FileKind::Directory
        } else {
            FileKind::File
        },
        if is_dir { None } else { Some(size) },
        Some(1_700_000_000),
        EntryAttributes {
            hidden,
            ..Default::default()
        },
    )
}

#[test]
fn mode_and_generation_isolation_prevent_cross_engine_contamination() {
    let mut tab = TabState::new(
        1,
        PathBuf::from(r"C:\"),
        false,
        SortColumn::Name,
        SortDirection::Asc,
    );
    tab.begin_deep_search("rs".to_string(), 1);
    assert!(!tab.accept_batch(1, false, vec![make_entry("dir_leak.txt", false, false, 10)]));
    assert_eq!(tab.visible_len(), 0);
    assert!(tab.accept_batch(1, true, vec![make_entry("hit.rs", false, false, 20)]));
    assert_eq!(tab.visible_len(), 1);
}

#[test]
fn resorting_preserves_focused_and_anchor_entry_by_path() {
    let mut tab = TabState::new(
        1,
        PathBuf::from(r"C:\test"),
        false,
        SortColumn::Name,
        SortDirection::Asc,
    );
    tab.begin_refresh(1);
    tab.accept_batch(
        1,
        false,
        vec![
            make_entry("alpha.txt", false, false, 10),
            make_entry("zeta.txt", false, false, 20),
        ],
    );
    tab.finish_load(1, false, 1, false);
    tab.select_row(0, SelectionMode::Replace);
    assert_eq!(
        tab.focused_entry().map(|e| e.name.as_str()),
        Some("alpha.txt")
    );

    tab.toggle_sort(SortColumn::Name);
    assert_eq!(tab.focused_index, Some(1));
    assert_eq!(tab.anchor_index, Some(1));
    assert_eq!(
        tab.focused_entry().map(|e| e.name.as_str()),
        Some("alpha.txt")
    );
}

#[test]
fn range_selection_and_pinyin_jump_work_as_expected() {
    let mut tab = TabState::new(
        1,
        PathBuf::from(r"C:\test"),
        false,
        SortColumn::Name,
        SortDirection::Asc,
    );
    tab.begin_refresh(1);
    tab.accept_batch(
        1,
        false,
        vec![
            make_entry("文档", true, false, 0),
            make_entry("alpha.txt", false, false, 10),
            make_entry(".secret", false, true, 5),
            make_entry("beta.txt", false, false, 20),
        ],
    );
    tab.finish_load(1, false, 2, false);
    assert_eq!(tab.visible_len(), 3);
    assert_eq!(tab.jump_to_prefix("w"), Some(0));
    tab.select_row(0, SelectionMode::Replace);
    tab.select_row(2, SelectionMode::Range);
    assert_eq!(tab.selected_entries().len(), 3);
}

#[test]
fn history_navigation_tracks_back_forward_and_virtual_locations() {
    let mut tab = TabState::new_at(
        1,
        TabLocation::Home,
        PathBuf::from(r"C:\"),
        false,
        SortColumn::Name,
        SortDirection::Asc,
    );
    assert!(tab.is_virtual());
    assert!(!tab.can_go_up());

    tab.navigate_location(TabLocation::ThisPc, 1);
    assert!(tab.can_go_up());
    tab.navigate_to(PathBuf::from(r"C:\Users"), 2);
    tab.navigate_to(PathBuf::from(r"C:\Users\Contoso"), 3);

    assert_eq!(tab.go_back(4), Some(PathBuf::from(r"C:\Users")));
    assert_eq!(tab.go_forward(5), Some(PathBuf::from(r"C:\Users\Contoso")));
    assert_eq!(tab.go_up(6), Some(PathBuf::from(r"C:\Users")));
    assert_eq!(
        tab.go_back_location(7),
        Some(TabLocation::Directory(PathBuf::from(r"C:\Users\Contoso")))
    );
    assert_eq!(
        tab.go_back_location(8),
        Some(TabLocation::Directory(PathBuf::from(r"C:\Users")))
    );
    assert_eq!(tab.go_back_location(9), Some(TabLocation::ThisPc));
    assert_eq!(tab.go_back_location(10), Some(TabLocation::Home));
}
