use std::path::Path;

use gpui::{Context, ScrollStrategy, point, px};
use rs_explorer_core::config::{AppConfig, FolderViewPref};
use rs_explorer_core::loader::DirectoryLoader;
use rs_explorer_view::{DisplayRow, ExplorerWorkspace, TabLocation, build_display_rows};

use crate::explorer_view::ExplorerApp;

/// Map canonical Windows Shell namespace CLSID strings (resolved from `.lnk` PIDLs) to native
/// internal `rs-explorer` virtual tabs so shortcuts like `此电脑.lnk` never launch `explorer.exe`.
fn virtual_location_from_clsid(path: &Path) -> Option<TabLocation> {
    let s = path.to_string_lossy().to_ascii_lowercase();
    if s.contains("{20d04fe0-3aea-1069-a2d8-08002b30309d}") {
        Some(TabLocation::ThisPc)
    } else if s.contains("{f874310e-b6b7-47dc-bc84-b9e6b38f5903}")
        || s.contains("{679f85cb-0220-4080-b29b-5540cc05aab6}")
    {
        Some(TabLocation::Home)
    } else if s.contains("{f02c1a0d-be21-4350-88b0-7367fc96ef3c}")
        || s.contains("{208d2c60-3aea-1069-a2d7-08002b30309d}")
    {
        Some(TabLocation::Network)
    } else if s.contains("{b2b4a4d1-2754-4140-a2eb-9a76d9d7cdc6}") {
        Some(TabLocation::Linux)
    } else {
        None
    }
}

/// Restore previously open directory tabs on startup unless an explicit CLI path was passed.
pub(crate) fn restore_startup_tabs(
    workspace: &mut ExplorerWorkspace,
    loader: &DirectoryLoader,
    config: &AppConfig,
    has_cli_arg: bool,
) -> bool {
    let mut restored_any = false;
    if !has_cli_arg && config.restore_tabs_on_startup && !config.saved_tabs.is_empty() {
        for dir in &config.saved_tabs {
            let tid = workspace.open_tab(dir.clone());
            let g = loader.request_load(tid, dir.clone());
            workspace.active_tab_mut().begin_refresh(g);
            restored_any = true;
        }
        if restored_any && workspace.tabs().len() > 1 {
            let _ = workspace.close_tab(0);
        }
        if restored_any
            && let Some(ref last) = config.last_path
            && let Some(ix) = workspace
                .tabs()
                .iter()
                .position(|t| t.location.directory_path() == Some(last.as_path()))
        {
            workspace.switch_tab(ix);
        }
    }
    restored_any
}

impl ExplorerApp {
    /// Save the active directory's view, sort, and grouping preferences (ShellBags-style).
    pub(crate) fn record_current_folder_view(&mut self) {
        let TabLocation::Directory(ref dir) = self.workspace.active_tab().location else {
            return;
        };
        let tab = self.workspace.active_tab();
        let pref = FolderViewPref {
            view_mode: self.config.view_mode,
            sort_column: tab.sort_column,
            sort_direction: tab.sort_direction,
            group_by: self.config.group_by,
        };
        self.config.record_folder_view(dir, pref);
    }

    /// Restore remembered per-directory view, sort, and grouping preferences when entering `dir`.
    pub(crate) fn apply_folder_view_pref(&mut self, dir: &Path) {
        let Some(pref) = self.config.folder_view_for(dir) else {
            return;
        };
        self.config.view_mode = pref.view_mode;
        if self.config.group_by != pref.group_by {
            self.config.group_by = pref.group_by;
            self.collapsed_groups.clear();
        }
        let tab = self.workspace.active_tab_mut();
        if tab.sort_column != pref.sort_column || tab.sort_direction != pref.sort_direction {
            tab.sort_column = pref.sort_column;
            tab.sort_direction = pref.sort_direction;
            tab.rebuild_view(true);
        }
    }

    /// Invalidate cached sidebar/autocomplete child listings and reload currently expanded dirs.
    pub(crate) fn invalidate_and_reload_tree_cache(&mut self) {
        self.tree_generation = self.tree_generation.wrapping_add(1);
        self.tree_children_cache.clear();
        let show_h = self.workspace.show_hidden;
        let show_sh = self.workspace.show_super_hidden;
        for dir in self.expanded_tree_dirs.iter().cloned().collect::<Vec<_>>() {
            self.loader
                .request_tree_children(self.tree_generation, dir, show_h, show_sh);
        }
    }

