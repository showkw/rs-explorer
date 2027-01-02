use gpui::{Context, Point, Window, point, px};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::entry::format_size;
use rs_explorer_core::sort::GroupBy;
use rs_explorer_shell::ShellRequest;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;

impl ExplorerApp {
    /// Switch to 1-based tab `1..=8`, or the final tab when `num >= 9` (`Ctrl+1..9`).
    pub fn switch_to_tab_number(
        &mut self,
        num: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.workspace.tabs().len();
        if count == 0 {
            return;
        }
        let target = if num >= 9 {
            count - 1
        } else {
            num.saturating_sub(1)
        };
        if target < count {
            self.switch_tab(target, window, cx);
        }
    }

    /// View-aware 2D directional stepping (`Arrows`, `Shift+Arrows`, `Ctrl+Arrows`) across Details,
    /// column-major List, and all Icon Grid / Tiles / Content views.
    pub fn step_directional(
        &mut self,
        dx: isize,
        dy: isize,
        extend: bool,
        keep_selection: bool,
        cx: &mut Context<Self>,
    ) {
        if self.context_menu.is_some() || self.workspace.active_tab().is_virtual() {
            return;
        }
        let mode = self.config.view_mode;
        let delta = match mode {
            ViewMode::Details => {
                if dx != 0 && dy == 0 {
                    return;
                }
                dy
            }
            ViewMode::List => {
                let rows = self.drag.list_rows_per_col.max(1) as isize;
                dx * rows + dy
            }
            _ => {
                let cols = self.grid_cols.max(1) as isize;
                dy * cols + dx
            }
        };
        if delta == 0 {
            return;
        }
        if mode == ViewMode::Details && self.config.group_by != GroupBy::None {
            if self.move_grouped_focus(delta, None, extend, keep_selection) {
                self.refresh_preview_for_selection(cx);
                cx.notify();
            }
            return;
        }
        if keep_selection {
            if let Some(row) = self.workspace.active_tab_mut().move_focus_only(delta) {
                self.scroll_to_visible_row(row);
                self.refresh_preview_for_selection(cx);
                cx.notify();
            }
            return;
        }
        if let Some(row) = self.workspace.active_tab_mut().move_focus(delta, extend) {
            self.scroll_to_visible_row(row);
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }

    /// Jump to first (`to_end = false`) or last (`to_end = true`) item (`Home` / `End`).
    pub fn jump_edge(
        &mut self,
        to_end: bool,
        extend: bool,
        keep_selection: bool,
        cx: &mut Context<Self>,
    ) {
        if self.context_menu.is_some() || self.workspace.active_tab().is_virtual() {
            return;
        }
        let len = self.workspace.active_tab().visible_len();
        if len == 0 {
            return;
        }
        if self.config.view_mode == ViewMode::Details && self.config.group_by != GroupBy::None {
            if self.move_grouped_focus(0, Some(to_end), extend, keep_selection) {
                self.refresh_preview_for_selection(cx);
                cx.notify();
            }
            return;
        }
        let target = if to_end { len - 1 } else { 0 };
        if let Some(row) =
            self.workspace
                .active_tab_mut()
                .move_focus_to(target, extend, keep_selection)
        {
            self.scroll_to_visible_row(row);
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }

    /// PageUp / PageDown stepping computed from the actual viewport height & view mode geometry.
    pub fn step_page(
        &mut self,
        direction: isize,
        extend: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.context_menu.is_some() || self.workspace.active_tab().is_virtual() {
            return;
        }
        let vp_h = (f32::from(window.viewport_size().height) - 180.0).max(160.0);
        let step_items = match self.config.view_mode {
            ViewMode::Details => {
                let row_h = if self.config.compact_mode { 24.0 } else { 30.0 };
                ((vp_h / row_h).floor() as isize).max(4)
            }
            ViewMode::List => (self.drag.list_rows_per_col.max(4) * 2) as isize,
            mode => {
                let (_, row_h, _) = crate::views::grid_layout_metrics(mode);
                let visible_rows = ((vp_h / row_h.max(32.0)).floor() as usize).max(1);
                (visible_rows * self.grid_cols.max(1)) as isize
            }
        };
        let len = self.workspace.active_tab().visible_len();
        if len == 0 {
            return;
        }
        if self.config.view_mode == ViewMode::Details && self.config.group_by != GroupBy::None {
            if self.move_grouped_focus(direction * step_items, None, extend, false) {
                self.refresh_preview_for_selection(cx);
                cx.notify();
            }
            return;
        }
        let cur = self.workspace.active_tab().focused_index.unwrap_or(0) as isize;
        let target = (cur + direction * step_items).clamp(0, (len - 1) as isize) as usize;
        if let Some(row) = self
            .workspace
            .active_tab_mut()
            .move_focus_to(target, extend, false)
        {
            self.scroll_to_visible_row(row);
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }

    /// Toggle selection of the focused item without clearing other selections (`Ctrl+Space`).
    pub fn toggle_focused_select(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.is_some() || self.workspace.active_tab().is_virtual() {
            return;
        }
        if let Some(row) = self.workspace.active_tab_mut().toggle_focused_selection() {
            self.scroll_to_visible_row(row);
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }

    /// Copy full path(s) of selected items (or active folder) to clipboard (`Ctrl+Shift+C`).
    pub fn copy_selected_as_path(&mut self, cx: &mut Context<Self>) {
        let mut paths = self.selected_path_vec();
        if paths.is_empty()
            && let Some((p, _)) = self.selected_home_item.clone()
        {
            paths.push(p);
        }
        if paths.is_empty() && !self.workspace.active_tab().is_virtual() {
            paths.push(self.workspace.active_tab().current_path.clone());
        }
        self.copy_paths_as_text(&paths, cx);
    }

    /// Open native Layer-1 Context Menu at the focused item or directory background (`Shift+F10`).
    pub fn open_keyboard_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sidebar_w = self.config.sidebar_width.clamp(176.0, 360.0);
        let pos: Point<gpui::Pixels> = point(px(sidebar_w + 132.0), px(188.0));
        if self.workspace.active_tab().is_virtual() {
            if let Some((path, is_dir)) = self.selected_home_item.clone() {
                self.open_path_context_menu(path, is_dir, pos, window, cx);
            } else if matches!(self.workspace.active_tab().location, TabLocation::ThisPc) {
                self.open_this_pc_context_menu(pos, window, cx);
            }
            return;
        }
        if let Some(row) = self.workspace.active_tab().focused_index {
            self.open_row_context_menu(row, pos, window, cx);
        } else {
            self.open_background_context_menu(pos, window, cx);
        }
    }

    /// Cycle keyboard focus across Address Bar → File List → Search Box (`F6` / `Shift+F6`).
    pub fn cycle_pane_focus(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        let in_addr = self.address_input.read(cx).is_focused(window);
        let in_search = self.search_input.read(cx).is_focused(window);
        let next = match (in_addr, in_search, backwards) {
            (true, _, false) => 1,
            (true, _, true) => 2,
            (_, true, false) => 0,
            (_, true, true) => 1,
            (false, false, false) => 2,
            (false, false, true) => 0,
        };
        match next {
            0 => self.begin_address_edit(window, cx),
            1 => {
                self.editing_address = false;
                self.focus_list(window, cx);
                cx.notify();
            }
            _ => {
                self.editing_address = false;
                self.search_input
                    .update(cx, |f, cx| f.focus_and_select_all(window, cx));
                cx.notify();
            }
        }
    }

    /// Immediately expand all ancestor directories in the sidebar tree (`Ctrl+Shift+E`).
    pub fn expand_tree_to_current_now(&mut self, cx: &mut Context<Self>) {
        let TabLocation::Directory(dir) = self.workspace.active_tab().location.clone() else {
            return;
        };
        self.this_pc_expanded = true;
        let mut ancestors = Vec::new();
        let mut cur = dir.parent();
        while let Some(p) = cur {
            ancestors.push(p.to_path_buf());
            cur = p.parent();
        }
        for anc in ancestors.into_iter().rev() {
            if self.expanded_tree_dirs.insert(anc.clone()) {
                self.loader.request_tree_children(
                    self.tree_generation,
                    anc,
                    self.workspace.show_hidden,
                    self.workspace.show_super_hidden,
                );
            }
        }
        cx.notify();
    }

    /// Auto-size Details view columns to fit visible filenames & metadata (`Ctrl+Numpad+` / `Ctrl+=`).
    pub fn auto_fit_details_columns(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.config.view_mode != ViewMode::Details || self.workspace.active_tab().is_virtual() {
            return;
        }
        let tab = self.workspace.active_tab();
        let mut max_name_w: f32 = 160.0;
        let mut max_type_w: f32 = 96.0;
        let mut max_size_w: f32 = 76.0;
        for row in 0..tab.visible_len().min(500) {
            if let Some(entry) = tab.visible_entry(row) {
                let name_px = estimate_text_px(&entry.name) + 46.0;
                max_name_w = max_name_w.max(name_px);
                let kind_lbl = entry.type_label();
                let kind_px = estimate_text_px(&kind_lbl) + 24.0;
                max_type_w = max_type_w.max(kind_px);
                if let Some(sz) = entry.size {
                    let sz_px = estimate_text_px(&format_size(sz)) + 24.0;
                    max_size_w = max_size_w.max(sz_px);
                }
            }
        }
        let sidebar_w = self.config.sidebar_width.clamp(176.0, 360.0);
        let pane_w = if self.config.right_pane != RightPaneMode::None {
            self.config.preview_pane_width.clamp(220.0, 760.0) + 5.0
        } else {
            0.0
        };
        let avail =
            (f32::from(window.viewport_size().width) - sidebar_w - pane_w - 64.0).max(460.0);
        let w_mod = 148.0_f32;
        let w_type = max_type_w.clamp(96.0, 200.0);
        let w_size = max_size_w.clamp(76.0, 130.0);
        let max_name_cap = (avail - w_mod - w_type - w_size).clamp(180.0, 560.0);
        self.config.col_widths = [max_name_w.clamp(160.0, max_name_cap), w_mod, w_type, w_size];
        self.persist_config();
        cx.notify();
    }

    /// Spawn a fresh independent `rs-explorer` window for the current location (`Ctrl+N`)
    /// strictly off the GPUI UI thread via `ShellWorker`.
    pub fn open_current_in_new_window(&self) {
        self.spawn_new_window_for_location(&self.workspace.active_tab().location, None);
    }

    /// Detach the tab at `tab_idx` into a dedicated new window; closes the source tab ONLY after
    /// the background Shell worker confirms the child window spawned cleanly.
    pub fn detach_tab_to_new_window(
        &mut self,
        tab_idx: usize,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if self.workspace.tabs().len() <= 1 {
            return;
        }
        let Some((tab_id, loc)) = self
            .workspace
            .tabs()
            .get(tab_idx)
            .map(|t| (t.id, t.location.clone()))
        else {
            return;
        };
        if loc.is_settings() {
            return;
        }
        self.spawn_new_window_for_location(&loc, Some(tab_id));
    }

    pub(crate) fn spawn_new_window_for_location(
        &self,
        loc: &TabLocation,
        detach_tab_id: Option<u64>,
    ) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        match loc {
            TabLocation::Directory(dir) => {
                self.shell_worker.send(ShellRequest::OpenNewWindow {
                    exe,
                    dir: Some(dir.clone()),
                    virtual_loc: None,
                    detach_tab_id,
                });
            }
            TabLocation::Home
            | TabLocation::ThisPc
            | TabLocation::Network
            | TabLocation::Linux
            | TabLocation::Settings => {
                let tag = match loc {
                    TabLocation::ThisPc => "this_pc",
                    TabLocation::Network => "network",
                    TabLocation::Linux => "linux",
                    _ => "home",
                };
                self.shell_worker.send(ShellRequest::OpenNewWindow {
                    exe,
                    dir: None,
                    virtual_loc: Some(tag.to_string()),
                    detach_tab_id,
                });
            }
        }
    }

    /// Close tabs whose detached child windows were confirmed spawned by the Shell worker.
    pub(crate) fn flush_pending_detached_tabs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_ids = std::mem::take(&mut self.pending_close_tab_ids);
        for id in tab_ids {
            if self.workspace.tabs().len() <= 1 {
                break;
            }
            if let Some(idx) = self.workspace.tabs().iter().position(|t| t.id == id) {
                self.close_tab_at(idx, window, cx);
            }
        }
    }

    /// Apply queued external IPC open requests cleanly once GPUI provides `&mut Window`.
    pub(crate) fn flush_pending_ipc_opens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_ipc_opens.is_empty() {
            return;
        }
        let queued = std::mem::take(&mut self.pending_ipc_opens);
        for target in queued {
            match target {
                Some(path) => self.open_path_in_new_tab(path, window, cx),
                None => self.open_new_tab(window, cx),
            }
        }
        window.activate_window();
    }

