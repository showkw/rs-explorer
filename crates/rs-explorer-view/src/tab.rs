use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rs_explorer_core::entry::FileEntry;
use rs_explorer_core::sort::{SortColumn, SortDirection, entry_matches_query, sort_entries};

use crate::breadcrumb::parent_directory;

/// Selection gesture modifier mirroring standard Windows Explorer list behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Replace,
    Toggle,
    Range,
}

/// Active content mode of a single tab, separating normal directory loads from deep searches
/// so switching tabs never drops or mixes results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabContentMode {
    Directory,
    DeepSearch { query: String, used_mft: bool },
}

/// Complete headless state machine for a single Explorer tab.
#[derive(Debug, Clone)]
pub struct TabState {
    pub id: u64,
    pub current_path: PathBuf,
    pub back_stack: Vec<PathBuf>,
    pub forward_stack: Vec<PathBuf>,
    pub all_entries: Vec<FileEntry>,
    pub visible_indices: Vec<usize>,
    pub selected_paths: HashSet<PathBuf>,
    pub anchor_index: Option<usize>,
    pub focused_index: Option<usize>,
    pub filter_query: String,
    pub show_hidden: bool,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub content_mode: TabContentMode,
    pub active_generation: u64,
    pub is_loading: bool,
    pub last_elapsed_ms: Option<u64>,
    pub error_message: Option<String>,
}

impl TabState {
    #[must_use]
    pub fn new(
        id: u64,
        initial_path: PathBuf,
        show_hidden: bool,
        sort_column: SortColumn,
        sort_direction: SortDirection,
    ) -> Self {
        Self {
            id,
            current_path: initial_path,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            all_entries: Vec::new(),
            visible_indices: Vec::new(),
            selected_paths: HashSet::new(),
            anchor_index: None,
            focused_index: None,
            filter_query: String::new(),
            show_hidden,
            sort_column,
            sort_direction,
            content_mode: TabContentMode::Directory,
            active_generation: 0,
            is_loading: false,
            last_elapsed_ms: None,
            error_message: None,
        }
    }

    #[must_use]
    pub fn is_deep_search(&self) -> bool {
        matches!(self.content_mode, TabContentMode::DeepSearch { .. })
    }

    #[must_use]
    pub fn deep_search_query(&self) -> Option<&str> {
        match &self.content_mode {
            TabContentMode::DeepSearch { query, .. } => Some(query.as_str()),
            TabContentMode::Directory => None,
        }
    }

    /// Concise tab title matching Windows File Explorer (folder name or drive letter).
    #[must_use]
    pub fn title(&self) -> String {
        if let Some(name) = self.current_path.file_name() {
            let s = name.to_string_lossy();
            if !s.is_empty() {
                return s.into_owned();
            }
        }
        self.current_path.to_string_lossy().into_owned()
    }

    /// Navigate to a new directory, pushing the previous path onto back history.
    pub fn navigate_to(&mut self, target: PathBuf, generation: u64) {
        if self.current_path != target {
            self.back_stack.push(self.current_path.clone());
            self.forward_stack.clear();
            self.current_path = target;
        }
        self.content_mode = TabContentMode::Directory;
        self.reset_for_load(generation, true);
    }

    pub fn go_back(&mut self, next_generation: u64) -> Option<PathBuf> {
        let prev = self.back_stack.pop()?;
        self.forward_stack.push(self.current_path.clone());
        self.current_path = prev.clone();
        self.content_mode = TabContentMode::Directory;
        self.reset_for_load(next_generation, true);
        Some(prev)
    }

    pub fn go_forward(&mut self, next_generation: u64) -> Option<PathBuf> {
        let next = self.forward_stack.pop()?;
        self.back_stack.push(self.current_path.clone());
        self.current_path = next.clone();
        self.content_mode = TabContentMode::Directory;
        self.reset_for_load(next_generation, true);
        Some(next)
    }

    pub fn go_up(&mut self, next_generation: u64) -> Option<PathBuf> {
        let parent = parent_directory(&self.current_path)?;
        self.navigate_to(parent.clone(), next_generation);
        Some(parent)
    }

    /// Reload the current folder while keeping the active filter query intact.
    pub fn begin_refresh(&mut self, next_generation: u64) {
        self.content_mode = TabContentMode::Directory;
        self.reset_for_load(next_generation, false);
    }

