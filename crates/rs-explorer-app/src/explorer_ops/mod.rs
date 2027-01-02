mod address_parse;
mod events;
pub(crate) mod folder_prefs;
mod input_ops;
pub mod marquee_ops;
mod menu_ops;
pub(crate) mod preview_ops;
pub mod undo_ops;
pub mod view_ops;

use std::path::PathBuf;

use gpui::{Context, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::sort::SortColumn;
use rs_explorer_shell::{ClipboardMode, ShellRequest};
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;

impl ExplorerApp {
    pub fn trigger_active_reload(&mut self) {
        let tab = self.workspace.active_tab();
        if tab.is_virtual() {
            self.loader.request_sidebar_refresh();
            return;
        }
        let tab_id = tab.id;
        let path = tab.current_path.clone();
        self.search_engine.cancel_tab(tab_id);
        let gen_id = self.loader.request_load(tab_id, path);
        self.workspace.active_tab_mut().begin_refresh(gen_id);
    }

    pub fn apply_window_icon(&self, window: &Window) {
        let hwnd = extract_hwnd(window);
        let display_name = current_strings().app_display_name.to_string();
        rs_explorer_shell::apply_embedded_window_icon(hwnd);
        self.shell_worker
            .send(ShellRequest::SetWindowTaskbarIdentity { hwnd, display_name });
    }

    pub fn sync_watcher_and_title(&mut self, window: &mut Window) {
        let loc = self.workspace.active_tab().location.clone();
        let title = format!(
            "{} - {}",
            self.display_title_for_location(&loc),
            current_strings().app_display_name
        );
        window.set_window_title(&title);

        if let TabLocation::Directory(ref path) = loc {
            if let Some(ref watcher) = self.watcher {
                let zip_root = self
                    .workspace
                    .active_tab()
                    .active_zip_root
                    .clone()
                    .or_else(|| {
                        rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(path)
                            .map(|(z, _)| z)
                    });
                if let Some(zip_file) = zip_root {
                    if let Some(parent) = zip_file.parent() {
                        watcher.watch(parent.to_path_buf());
                    }
                } else {
                    watcher.watch(path.clone());
                }
            }
            self.config.last_path = Some(path.clone());
        }
        self.sync_ole_drop_target_dir();
        self.icon_cache.cancel_pending_thumbnails();
        self.sync_saved_tabs_config();
        self.persist_config();
    }

    /// Enqueue coalesced atomic config write on the background loader thread (zero UI blocking)
    /// while preserving process-wide shared host fields across sibling windows.
    pub fn persist_config(&self) {
        let merged = crate::actions::window_host::merge_and_cache_config(&self.config);
        self.loader
            .request_save_config(self.config_path.clone(), merged);
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    pub fn navigate_location(
        &mut self,
        target: TabLocation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        self.drag.marquee = None;
        self.quick_look_open = false;
        self.editing_address = false;
        self.renaming_path = None;
        self.selected_home_item = None;
        self.startup_fallback_gen = None;
        self.toast_message = None;

        let tab_id = self.workspace.active_tab().id;
        self.search_engine.cancel_tab(tab_id);
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));

        let gen_id = match target {
            TabLocation::Directory(ref path) => self.loader.request_load(tab_id, path.clone()),
            TabLocation::Home
            | TabLocation::ThisPc
            | TabLocation::Network
            | TabLocation::Linux
            | TabLocation::Settings => {
                self.loader.cancel_tab(tab_id);
                0
            }
        };
        let restore_dir = target.directory_path().map(PathBuf::from);
        self.workspace
            .active_tab_mut()
            .navigate_location(target, gen_id);
        if let Some(dir) = restore_dir {
            self.apply_folder_view_pref(&dir);
        }
        self.sync_sidebar_expand_to_current();
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn navigate_active_tab(
        &mut self,
        target: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_location(TabLocation::Directory(target), window, cx);
    }

    pub fn start_deep_search(&mut self, raw_query: &str, cx: &mut Context<Self>) {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            self.exit_deep_search(cx);
            return;
        }
        let tab_id = self.workspace.active_tab().id;
        let root = self.workspace.active_tab().current_path.clone();
        self.loader.cancel_tab(tab_id);
        let search_gen = self.search_engine.start_advanced_search(
            tab_id,
            root.clone(),
            self.search_scope,
            trimmed,
            self.search_options,
            5_000,
            self.workspace.show_hidden,
            self.workspace.show_super_hidden,
        );
        let tab = self.workspace.active_tab_mut();
        if tab.is_virtual() {
            tab.location = TabLocation::Directory(root);
        }
        tab.begin_deep_search(trimmed.to_string(), search_gen);
        cx.notify();
    }

    pub fn rerun_active_search(&mut self, cx: &mut Context<Self>) {
        let q = self.search_input.read(cx).text();
        if !q.trim().is_empty() {
            self.start_deep_search(&q, cx);
        } else {
            cx.notify();
        }
    }

    pub fn toggle_search_token(
        &mut self,
        token: &str,
        group_prefixes: &[&str],
        cx: &mut Context<Self>,
    ) {
        let cur = self.search_input.read(cx).text();
        let next = crate::search_ui::apply_token_toggle(&cur, token, group_prefixes);
        self.search_input
            .update(cx, |f, cx| f.set_text(next.clone(), None, cx));
        if next.trim().is_empty() {
            self.exit_deep_search(cx);
        } else {
            self.start_deep_search(&next, cx);
        }
    }

    pub fn rebuild_current_drive_index(&mut self, cx: &mut Context<Self>) {
        let drives = match self.search_scope {
            rs_explorer_core::search::SearchScope::AllDrives => Vec::new(),
            _ => {
                let p = self.workspace.active_tab().current_path.to_string_lossy();
                let b = p.as_bytes();
                if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                    vec![(b[0] as char).to_ascii_uppercase()]
                } else {
                    Vec::new()
                }
            }
        };
        self.indexing_in_progress = true;
        self.search_engine.rebuild_index_for_drives(drives);
        cx.notify();
    }

    pub fn open_selected_containing_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.workspace.active_tab().focused_entry().cloned() else {
            return;
        };
        if let Some(parent) = entry.path.parent().map(PathBuf::from) {
            self.search_panel_open = false;
            self.navigate_active_tab(parent, window, cx);
        }
    }

    pub fn exit_deep_search(&mut self, cx: &mut Context<Self>) {
        let tab_id = self.workspace.active_tab().id;
        let was_deep = self.workspace.active_tab().is_deep_search();
        self.search_engine.cancel_tab(tab_id);
        self.workspace
            .active_tab_mut()
            .set_filter_query(String::new());
        if was_deep {
            self.trigger_active_reload();
        }
        cx.notify();
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prev) = self.workspace.active_tab().peek_back().cloned() else {
            return;
        };
        self.dismiss_context_menu(cx);
        self.selected_home_item = None;
        let tab_id = self.workspace.active_tab().id;
        self.search_engine.cancel_tab(tab_id);
        let gen_id = match prev {
            TabLocation::Directory(ref path) => self.loader.request_load(tab_id, path.clone()),
            TabLocation::Home
            | TabLocation::ThisPc
            | TabLocation::Network
            | TabLocation::Linux
            | TabLocation::Settings => {
                self.loader.cancel_tab(tab_id);
                0
            }
        };
        self.workspace.active_tab_mut().go_back_location(gen_id);
        if let TabLocation::Directory(dir) = self.workspace.active_tab().location.clone() {
            self.apply_folder_view_pref(&dir);
        }
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));
        self.sync_sidebar_expand_to_current();
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.workspace.active_tab().peek_forward().cloned() else {
            return;
        };
        self.dismiss_context_menu(cx);
        self.selected_home_item = None;
        let tab_id = self.workspace.active_tab().id;
        self.search_engine.cancel_tab(tab_id);
        let gen_id = match next {
            TabLocation::Directory(ref path) => self.loader.request_load(tab_id, path.clone()),
            TabLocation::Home
            | TabLocation::ThisPc
            | TabLocation::Network
            | TabLocation::Linux
            | TabLocation::Settings => {
                self.loader.cancel_tab(tab_id);
                0
            }
        };
        self.workspace.active_tab_mut().go_forward_location(gen_id);
        if let TabLocation::Directory(dir) = self.workspace.active_tab().location.clone() {
            self.apply_folder_view_pref(&dir);
        }
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));
        self.sync_sidebar_expand_to_current();
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.workspace.active_tab().location.parent_location() {
            self.navigate_location(parent, window, cx);
        }
    }

    pub fn refresh_active_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu(cx);
        self.toast_message = None;
        if !self.workspace.active_tab().is_virtual() {
            let dir = self.workspace.active_tab().current_path.clone();
            self.icon_cache.invalidate_dir(&dir);
        }
        self.loader.request_skins_reload(self.themes_dir.clone());
        if let Some(query) = self
            .workspace
            .active_tab()
            .deep_search_query()
            .map(str::to_string)
        {
            self.start_deep_search(&query, cx);
        } else {
            self.trigger_active_reload();
        }
        self.loader.request_sidebar_refresh();
        cx.notify();
    }

    pub fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu(cx);
        let fallback = self.workspace.active_tab().current_path.clone();
        self.workspace.open_tab_at(TabLocation::Home, fallback);
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn open_path_in_new_tab(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        let tab_id = self.workspace.open_tab(dir.clone());
        let gen_id = self.loader.request_load(tab_id, dir);
        self.workspace.active_tab_mut().begin_refresh(gen_id);
        self.sync_active_tab_chrome(window, cx);
    }

    pub fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu(cx);
        if self.workspace.switch_tab(index) {
            self.sync_active_tab_chrome(window, cx);
        }
    }

    pub fn cycle_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu(cx);
        self.workspace.cycle_tab(delta);
        self.sync_active_tab_chrome(window, cx);
    }

    pub(super) fn sync_active_tab_chrome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_look_open = false;
        if let TabLocation::Directory(dir) = self.workspace.active_tab().location.clone() {
            self.apply_folder_view_pref(&dir);
        }
        let tab = self.workspace.active_tab();
        let text = tab
            .deep_search_query()
            .map(str::to_string)
            .unwrap_or_else(|| tab.filter_query.clone());
        self.search_input
            .update(cx, |f, cx| f.set_text(text, None, cx));
        self.sync_sidebar_expand_to_current();
        self.refresh_preview_for_selection(cx);
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn close_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu(cx);
        if let Some(tab) = self.workspace.tabs().get(index) {
            let id = tab.id;
            self.loader.cancel_tab(id);
            self.search_engine.cancel_tab(id);
        }
        if !self.workspace.close_tab(index) {
            rs_explorer_shell::clear_window_taskbar_identity(extract_hwnd(window));
            window.remove_window();
            return;
        }
        self.sync_active_tab_chrome(window, cx);
    }

    pub fn toggle_sort(&mut self, col: SortColumn, cx: &mut Context<Self>) {
        let tab = self.workspace.active_tab_mut();
        tab.toggle_sort(col);
        self.config.sort_column = tab.sort_column;
        self.config.sort_direction = tab.sort_direction;
        self.record_current_folder_view();
        self.persist_config();
        cx.notify();
    }

    pub fn cycle_sort_column(&mut self, cx: &mut Context<Self>) {
        let next = match self.workspace.active_tab().sort_column {
            SortColumn::Name => SortColumn::Modified,
            SortColumn::Modified => SortColumn::Created,
            SortColumn::Created => SortColumn::Kind,
            SortColumn::Kind => SortColumn::Size,
            SortColumn::Size => SortColumn::Name,
        };
        self.toggle_sort(next, cx);
    }

    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        let next = self.workspace.toggle_hidden();
        self.config.show_hidden = next;
        self.config.show_hidden_override = Some(next);
        self.persist_config();
        self.invalidate_and_reload_tree_cache();
        if let Some(query) = self
            .workspace
            .active_tab()
            .deep_search_query()
            .map(str::to_string)
        {
            self.start_deep_search(&query, cx);
        }
        cx.notify();
    }

    pub fn begin_address_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu(cx);
        let current = match &self.workspace.active_tab().location {
            TabLocation::Directory(path) => path.to_string_lossy().into_owned(),
            loc => loc.title(),
        };
        self.editing_address = true;
        self.address_input.update(cx, |field, cx| {
            field.set_text(current, None, cx);
            field.focus_and_select_all(window, cx);
        });
        cx.notify();
    }

    pub fn create_new_folder(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::CreateFolder {
            dir,
            base_name: current_strings().cmd_new_folder.to_string(),
        });
    }

    pub fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let Some(path) = self
            .workspace
            .active_tab()
            .selected_entries()
            .into_iter()
            .next()
            .map(|e| e.path.clone())
        else {
            return;
        };
        self.start_rename_path(path, window, cx);
    }

    /// Enter inline F2 rename explicitly for a captured snapshot `target` path.
    pub fn start_rename_path(
        &mut self,
        target: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let Some(entry) = self
            .workspace
            .active_tab()
            .all_entries
            .iter()
            .find(|e| e.path == target)
            .cloned()
        else {
            return;
        };
        let end = entry.rename_selection_end();
        self.renaming_path = Some(entry.path);
        self.rename_input.update(cx, |field, cx| {
            field.set_text(entry.name, Some(0..end), cx);
            field.focus_with_selection(0..end, window, cx);
        });
        cx.notify();
    }

    pub fn clipboard_write_paths(&self, paths: Vec<PathBuf>, mode: ClipboardMode, window: &Window) {
        if !paths.is_empty() {
            self.shell_worker.send(ShellRequest::ClipboardWrite {
                hwnd: extract_hwnd(window),
                paths,
                mode,
            });
        }
    }

    pub fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_path_vec();
        if !self.cut_paths.is_empty() {
            self.cut_paths.clear();
            cx.notify();
        }
        self.clipboard_write_paths(paths, ClipboardMode::Copy, window);
    }

    pub fn cut_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_path_vec();
        self.cut_paths = paths.iter().cloned().collect();
        self.clipboard_write_paths(paths, ClipboardMode::Cut, window);
        cx.notify();
    }

    pub fn paste_here(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let target_dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::ReadClipboardForPaste {
            hwnd: extract_hwnd(window),
            target_dir,
        });
    }

    pub fn delete_selected(
        &mut self,
        permanent: bool,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let paths = self.selected_path_vec();
        self.delete_paths(paths, permanent, window);
    }

    /// Delete an explicit snapshot list of paths (used by context menus so mutations never drift).
    pub fn delete_paths(&mut self, paths: Vec<PathBuf>, permanent: bool, window: &Window) {
        if paths.is_empty() {
            return;
        }
        let refresh_dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::Delete {
            hwnd: extract_hwnd(window),
            paths,
            permanent,
            refresh_dir,
        });
    }

    pub fn show_properties(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        let target = self
            .selected_path_vec()
            .into_iter()
            .next()
            .or_else(|| self.selected_home_item.as_ref().map(|(p, _)| p.clone()))
            .unwrap_or_else(|| self.workspace.active_tab().current_path.clone());
        self.show_properties_for(target, window);
    }

    pub fn show_properties_for(&self, path: PathBuf, window: &Window) {
        self.shell_worker.send(ShellRequest::ShowProperties {
            hwnd: extract_hwnd(window),
            path,
        });
    }

    pub(crate) fn selected_path_vec(&self) -> Vec<PathBuf> {
        self.workspace
            .active_tab()
            .selected_entries()
            .into_iter()
            .map(|e| e.path.clone())
            .collect()
    }
}

pub(crate) fn extract_hwnd(window: &Window) -> isize {
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        return win32.hwnd.get();
    }
    0
}
