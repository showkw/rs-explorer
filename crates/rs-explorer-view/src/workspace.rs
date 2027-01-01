use std::path::PathBuf;

use rs_explorer_core::sort::{SortColumn, SortDirection};

use crate::location::TabLocation;
use crate::tab::TabState;

/// Aggregated status bar readout for the currently active tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusSummary {
    pub total_items: usize,
    pub selected_count: usize,
    pub selected_bytes: u64,
    pub is_loading: bool,
    pub elapsed_ms: Option<u64>,
}

/// Multi-tab Explorer container coordinating tab lifecycle and global view preferences.
#[derive(Debug, Clone)]
pub struct ExplorerWorkspace {
    tabs: Vec<TabState>,
    active_index: usize,
    next_tab_id: u64,
    pub show_hidden: bool,
    pub default_sort_column: SortColumn,
    pub default_sort_direction: SortDirection,
}

impl ExplorerWorkspace {
    #[must_use]
    pub fn new(
        initial_path: PathBuf,
        show_hidden: bool,
        sort_column: SortColumn,
        sort_direction: SortDirection,
    ) -> Self {
        Self::new_at(
            TabLocation::Directory(initial_path.clone()),
            initial_path,
            show_hidden,
            sort_column,
            sort_direction,
        )
    }

    #[must_use]
    pub fn new_at(
        location: TabLocation,
        fallback_dir: PathBuf,
        show_hidden: bool,
        sort_column: SortColumn,
        sort_direction: SortDirection,
    ) -> Self {
        let first = TabState::new_at(
            1,
            location,
            fallback_dir,
            show_hidden,
            sort_column,
            sort_direction,
        );
        Self {
            tabs: vec![first],
            active_index: 0,
            next_tab_id: 2,
            show_hidden,
            default_sort_column: sort_column,
            default_sort_direction: sort_direction,
        }
    }

    #[must_use]
    pub fn tabs(&self) -> &[TabState] {
        &self.tabs
    }

    #[must_use]
    pub fn active_index(&self) -> usize {
        self.active_index
    }

    #[must_use]
    pub fn active_tab(&self) -> &TabState {
        &self.tabs[self.active_index]
    }

    pub fn active_tab_mut(&mut self) -> &mut TabState {
        &mut self.tabs[self.active_index]
    }

    pub fn tab_by_id_mut(&mut self, tab_id: u64) -> Option<&mut TabState> {
        self.tabs.iter_mut().find(|t| t.id == tab_id)
    }

    /// Open a new tab rooted at `path`, activate it, and return its unique tab id.
    pub fn open_tab(&mut self, path: PathBuf) -> u64 {
        self.open_tab_at(TabLocation::Directory(path.clone()), path)
    }

    /// Open a new tab at a virtual or physical [`TabLocation`], activate it, and return its id.
    pub fn open_tab_at(&mut self, location: TabLocation, fallback_dir: PathBuf) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let tab = TabState::new_at(
            id,
            location,
            fallback_dir,
            self.show_hidden,
            self.default_sort_column,
            self.default_sort_direction,
        );
        self.tabs.push(tab);
        self.active_index = self.tabs.len() - 1;
        id
    }

    /// Close tab at `index`. Returns `false` if it was the last remaining tab (signals window close).
    pub fn close_tab(&mut self, index: usize) -> bool {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return false;
        }
        self.tabs.remove(index);
        if self.active_index >= self.tabs.len() {
            self.active_index = self.tabs.len() - 1;
        } else if index < self.active_index {
            self.active_index -= 1;
        }
        true
    }

    pub fn switch_tab(&mut self, index: usize) -> bool {
        if index < self.tabs.len() && index != self.active_index {
            self.active_index = index;
            true
        } else {
            false
        }
    }

    pub fn cycle_tab(&mut self, delta: isize) {
        if self.tabs.len() <= 1 {
            return;
        }
        let len = self.tabs.len() as isize;
        let next = (self.active_index as isize + delta).rem_euclid(len) as usize;
        self.active_index = next;
    }

    /// Toggle hidden files visibility across all open tabs.
    pub fn toggle_hidden(&mut self) -> bool {
        self.show_hidden = !self.show_hidden;
        for tab in &mut self.tabs {
            tab.set_show_hidden(self.show_hidden);
        }
        self.show_hidden
    }

    #[must_use]
    pub fn status_summary(&self) -> StatusSummary {
        let tab = self.active_tab();
        let selected = tab.selected_entries();
        let selected_bytes = selected.iter().filter_map(|e| e.size).sum();
        StatusSummary {
            total_items: tab.visible_len(),
            selected_count: selected.len(),
            selected_bytes,
            is_loading: tab.is_loading,
            elapsed_ms: tab.last_elapsed_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_tab_open_cycle_and_close_preserve_invariants() {
        let mut ws = ExplorerWorkspace::new(
            PathBuf::from(r"C:\"),
            false,
            SortColumn::Name,
            SortDirection::Asc,
        );
        let id2 = ws.open_tab(PathBuf::from(r"C:\Windows"));
        let _id3 = ws.open_tab(PathBuf::from(r"C:\Users"));
        assert_eq!(ws.tabs().len(), 3);
        assert_eq!(ws.active_index(), 2);

        ws.cycle_tab(1);
        assert_eq!(ws.active_index(), 0);
        ws.cycle_tab(-1);
        assert_eq!(ws.active_index(), 2);

        assert!(ws.close_tab(2));
        assert_eq!(ws.active_tab().id, id2);
        assert!(ws.close_tab(0));
        assert!(!ws.close_tab(0));
    }
}