    /// Handle Windows special hardware keys (`Menu`/`Apps`/`ContextMenu`, `Ctrl+Numpad+`).
    pub(crate) fn handle_special_list_key(
        &mut self,
        ks: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(ks.key.as_str(), "menu" | "apps" | "contextmenu") {
            self.open_keyboard_context_menu(window, cx);
            return true;
        }
        if ks.modifiers.control && matches!(ks.key.as_str(), "numpadadd" | "kp_add") {
            self.auto_fit_details_columns(window, cx);
            return true;
        }
        false
    }

    pub fn refresh_default_folder_handler_async(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let enabled = cx
                .background_executor()
                .spawn(async move { rs_explorer_core::ipc::win_e::is_default_folder_handler() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_default_folder_handler = enabled;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn spawn_ipc_listener(
        &self,
        rx: crossbeam_channel::Receiver<rs_explorer_core::ipc::IpcCommand>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                let rx_bg = rx.clone();
                let next = cx
                    .background_executor()
                    .spawn(async move { rx_bg.recv() })
                    .await;
                match next {
                    Ok(rs_explorer_core::ipc::IpcCommand::OpenPath(opt_path)) => {
                        if this
                            .update(cx, |app, cx| {
                                app.pending_ipc_opens.push(opt_path);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    pub fn toggle_single_instance(&mut self, cx: &mut Context<Self>) {
        self.config.single_instance = !self.config.single_instance;
        if !self.config.single_instance {
            // Stop the live Named Pipe listener immediately; its own listener task exits cleanly on disconnect.
            self.ipc_server = None;
        } else if self.ipc_server.is_none()
            && std::env::var("RS_EXPLORER_NO_IPC").as_deref() != Ok("1")
            && let Some(server) = rs_explorer_core::ipc::IpcServer::start_default()
        {
            let rx = server.receiver().clone();
            self.ipc_server = Some(server);
            self.spawn_ipc_listener(rx, cx);
        }
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_default_folder_handler(&mut self, cx: &mut Context<Self>) {
        let enable = !self.is_default_folder_handler;
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    rs_explorer_core::ipc::win_e::set_default_folder_handler(enable, &exe)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let s = rs_explorer_core::i18n::current_strings();
                match res {
                    Ok(()) => {
                        app.is_default_folder_handler = enable;
                        let msg = if enable {
                            s.set_win_e_enabled
                        } else {
                            s.set_win_e_restored
                        };
                        app.toast_message = Some((msg.to_string(), false));
                    }
                    Err(e) => {
                        app.toast_message = Some((e, true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn estimate_text_px(s: &str) -> f32 {
    s.chars()
        .map(|c| if c.is_ascii() { 7.0 } else { 13.0 })
        .sum()
}