    /// Enter per-tab deep search mode with a dedicated process-unique generation.
    pub fn begin_deep_search(&mut self, query: String, search_generation: u64) {
        self.content_mode = TabContentMode::DeepSearch {
            query,
            used_mft: false,
        };
        self.reset_for_load(search_generation, true);
    }

    fn reset_for_load(&mut self, generation: u64, clear_filter: bool) {
        self.active_generation = generation;
        self.all_entries.clear();
        self.visible_indices.clear();
        self.selected_paths.clear();
        self.anchor_index = None;
        self.focused_index = None;
        if clear_filter {
            self.filter_query.clear();
        }
        self.is_loading = true;
        self.error_message = None;
    }

    /// Append a streamed batch only if both `generation` and `from_search` match active mode.
    pub fn accept_batch(
        &mut self,
        generation: u64,
        from_search: bool,
        mut entries: Vec<FileEntry>,
    ) -> bool {
        if generation != self.active_generation || from_search != self.is_deep_search() {
            return false;
        }
        self.all_entries.append(&mut entries);
        self.rebuild_view(false);
        true
    }

    /// Mark streaming load or deep search complete, applying final deterministic sort.
    pub fn finish_load(
        &mut self,
        generation: u64,
        from_search: bool,
        elapsed_ms: u64,
        used_mft: bool,
    ) -> bool {
        if generation != self.active_generation || from_search != self.is_deep_search() {
            return false;
        }
        if let TabContentMode::DeepSearch {
            used_mft: ref mut flag,
            ..
        } = self.content_mode
        {
            *flag = used_mft;
        }
        self.is_loading = false;
        self.last_elapsed_ms = Some(elapsed_ms);
        self.rebuild_view(true);
        true
    }

    pub fn fail_load(&mut self, generation: u64, from_search: bool, message: String) -> bool {
        if generation != self.active_generation || from_search != self.is_deep_search() {
            return false;
        }
        self.is_loading = false;
        self.error_message = Some(message);
        true
    }

    pub fn toggle_sort(&mut self, column: SortColumn) {
        if self.sort_column == column {
            self.sort_direction = self.sort_direction.toggled();
        } else {
            self.sort_column = column;
            self.sort_direction = SortDirection::Asc;
        }
        self.rebuild_view(true);
    }

    pub fn set_filter_query(&mut self, query: String) {
        if self.filter_query == query {
            return;
        }
        self.filter_query = query;
        self.rebuild_view(false);
    }

    pub fn set_show_hidden(&mut self, show_hidden: bool) {
        if self.show_hidden == show_hidden {
            return;
        }
        self.show_hidden = show_hidden;
        self.rebuild_view(false);
    }

    /// Re-sort (when requested) and recompute filtered `visible_indices`, keeping focus and
    /// Shift-selection anchor pinned to their logical paths rather than stale row indices.
    pub fn rebuild_view(&mut self, resort: bool) {
        let focused_path = self
            .focused_index
            .and_then(|r| self.visible_entry(r).map(|e| e.path.clone()));
        let anchor_path = self
            .anchor_index
            .and_then(|r| self.visible_entry(r).map(|e| e.path.clone()));

        if resort {
            sort_entries(&mut self.all_entries, self.sort_column, self.sort_direction);
        }

        let query_lower = self.filter_query.trim().to_lowercase();
        self.visible_indices.clear();
        self.visible_indices.reserve(self.all_entries.len());

        for (idx, entry) in self.all_entries.iter().enumerate() {
            if !self.show_hidden && entry.attributes.hidden {
                continue;
            }
            if !entry_matches_query(entry, &query_lower) {
                continue;
            }
            self.visible_indices.push(idx);
        }

        self.focused_index = focused_path
            .as_deref()
            .and_then(|p| self.find_visible_row(p))
            .or_else(|| {
                self.focused_index.and_then(|old| {
                    self.visible_indices
                        .len()
                        .checked_sub(1)
                        .map(|max| old.min(max))
                })
            });

        self.anchor_index = anchor_path
            .as_deref()
            .and_then(|p| self.find_visible_row(p));
    }

    fn find_visible_row(&self, target: &Path) -> Option<usize> {
        self.visible_indices
            .iter()
            .position(|&idx| self.all_entries.get(idx).is_some_and(|e| e.path == target))
    }

