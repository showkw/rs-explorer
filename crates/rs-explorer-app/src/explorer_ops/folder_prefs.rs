use std::path::Path;

use gpui::Context;
use rs_explorer_core::config::FolderViewPref;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;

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