    /// Move selection along the actual grouped `DisplayRow` visual order (skipping group headers
    /// and collapsed groups) and scroll the `uniform_list` to the exact display slot.
    /// Move keyboard focus along visible (expanded) grouped `DisplayRow` items, supporting plain
    /// replace, `Shift` range extend, and `Ctrl` focus-only movement without landing on collapsed rows.
    pub(crate) fn move_grouped_focus(
        &mut self,
        delta: isize,
        jump_edge: Option<bool>,
        extend: bool,
        keep_selection: bool,
    ) -> bool {
        let tab = self.workspace.active_tab();
        let rows = build_display_rows(
            &tab.all_entries,
            &tab.visible_indices,
            self.config.group_by,
            &self.collapsed_groups,
        );
        let visual: Vec<(usize, usize)> = rows
            .iter()
            .enumerate()
            .filter_map(|(slot, r)| match r {
                DisplayRow::Entry { visible_row } => Some((slot, *visible_row)),
                DisplayRow::GroupHeader { .. } => None,
            })
            .collect();
        if visual.is_empty() {
            return false;
        }
        let cur_pos = tab
            .focused_index
            .and_then(|f| visual.iter().position(|&(_, vr)| vr == f));
        let next_pos = match jump_edge {
            Some(false) => 0,
            Some(true) => visual.len() - 1,
            None => match cur_pos {
                Some(pos) => (pos as isize + delta).clamp(0, (visual.len() - 1) as isize) as usize,
                None => {
                    if delta >= 0 {
                        0
                    } else {
                        visual.len() - 1
                    }
                }
            },
        };
        let (target_slot, target_vis) = visual[next_pos];
        let tab_mut = self.workspace.active_tab_mut();
        if keep_selection {
            tab_mut.focused_index = Some(target_vis);
            self.list_scroll_handle
                .scroll_to_item(target_slot, ScrollStrategy::Nearest);
            return true;
        }
        if extend {
            let anchor_pos = tab_mut
                .anchor_index
                .and_then(|a| visual.iter().position(|&(_, vr)| vr == a))
                .or(cur_pos)
                .unwrap_or(next_pos);
            let (lo, hi) = if anchor_pos <= next_pos {
                (anchor_pos, next_pos)
            } else {
                (next_pos, anchor_pos)
            };
            tab_mut.selected_paths.clear();
            for &(_, vr) in &visual[lo..=hi] {
                if let Some(e) = tab_mut.visible_entry(vr) {
                    tab_mut.selected_paths.insert(e.path.clone());
                }
            }
            let anchor_in_visual = tab_mut
                .anchor_index
                .is_some_and(|a| visual.iter().any(|&(_, vr)| vr == a));
            if !anchor_in_visual {
                tab_mut.anchor_index = Some(visual[anchor_pos].1);
            }
        } else {
            tab_mut.selected_paths.clear();
            if let Some(e) = tab_mut.visible_entry(target_vis) {
                tab_mut.selected_paths.insert(e.path.clone());
            }
            tab_mut.anchor_index = Some(target_vis);
        }
        tab_mut.focused_index = Some(target_vis);
        self.list_scroll_handle
            .scroll_to_item(target_slot, ScrollStrategy::Nearest);
        true
    }

    /// Map a logical `visible_row` to its actual grouped `uniform_list` display slot.
    #[must_use]
    pub(crate) fn grouped_slot_for_visible_row(&self, visible_row: usize) -> Option<usize> {
        let tab = self.workspace.active_tab();
        let rows = build_display_rows(
            &tab.all_entries,
            &tab.visible_indices,
            self.config.group_by,
            &self.collapsed_groups,
        );
        rows.iter()
            .position(|r| matches!(r, DisplayRow::Entry { visible_row: vr } if *vr == visible_row))
    }

