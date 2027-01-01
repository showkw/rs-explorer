mod events;

use std::path::PathBuf;

use gpui::{Context, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rs_explorer_core::config::ThemePreference;
use rs_explorer_core::sort::SortColumn;
use rs_explorer_shell::{ClipboardMode, ShellRequest};
use rs_explorer_view::SelectionMode;

use crate::explorer_view::ExplorerApp;

impl ExplorerApp {
    pub fn trigger_active_reload(&mut self) {
        let tab_id = self.workspace.active_tab().id;
        let path = self.workspace.active_tab().current_path.clone();
        self.search_engine.cancel_tab(tab_id);
        let gen_id = self.loader.request_load(tab_id, path);
        self.workspace.active_tab_mut().begin_refresh(gen_id);
    }

    pub fn sync_watcher_and_title(&mut self, window: &mut Window) {
        let path = self.workspace.active_tab().current_path.clone();
        if let Some(ref watcher) = self.watcher {
            watcher.watch(path.clone());
        }
        let title = format!("{} - rs-explorer", self.workspace.active_tab().title());
        window.set_window_title(&title);
        self.config.last_path = Some(path);
        self.persist_config();
    }

    /// Enqueue coalesced atomic config write on the background loader thread (zero UI blocking).
    pub fn persist_config(&self) {
        self.loader
            .request_save_config(self.config_path.clone(), self.config.clone());
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    pub fn navigate_active_tab(
        &mut self,
        target: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_address = false;
        self.renaming_path = None;
        self.startup_fallback_gen = None;
        self.toast_message = None;
        let tab_id = self.workspace.active_tab().id;
        self.search_engine.cancel_tab(tab_id);
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));

        let gen_id = self.loader.request_load(tab_id, target.clone());
        self.workspace.active_tab_mut().navigate_to(target, gen_id);
        self.sync_watcher_and_title(window);
        cx.notify();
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
        let search_gen = self
            .search_engine
            .start_search(tab_id, root, trimmed, 5_000);
        self.workspace
            .active_tab_mut()
            .begin_deep_search(trimmed.to_string(), search_gen);
        cx.notify();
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
        if !self.workspace.active_tab().can_go_back() {
            return;
        }
        let tab_id = self.workspace.active_tab().id;
        self.search_engine.cancel_tab(tab_id);
        if let Some(path) = self.workspace.active_tab().back_stack.last().cloned() {
            let gen_id = self.loader.request_load(tab_id, path);
            self.workspace.active_tab_mut().go_back(gen_id);
            self.search_input
                .update(cx, |f, cx| f.set_text("", None, cx));
            self.sync_watcher_and_title(window);
            cx.notify();
        }
    }

    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.workspace.active_tab().can_go_forward() {
            return;
        }
        let tab_id = self.workspace.active_tab().id;
        self.search_engine.cancel_tab(tab_id);
        if let Some(path) = self.workspace.active_tab().forward_stack.last().cloned() {
            let gen_id = self.loader.request_load(tab_id, path);
            self.workspace.active_tab_mut().go_forward(gen_id);
            self.search_input
                .update(cx, |f, cx| f.set_text("", None, cx));
            self.sync_watcher_and_title(window);
            cx.notify();
        }
    }

    pub fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) =
            rs_explorer_view::parent_directory(&self.workspace.active_tab().current_path)
        {
            self.navigate_active_tab(parent, window, cx);
        }
    }

    pub fn refresh_active_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.toast_message = None;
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
        let dir = self.workspace.active_tab().current_path.clone();
        let tab_id = self.workspace.open_tab(dir.clone());
        let gen_id = self.loader.request_load(tab_id, dir);
        self.workspace.active_tab_mut().begin_refresh(gen_id);
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.switch_tab(index) {
            self.sync_active_tab_chrome(window, cx);
        }
    }

    pub fn cycle_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.cycle_tab(delta);
        self.sync_active_tab_chrome(window, cx);
    }

    fn sync_active_tab_chrome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.workspace.active_tab();
        let text = tab
            .deep_search_query()
            .map(str::to_string)
            .unwrap_or_else(|| tab.filter_query.clone());
        self.search_input
            .update(cx, |f, cx| f.set_text(text, None, cx));
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn close_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.workspace.tabs().get(index) {
            let id = tab.id;
            self.loader.cancel_tab(id);
            self.search_engine.cancel_tab(id);
        }
        if !self.workspace.close_tab(index) {
            window.remove_window();
            return;
        }
        let tab = self.workspace.active_tab();
        let text = tab
            .deep_search_query()
            .map(str::to_string)
            .unwrap_or_else(|| tab.filter_query.clone());
        self.search_input
            .update(cx, |f, cx| f.set_text(text, None, cx));
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    pub fn toggle_sort(&mut self, col: SortColumn, cx: &mut Context<Self>) {
        let tab = self.workspace.active_tab_mut();
        tab.toggle_sort(col);
        self.config.sort_column = tab.sort_column;
        self.config.sort_direction = tab.sort_direction;
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.config.show_hidden = self.workspace.toggle_hidden();
        self.persist_config();
        cx.notify();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = match self.config.theme {
            ThemePreference::System => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::System,
        };
        self.persist_config();
        cx.notify();
    }

    /// Cycle through loaded skins immediately and trigger an async background rescan of `themes/`.
    pub fn cycle_skin(&mut self, cx: &mut Context<Self>) {
        self.loader.request_skins_reload(self.themes_dir.clone());
        if self.skins.is_empty() {
            return;
        }
        let cur_idx = self
            .skins
            .iter()
            .position(|s| s.id == self.config.skin_id)
            .unwrap_or(0);
        let next = &self.skins[(cur_idx + 1) % self.skins.len()];
        self.config.skin_id = next.id.clone();
        self.toast_message = Some((format!("已切换皮肤: {}", next.name), false));
        self.persist_config();
        cx.notify();
    }

    pub fn begin_address_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .workspace
            .active_tab()
            .current_path
            .to_string_lossy()
            .into_owned();
        self.editing_address = true;
        self.address_input.update(cx, |field, cx| {
            field.set_text(current, None, cx);
            field.focus_and_select_all(window, cx);
        });
        cx.notify();
    }

    pub fn open_entry_path(
        &mut self,
        path: PathBuf,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_dir {
            self.navigate_active_tab(path, window, cx);
        } else {
            self.shell_worker.send(ShellRequest::Open {
                hwnd: extract_hwnd(window),
                path,
            });
        }
    }

    pub fn create_new_folder(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::CreateFolder {
            dir,
            base_name: "新建文件夹".to_string(),
        });
    }

    pub fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self
            .workspace
            .active_tab()
            .selected_entries()
            .into_iter()
            .next()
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

    pub fn copy_selected(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        let paths = self.selected_path_vec();
        if !paths.is_empty() {
            self.shell_worker.send(ShellRequest::ClipboardWrite {
                hwnd: extract_hwnd(window),
                paths,
                mode: ClipboardMode::Copy,
            });
        }
    }

    pub fn cut_selected(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        let paths = self.selected_path_vec();
        if !paths.is_empty() {
            self.shell_worker.send(ShellRequest::ClipboardWrite {
                hwnd: extract_hwnd(window),
                paths,
                mode: ClipboardMode::Cut,
            });
        }
    }

    pub fn paste_here(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        let target_dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::Paste {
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
            .unwrap_or_else(|| self.workspace.active_tab().current_path.clone());
        self.shell_worker.send(ShellRequest::ShowProperties {
            hwnd: extract_hwnd(window),
            path: target,
        });
    }

    pub fn open_row_context_menu(
        &mut self,
        row_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row_path = self
            .workspace
            .active_tab()
            .visible_entry(row_idx)
            .map(|e| e.path.clone());
        if let Some(p) = row_path
            && !self.workspace.active_tab().is_selected(&p)
        {
            self.workspace
                .active_tab_mut()
                .select_row(row_idx, SelectionMode::Replace);
            cx.notify();
        }
        let paths = self.selected_path_vec();
        if !paths.is_empty() {
            self.shell_worker.send(ShellRequest::ContextMenu {
                hwnd: extract_hwnd(window),
                paths,
                screen_x: 0,
                screen_y: 0,
                refresh_dir: self.workspace.active_tab().current_path.clone(),
            });
        }
    }

    pub fn open_background_context_menu(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::ContextMenu {
            hwnd: extract_hwnd(window),
            paths: vec![dir.clone()],
            screen_x: 0,
            screen_y: 0,
            refresh_dir: dir,
        });
    }

    fn selected_path_vec(&self) -> Vec<PathBuf> {
        self.workspace
            .active_tab()
            .selected_entries()
            .into_iter()
            .map(|e| e.path.clone())
            .collect()
    }
}

fn extract_hwnd(window: &Window) -> isize {
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        return win32.hwnd.get();
    }
    0
}
