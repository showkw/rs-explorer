use crate::tab::{SelectionMode, TabState};

impl TabState {
    /// Move keyboard focus cursor by `delta` WITHOUT clearing or mutating `selected_paths`
    /// (native Windows Explorer `Ctrl + Arrow` disconnected multi-selection mode).
    pub fn move_focus_only(&mut self, delta: isize) -> Option<usize> {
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
        self.focused_index = Some(target);
        Some(target)
    }

    /// Jump keyboard focus directly to `target` row (`Home`, `End`, `PageUp`, `PageDown`),
    /// supporting plain replace, `Shift` range extend, or `Ctrl` focus-only movement.
    pub fn move_focus_to(
        &mut self,
        target: usize,
        extend_selection: bool,
        keep_selection: bool,
    ) -> Option<usize> {
        let len = self.visible_indices.len();
        if len == 0 {
            return None;
        }
        let clamped = target.min(len - 1);
        if keep_selection {
            self.focused_index = Some(clamped);
            return Some(clamped);
        }
        let mode = if extend_selection {
            SelectionMode::Range
        } else {
            SelectionMode::Replace
        };
        self.select_row(clamped, mode);
        Some(clamped)
    }

    /// Toggle selection of the currently focused item without disturbing other selected items
    /// (native Windows Explorer `Ctrl + Space`).
    pub fn toggle_focused_selection(&mut self) -> Option<usize> {
        let len = self.visible_indices.len();
        if len == 0 {
            return None;
        }
        let row = self.focused_index.unwrap_or(0).min(len - 1);
        self.select_row(row, SelectionMode::Toggle);
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rs_explorer_core::entry::{EntryAttributes, FileEntry, FileKind};
    use rs_explorer_core::sort::{SortColumn, SortDirection};

    use crate::tab::{SelectionMode, TabState};

    fn sample_tab(n: usize) -> TabState {
        let mut tab = TabState::new(
            1,
            PathBuf::from(r"C:\Demo"),
            false,
            SortColumn::Name,
            SortDirection::Asc,
        );
        let entries: Vec<FileEntry> = (0..n)
            .map(|i| {
                let name = format!("file_{i:02}.txt");
                FileEntry::new(
                    name.clone(),
                    PathBuf::from(format!(r"C:\Demo\{name}")),
                    FileKind::File,
                    Some(128),
                    Some(1_700_000_000),
                    EntryAttributes::default(),
                )
            })
            .collect();
        tab.accept_batch(0, false, entries);
        tab
    }

    #[test]
    fn ctrl_arrow_and_ctrl_space_support_disconnected_multi_select() {
        let mut tab = sample_tab(6);
        tab.select_row(1, SelectionMode::Replace);
        assert_eq!(tab.move_focus_only(2), Some(3));
        assert_eq!(tab.selected_paths.len(), 1);
        assert_eq!(tab.focused_index, Some(3));

        assert_eq!(tab.toggle_focused_selection(), Some(3));
        assert_eq!(tab.selected_paths.len(), 2);
        assert!(tab.is_selected(&PathBuf::from(r"C:\Demo\file_01.txt")));
        assert!(tab.is_selected(&PathBuf::from(r"C:\Demo\file_03.txt")));

        assert_eq!(tab.toggle_focused_selection(), Some(3));
        assert_eq!(tab.selected_paths.len(), 1);
    }

    #[test]
    fn home_end_and_shift_range_jump_clamp_cleanly() {
        let mut tab = sample_tab(5);
        tab.select_row(1, SelectionMode::Replace);
        assert_eq!(tab.move_focus_to(usize::MAX, true, false), Some(4));
        assert_eq!(tab.selected_paths.len(), 4);
        assert_eq!(tab.move_focus_to(0, false, false), Some(0));
        assert_eq!(tab.selected_paths.len(), 1);
        assert_eq!(tab.move_focus_to(3, false, true), Some(3));
        assert_eq!(tab.selected_paths.len(), 1);
        assert_eq!(tab.focused_index, Some(3));
    }
}
