use std::path::{Path, PathBuf};

use rs_explorer_core::entry::{EntryAttributes, FileEntry, FileKind};
use rs_explorer_core::i18n::{UiLocale, strings_for};
use rs_explorer_core::sort::{SortColumn, SortDirection};
use rs_explorer_view::{
    ExplorerWorkspace, SelectionMode, TabContentMode, TabLocation, normalize_user_input,
    parent_directory, parse_breadcrumbs,
};

fn item(name: &str, is_dir: bool, hidden: bool, size: Option<u64>, mtime: i64) -> FileEntry {
    FileEntry::new(
        name.to_string(),
        PathBuf::from(format!(r"C:\ws\{name}")),
        if is_dir {
            FileKind::Directory
        } else {
            FileKind::File
        },
        size,
        Some(mtime),
        EntryAttributes {
            hidden,
            ..Default::default()
        },
    )
}

/// E2E #3: Natural sort, dotted folders, Pinyin cycling jump, multi-select, focus-by-path resort,
/// multi-tab lifecycle, history stacks, and Windows/UNC breadcrumb + env var normalization.
#[test]
fn e2e_sort_pinyin_selection_history_and_multitab_workspace() {
    let mut ws = ExplorerWorkspace::new(
        PathBuf::from(r"C:\ws"),
        false,
        SortColumn::Name,
        SortDirection::Asc,
    );

    // Load mixed CJK, numbered, hidden, and dotted-folder entries into Tab 1.
    let tab = ws.active_tab_mut();
    tab.begin_refresh(10);
    tab.accept_batch(
        10,
        false,
        vec![
            item("file10.txt", false, false, Some(100), 200),
            item("file2.txt", false, false, Some(300), 100),
            item("file1.txt", false, false, Some(50), 300),
            item("文档中心", true, false, None, 150),
            item("网页素材", true, false, None, 160),
            item("v1.2.3.dir", true, false, None, 120),
            item(".hidden_cfg", false, true, Some(99), 400),
        ],
    );
    assert!(tab.finish_load(10, false, 3, false));

    // Hidden file excluded by default; folders always first; natural order for numbered files.
    assert_eq!(tab.visible_len(), 6);
    assert!(tab.visible_entry(0).unwrap().is_dir());
    assert!(tab.visible_entry(1).unwrap().is_dir());
    assert!(tab.visible_entry(2).unwrap().is_dir());
    assert_eq!(tab.visible_entry(3).unwrap().name, "file1.txt");
    assert_eq!(tab.visible_entry(4).unwrap().name, "file2.txt");
    assert_eq!(tab.visible_entry(5).unwrap().name, "file10.txt");

    // Pinyin quick jump cycles across multiple matching CJK folders ("文档中心" -> "网页素材").
    let first_hit = tab.jump_to_prefix("w").expect("first w jump");
    let first_name = tab.visible_entry(first_hit).unwrap().name.clone();
    let second_hit = tab.jump_to_prefix("w").expect("second w jump");
    let second_name = tab.visible_entry(second_hit).unwrap().name.clone();
    assert_ne!(first_name, second_name);
    assert!(first_name == "文档中心" || first_name == "网页素材");
    assert!(second_name == "文档中心" || second_name == "网页素材");

    // Focus tracking across sort flips (Size defaults to Desc on first click, matching Win11).
    tab.select_row(3, SelectionMode::Replace); // file1.txt
    assert_eq!(tab.focused_entry().unwrap().name, "file1.txt");
    tab.toggle_sort(SortColumn::Size); // Desc: folders first, then file2(300), file10(100), file1(50)
    assert_eq!(tab.focused_entry().unwrap().name, "file1.txt");
    assert_eq!(tab.focused_index, Some(5));

    // Modified sort strictly orders by timestamp across files & folders (Desc by default).
    tab.toggle_sort(SortColumn::Modified); // Desc: file1(300), file10(200), 网页素材(160), 文档中心(150), v1.2.3.dir(120), file2(100)
    assert_eq!(tab.visible_entry(0).unwrap().name, "file1.txt");
    assert_eq!(tab.visible_entry(1).unwrap().name, "file10.txt");
    assert_eq!(tab.visible_entry(2).unwrap().name, "网页素材");

    // Restore Size Desc for byte-accounting range selection test.
    tab.toggle_sort(SortColumn::Size);
    tab.select_row(3, SelectionMode::Replace); // file2.txt (300)
    tab.select_row(5, SelectionMode::Range); // file2(300) + file10(100) + file1(50) = 450
    assert_eq!(ws.status_summary().selected_count, 3);
    assert_eq!(ws.status_summary().selected_bytes, 450);

    ws.active_tab_mut().select_row(4, SelectionMode::Toggle); // deselect file10(100) -> 350
    assert_eq!(ws.status_summary().selected_count, 2);
    assert_eq!(ws.status_summary().selected_bytes, 350);

    // Global hidden toggle propagates to all tabs immediately.
    assert!(ws.toggle_hidden());
    assert_eq!(ws.active_tab().visible_len(), 7);

    // Multi-tab isolation: Tab 1 enters DeepSearch while Tab 2 navigates history independently.
    ws.active_tab_mut().begin_deep_search("wd".to_string(), 20);
    assert!(matches!(
        ws.active_tab().content_mode,
        TabContentMode::DeepSearch { .. }
    ));

    let tab2_id = ws.open_tab(PathBuf::from(r"C:\"));
    assert_eq!(ws.active_tab().id, tab2_id);
    ws.active_tab_mut()
        .navigate_to(PathBuf::from(r"C:\Users"), 21);
    ws.active_tab_mut()
        .navigate_to(PathBuf::from(r"C:\Users\Public"), 22);
    assert_eq!(
        ws.active_tab_mut().go_back(23),
        Some(PathBuf::from(r"C:\Users"))
    );
    assert_eq!(
        ws.active_tab_mut().go_forward(24),
        Some(PathBuf::from(r"C:\Users\Public"))
    );
    assert_eq!(
        ws.active_tab_mut().go_up(25),
        Some(PathBuf::from(r"C:\Users"))
    );

    // Returning to Tab 1 must preserve its DeepSearch state untouched.
    assert!(ws.switch_tab(0));
    assert_eq!(ws.active_tab().deep_search_query(), Some("wd"));

    // Closing Tab 2 keeps Tab 1 alive; closing last remaining tab signals window close (`false`).
    assert!(ws.close_tab(1));
    assert!(!ws.close_tab(0));
}

#[test]
fn e2e_breadcrumbs_and_input_normalization() {
    let local = parse_breadcrumbs(Path::new(r"d:\Code\rs-explorer\crates"));
    assert_eq!(local.len(), 4);
    assert_eq!(local[0].label, "D:");
    assert_eq!(local[0].path, PathBuf::from(r"D:\"));
    assert_eq!(local[3].label, "crates");

    let unc = parse_breadcrumbs(Path::new(r"\\fileserver\shared\2027\docs"));
    assert_eq!(unc.len(), 3);
    assert_eq!(unc[0].label, r"\\fileserver\shared");
    assert_eq!(parent_directory(Path::new(r"\\fileserver\shared")), None);
    assert_eq!(parent_directory(Path::new(r"C:\")), None);

    assert_eq!(
        normalize_user_input("  e:  ", Path::new(r"C:\")),
        PathBuf::from(r"E:\")
    );
    assert_eq!(
        normalize_user_input(r#""sub/folder""#, Path::new(r"C:\base")),
        PathBuf::from(r"C:\base\sub\folder")
    );
    if let Ok(profile) = std::env::var("USERPROFILE") {
        assert_eq!(
            normalize_user_input("%USERPROFILE%", Path::new(r"C:\")),
            PathBuf::from(profile)
        );
    }

    // Virtual Home / This PC hierarchy & OS-locale string adaptation.
    let mut home_ws = ExplorerWorkspace::new_at(
        TabLocation::Home,
        PathBuf::from(r"C:\"),
        false,
        SortColumn::Name,
        SortDirection::Asc,
    );
    assert!(home_ws.active_tab().is_virtual());
    assert_eq!(TabLocation::Home.title_for(UiLocale::ZhCn), "主文件夹");
    assert_eq!(TabLocation::Home.title_for(UiLocale::EnUs), "Home");
    assert_eq!(
        strings_for(UiLocale::EnUs).empty_folder,
        "This folder is empty."
    );
    assert_eq!(strings_for(UiLocale::ZhCn).empty_folder, "此文件夹为空。");

    home_ws
        .active_tab_mut()
        .navigate_location(TabLocation::ThisPc, 1);
    home_ws
        .active_tab_mut()
        .navigate_to(PathBuf::from(r"C:\Windows"), 2);
    assert_eq!(
        home_ws.active_tab().location.parent_location(),
        Some(TabLocation::Directory(PathBuf::from(r"C:\")))
    );
    assert_eq!(
        TabLocation::Directory(PathBuf::from(r"C:\")).parent_location(),
        Some(TabLocation::ThisPc)
    );
    assert_eq!(
        home_ws.active_tab_mut().go_back_location(3),
        Some(TabLocation::ThisPc)
    );
    assert_eq!(
        home_ws.active_tab_mut().go_back_location(4),
        Some(TabLocation::Home)
    );
}