    #[inline]
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.visible_indices.len()
    }

    #[inline]
    #[must_use]
    pub fn visible_entry(&self, row: usize) -> Option<&FileEntry> {
        let idx = *self.visible_indices.get(row)?;
        self.all_entries.get(idx)
    }

    #[must_use]
    pub fn is_selected(&self, path: &Path) -> bool {
        self.selected_paths.contains(path)
    }

    pub fn select_row(&mut self, row: usize, mode: SelectionMode) {
        let Some(entry_path) = self.visible_entry(row).map(|e| e.path.clone()) else {
            return;
        };
        match mode {
            SelectionMode::Replace => {
                self.selected_paths.clear();
                self.selected_paths.insert(entry_path);
                self.anchor_index = Some(row);
                self.focused_index = Some(row);
            }
            SelectionMode::Toggle => {
                if !self.selected_paths.remove(&entry_path) {
                    self.selected_paths.insert(entry_path);
                }
                self.anchor_index = Some(row);
                self.focused_index = Some(row);
            }
            SelectionMode::Range => {
                let anchor = self.anchor_index.unwrap_or(row);
                let (lo, hi) = if anchor <= row {
                    (anchor, row)
                } else {
                    (row, anchor)
                };
                self.selected_paths.clear();
                for r in lo..=hi {
                    if let Some(p) = self.visible_entry(r).map(|e| e.path.clone()) {
                        self.selected_paths.insert(p);
                    }
                }
                self.focused_index = Some(row);
            }
        }
    }

    pub fn select_all(&mut self) {
        self.selected_paths.clear();
        for &idx in &self.visible_indices {
            if let Some(entry) = self.all_entries.get(idx) {
                self.selected_paths.insert(entry.path.clone());
            }
        }
    }

    pub fn move_focus(&mut self, delta: isize, extend_selection: bool) -> Option<usize> {
        let len = self.visible_indices.len();
        if len == 0 {
            return None;
        }
        let target = match self.focused_index {
            Some(cur) => (cur as isize + delta).clamp(0, (len - 1) as isize) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    len - 1
                }
            }
        };
        let mode = if extend_selection {
            SelectionMode::Range
        } else {
            SelectionMode::Replace
        };
        self.select_row(target, mode);
        Some(target)
    }

    pub fn jump_to_prefix(&mut self, prefix: &str) -> Option<usize> {
        let needle = prefix.trim().to_lowercase();
        if needle.is_empty() || self.visible_indices.is_empty() {
            return None;
        }
        let len = self.visible_indices.len();
        let start = self.focused_index.map_or(0, |cur| (cur + 1) % len);
        for offset in 0..len {
            let row = (start + offset) % len;
            if let Some(entry) = self.visible_entry(row)
                && (entry.name_lower.starts_with(&needle)
                    || entry.pinyin_initials.starts_with(&needle))
            {
                self.select_row(row, SelectionMode::Replace);
                return Some(row);
            }
        }
        None
    }

    #[must_use]
    pub fn selected_entries(&self) -> Vec<&FileEntry> {
        self.visible_indices
            .iter()
            .filter_map(|&idx| self.all_entries.get(idx))
            .filter(|e| self.selected_paths.contains(&e.path))
            .collect()
    }

    #[must_use]
    pub fn focused_entry(&self) -> Option<&FileEntry> {
        self.focused_index.and_then(|row| self.visible_entry(row))
    }

    #[must_use]
    pub fn can_go_back(&self) -> bool {
        !self.back_stack.is_empty()
    }

    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        !self.forward_stack.is_empty()
    }

    #[must_use]
    pub fn can_go_up(&self) -> bool {
        parent_directory(&self.current_path).is_some()
    }
}

#[cfg(test)]
mod tests {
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
        // Directory batch carrying the same numeric generation must be rejected in deep search mode.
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

        tab.toggle_sort(SortColumn::Name); // Switch to Desc: zeta.txt is now row 0, alpha.txt is row 1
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
    fn history_navigation_tracks_back_forward_and_up() {
        let mut tab = TabState::new(
            1,
            PathBuf::from(r"C:\"),
            false,
            SortColumn::Name,
            SortDirection::Asc,
        );
        tab.navigate_to(PathBuf::from(r"C:\Users"), 1);
        tab.navigate_to(PathBuf::from(r"C:\Users\showkw"), 2);
        assert_eq!(tab.go_back(3), Some(PathBuf::from(r"C:\Users")));
        assert_eq!(tab.go_forward(4), Some(PathBuf::from(r"C:\Users\showkw")));
        assert_eq!(tab.go_up(5), Some(PathBuf::from(r"C:\Users")));
    }
}