    /// Scroll the horizontal `ViewMode::List` surface so the column holding `row` is in view.
    pub(crate) fn scroll_list_mode_to_row(&self, row: usize) {
        let rows_per_col = self.drag.list_rows_per_col.max(1);
        let col = row / rows_per_col;
        let col_x0 = 16.0 + (col as f32) * 244.0;
        let col_x1 = col_x0 + 232.0;
        let handle = &self.drag.list_col_scroll_handle;
        let vp_w = f32::from(handle.bounds().size.width);
        if vp_w <= 1.0 {
            return;
        }
        let cur_scroll = f32::from(-handle.offset().x).max(0.0);
        let max_scroll = f32::from(handle.max_offset().x).max(0.0);
        let next_scroll = if col_x0 < cur_scroll {
            (col_x0 - 16.0).max(0.0)
        } else if col_x1 > cur_scroll + vp_w {
            (col_x1 - vp_w + 16.0).clamp(0.0, max_scroll)
        } else {
            return;
        };
        handle.set_offset(point(px(-next_scroll), px(0.0)));
    }

    /// Apply a resolved `.lnk` folder navigation strictly to the originating tab if it still
    /// points to the same location (`None` = virtual location like Home; `Some(dir)` = physical dir).
    pub(crate) fn apply_pending_lnk_nav(
        &mut self,
        src_tab_id: u64,
        expected_dir: Option<std::path::PathBuf>,
        target_dir: std::path::PathBuf,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let matches_loc =
            |loc: &TabLocation| loc.directory_path().map(Path::to_path_buf) == expected_dir;
        let virtual_loc = virtual_location_from_clsid(&target_dir);
        if self.workspace.active_tab().id == src_tab_id
            && matches_loc(&self.workspace.active_tab().location)
        {
            if let Some(loc) = virtual_loc {
                self.navigate_location(loc, window, cx);
            } else {
                self.navigate_active_tab(target_dir, window, cx);
            }
        } else if let Some(tab) = self.workspace.tab_by_id_mut(src_tab_id)
            && matches_loc(&tab.location)
        {
            if let Some(loc) = virtual_loc {
                tab.navigate_location(loc, 0);
            } else {
                let gen_id = self.loader.request_load(src_tab_id, target_dir.clone());
                tab.navigate_to(target_dir, gen_id);
            }
        }
    }

    /// Auto-expand ancestor tree nodes in the left navigation pane to reveal the active directory.
    pub fn sync_sidebar_expand_to_current(&mut self) {
        if !self.config.expand_to_current_folder {
            return;
        }
        let TabLocation::Directory(ref raw_path) = self.workspace.active_tab().location else {
            return;
        };
        let target: std::path::PathBuf = if let Some((zip_file, _)) =
            rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(raw_path)
        {
            match zip_file.parent() {
                Some(p) => p.to_path_buf(),
                None => return,
            }
        } else {
            raw_path.clone()
        };
        let mut ancestors: Vec<std::path::PathBuf> =
            target.ancestors().map(std::path::PathBuf::from).collect();
        ancestors.reverse();
        if ancestors.is_empty() {
            return;
        }
        self.this_pc_expanded = true;
        for dir in ancestors {
            if dir.as_os_str().is_empty() {
                continue;
            }
            self.expanded_tree_dirs.insert(dir.clone());
            if !self.tree_children_cache.contains_key(&dir) {
                self.loader.request_tree_children(
                    self.tree_generation,
                    dir,
                    self.workspace.show_hidden,
                    self.workspace.show_super_hidden,
                );
            }
        }
    }

    pub fn toggle_expand_to_current_folder(&mut self, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        self.config.expand_to_current_folder = !self.config.expand_to_current_folder;
        self.config.expand_to_current_folder_override = Some(self.config.expand_to_current_folder);
        if self.config.expand_to_current_folder {
            self.sync_sidebar_expand_to_current();
        }
        self.persist_config();
        cx.notify();
    }

    /// Record a submitted deep search query into persisted history.
    pub(crate) fn record_search_history(&mut self, query: &str) {
        self.config.push_search_history(query);
        self.persist_config();
    }

    /// Clear all persisted search history entries.
    pub fn clear_search_history(&mut self, cx: &mut Context<Self>) {
        if !self.config.search_history.is_empty() {
            self.config.search_history.clear();
            self.persist_config();
            cx.notify();
        }
    }
}
