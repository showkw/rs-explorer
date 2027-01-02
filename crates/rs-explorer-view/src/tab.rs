use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rs_explorer_core::entry::FileEntry;
use rs_explorer_core::search::SearchEngineKind;
use rs_explorer_core::sort::{SortColumn, SortDirection, sort_entries};

use crate::breadcrumb::parent_directory;
use crate::location::TabLocation;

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
    DeepSearch {
        query: String,
        used_mft: bool,
        engine: SearchEngineKind,
    },
}

/// Complete headless state machine for a single Explorer tab.
#[derive(Debug, Clone)]
pub struct TabState {
    pub id: u64,
    pub location: TabLocation,
    pub current_path: PathBuf,
    pub back_stack: Vec<TabLocation>,
    pub forward_stack: Vec<TabLocation>,
    pub all_entries: Vec<FileEntry>,
    pub visible_indices: Vec<usize>,
    pub selected_paths: HashSet<PathBuf>,
    pub anchor_index: Option<usize>,
    pub focused_index: Option<usize>,
    pub filter_query: String,
    pub show_hidden: bool,
    pub show_super_hidden: bool,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub content_mode: TabContentMode,
    pub active_generation: u64,
    /// Authoritative `.zip` archive root set by background `DirectoryLoader` (zero UI-thread I/O).
    pub active_zip_root: Option<PathBuf>,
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
        Self::new_at(
            id,
            TabLocation::Directory(initial_path.clone()),
            initial_path,
            show_hidden,
            sort_column,
            sort_direction,
        )
    }

    #[must_use]
    pub fn new_at(
        id: u64,
        location: TabLocation,
        fallback_dir: PathBuf,
        show_hidden: bool,
        sort_column: SortColumn,
        sort_direction: SortDirection,
    ) -> Self {
        let current_path = location
            .directory_path()
            .map_or(fallback_dir, Path::to_path_buf);
        Self {
            id,
            location,
            current_path,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            all_entries: Vec::new(),
            visible_indices: Vec::new(),
            selected_paths: HashSet::new(),
            anchor_index: None,
            focused_index: None,
            filter_query: String::new(),
            show_hidden,
            show_super_hidden: false,
            sort_column,
            sort_direction,
            content_mode: TabContentMode::Directory,
            active_generation: 0,
            active_zip_root: None,
            is_loading: false,
            last_elapsed_ms: None,
            error_message: None,
        }
    }

    #[must_use]
    pub const fn is_virtual(&self) -> bool {
        self.location.is_virtual()
    }

    #[must_use]
    pub fn peek_back(&self) -> Option<&TabLocation> {
        self.back_stack.last()
    }

    #[must_use]
    pub fn peek_forward(&self) -> Option<&TabLocation> {
        self.forward_stack.last()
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

    /// Concise tab title matching Windows File Explorer (Home / This PC / folder name / drive).
    #[must_use]
    pub fn title(&self) -> String {
        self.location.title()
    }

    /// Navigate to a virtual or physical location, pushing the previous location onto back history.
    pub fn navigate_location(&mut self, target: TabLocation, generation: u64) {
        if self.location != target {
            self.back_stack.push(self.location.clone());
            self.forward_stack.clear();
            self.apply_location(target);
        }
        self.content_mode = TabContentMode::Directory;
        self.reset_for_location(generation, true);
    }

    /// Navigate to a new directory, pushing the previous location onto back history.
    pub fn navigate_to(&mut self, target: PathBuf, generation: u64) {
        self.navigate_location(TabLocation::Directory(target), generation);
    }

    pub fn go_back_location(&mut self, next_generation: u64) -> Option<TabLocation> {
        let prev = self.back_stack.pop()?;
        self.forward_stack.push(self.location.clone());
        self.apply_location(prev.clone());
        self.content_mode = TabContentMode::Directory;
        self.reset_for_location(next_generation, true);
        Some(prev)
    }

    pub fn go_forward_location(&mut self, next_generation: u64) -> Option<TabLocation> {
        let next = self.forward_stack.pop()?;
        self.back_stack.push(self.location.clone());
        self.apply_location(next.clone());
        self.content_mode = TabContentMode::Directory;
        self.reset_for_location(next_generation, true);
        Some(next)
    }

    pub fn go_back(&mut self, next_generation: u64) -> Option<PathBuf> {
        match self.go_back_location(next_generation)? {
            TabLocation::Directory(path) => Some(path),
            TabLocation::Home
            | TabLocation::ThisPc
            | TabLocation::Network
            | TabLocation::Linux
            | TabLocation::Settings => None,
        }
    }

    pub fn go_forward(&mut self, next_generation: u64) -> Option<PathBuf> {
        match self.go_forward_location(next_generation)? {
            TabLocation::Directory(path) => Some(path),
            TabLocation::Home
            | TabLocation::ThisPc
            | TabLocation::Network
            | TabLocation::Linux
            | TabLocation::Settings => None,
        }
    }

    pub fn go_up(&mut self, next_generation: u64) -> Option<PathBuf> {
        let parent = parent_directory(&self.current_path)?;
        self.navigate_to(parent.clone(), next_generation);
        Some(parent)
    }

    fn apply_location(&mut self, loc: TabLocation) {
        if let TabLocation::Directory(ref path) = loc {
            self.current_path = path.clone();
        }
        self.location = loc;
    }

    fn reset_for_location(&mut self, generation: u64, clear_filter: bool) {
        self.reset_for_load(generation, clear_filter);
        if self.location.is_virtual() {
            self.is_loading = false;
            self.last_elapsed_ms = None;
        }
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
            engine: SearchEngineKind::ParallelStream,
        };
        self.reset_for_load(search_generation, true);
    }

    fn reset_for_load(&mut self, generation: u64, clear_filter: bool) {
        self.active_generation = generation;
        self.active_zip_root = None;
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

    /// Incrementally append a streamed batch in O(batch) time without re-scanning earlier entries.
    pub fn accept_batch(
        &mut self,
        generation: u64,
        from_search: bool,
        mut entries: Vec<FileEntry>,
    ) -> bool {
        if generation != self.active_generation || from_search != self.is_deep_search() {
            return false;
        }
        let start = self.all_entries.len();
        self.all_entries.append(&mut entries);
        let query_lower = self.filter_query.trim().to_lowercase();
        let parsed_query = rs_explorer_core::search::SearchQuery::parse(&query_lower);
        self.visible_indices.reserve(self.all_entries.len() - start);
        for (idx, entry) in self.all_entries.iter().enumerate().skip(start) {
            if !self.show_hidden && entry.attributes.hidden {
                continue;
            }
            if !self.show_super_hidden && entry.attributes.hidden && entry.attributes.system {
                continue;
            }
            if !rs_explorer_core::sort::entry_matches_parsed_query(entry, &parsed_query) {
                continue;
            }
            self.visible_indices.push(idx);
        }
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
        let engine = if used_mft {
            SearchEngineKind::NtfsMft
        } else {
            SearchEngineKind::ParallelStream
        };
        self.finish_load_with_engine(generation, from_search, elapsed_ms, engine)
    }

    /// Mark load or deep search complete while preserving the exact [`SearchEngineKind`].
    pub fn finish_load_with_engine(
        &mut self,
        generation: u64,
        from_search: bool,
        elapsed_ms: u64,
        engine: SearchEngineKind,
    ) -> bool {
        if generation != self.active_generation || from_search != self.is_deep_search() {
            return false;
        }
        if let TabContentMode::DeepSearch {
            used_mft: ref mut flag,
            engine: ref mut eng,
            ..
        } = self.content_mode
        {
            *flag = engine.is_indexed();
            *eng = engine;
        }
        self.is_loading = false;
        self.last_elapsed_ms = Some(elapsed_ms);
        // Preserve Flow Launcher relevance order when an indexed engine returns ranked hits.
        self.rebuild_view(!from_search || !engine.is_indexed());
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
            self.sort_direction = match column {
                SortColumn::Modified | SortColumn::Created | SortColumn::Size => {
                    SortDirection::Desc
                }
                SortColumn::Name | SortColumn::Kind => SortDirection::Asc,
            };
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
        let parsed_query = rs_explorer_core::search::SearchQuery::parse(&query_lower);
        self.visible_indices.clear();
        self.visible_indices.reserve(self.all_entries.len());

        for (idx, entry) in self.all_entries.iter().enumerate() {
            if !self.show_hidden && entry.attributes.hidden {
                continue;
            }
            // Match Windows Explorer: protected OS files (`Hidden + System`, e.g. `$Recycle.Bin`,
            // `System Volume Information`) stay hidden unless `ShowSuperHidden == 1`.
            if !self.show_super_hidden && entry.attributes.hidden && entry.attributes.system {
                continue;
            }
            if !rs_explorer_core::sort::entry_matches_parsed_query(entry, &parsed_query) {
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

    pub fn clear_selection(&mut self) {
        self.selected_paths.clear();
        self.anchor_index = None;
    }

    pub fn invert_selection(&mut self) {
        let mut next = std::collections::HashSet::with_capacity(self.visible_indices.len());
        for &idx in &self.visible_indices {
            if let Some(entry) = self.all_entries.get(idx)
                && !self.selected_paths.contains(&entry.path)
            {
                next.insert(entry.path.clone());
            }
        }
        self.selected_paths = next;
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
        self.location.parent_location().is_some()
    }
}

#[cfg(test)]
#[path = "tab_tests.rs"]
mod tests;
