use std::path::{Path, PathBuf};

use gpui::{Context, Entity, Focusable, Subscription, Window};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::sort::{SortColumn, SortDirection};
use rs_explorer_shell::ShellRequest;
use rs_explorer_view::{TabLocation, normalize_user_input};

use crate::explorer_ops::address_parse::{AddressAction, classify_address_input};
use crate::explorer_ops::preview_ops::{PreviewPayload, load_preview_payload};
use crate::explorer_view::ExplorerApp;
use crate::input::{TextField, TextFieldEvent};
use crate::views::{ActivePopover, PreviewState};

impl ExplorerApp {
    pub(crate) fn wire_input_subscriptions(
        address_input: &Entity<TextField>,
        search_input: &Entity<TextField>,
        rename_input: &Entity<TextField>,
        settings_search_input: &Entity<TextField>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let addr_focus = address_input.read(cx).focus_handle(cx);
        let rename_focus = rename_input.read(cx).focus_handle(cx);
        vec![
            cx.on_blur(&addr_focus, window, |this, _, cx| {
                if this.editing_address {
                    this.editing_address = false;
                    cx.notify();
                }
            }),
            cx.on_blur(&rename_focus, window, |this, window, cx| {
                if this.renaming_path.is_some() {
                    let current = this.rename_input.read(cx).text();
                    this.commit_inline_rename(&current, 0, window, cx);
                }
            }),
            cx.subscribe_in(
                address_input,
                window,
                |this, _, event: &TextFieldEvent, window, cx| match event {
                    TextFieldEvent::Submit(raw) => {
                        this.editing_address = false;
                        this.address_draft.clear();
                        this.submit_address_bar(raw, window, cx);
                        this.focus_list(window, cx);
                    }
                    TextFieldEvent::Cancel => {
                        this.editing_address = false;
                        this.address_draft.clear();
                        this.focus_list(window, cx);
                        cx.notify();
                    }
                    TextFieldEvent::Changed(raw) => {
                        if this.editing_address {
                            this.update_address_autocomplete(raw, cx);
                        }
                    }
                    TextFieldEvent::TabNext(_) | TextFieldEvent::TabPrev(_) => {}
                },
            ),
            cx.subscribe_in(
                search_input,
                window,
                |this, _, event: &TextFieldEvent, window, cx| match event {
                    TextFieldEvent::Changed(query) => {
                        let is_deep = this.workspace.active_tab().is_deep_search();
                        if query.trim().is_empty() {
                            if is_deep {
                                this.exit_deep_search(cx);
                            } else {
                                this.workspace
                                    .active_tab_mut()
                                    .set_filter_query(String::new());
                                cx.notify();
                            }
                        } else if this.search_panel_open || is_deep {
                            // Flow Launcher / Everything instant live search while panel or deep mode is open!
                            this.start_deep_search(query, cx);
                        } else {
                            // Live-filter in BOTH physical folders AND virtual Home / This PC!
                            this.workspace
                                .active_tab_mut()
                                .set_filter_query(query.clone());
                            cx.notify();
                        }
                    }
                    TextFieldEvent::Submit(query) => {
                        this.start_deep_search(query, cx);
                        this.focus_list(window, cx);
                    }
                    TextFieldEvent::Cancel => {
                        this.clear_search(window, cx);
                    }
                    TextFieldEvent::TabNext(_) | TextFieldEvent::TabPrev(_) => {}
                },
            ),
            cx.subscribe_in(
                rename_input,
                window,
                |this, _, event: &TextFieldEvent, window, cx| match event {
                    TextFieldEvent::Submit(new_name) => {
                        this.commit_inline_rename(new_name, 0, window, cx);
                    }
                    TextFieldEvent::TabNext(new_name) => {
                        this.commit_inline_rename(new_name, 1, window, cx);
                    }
                    TextFieldEvent::TabPrev(new_name) => {
                        this.commit_inline_rename(new_name, -1, window, cx);
                    }
                    TextFieldEvent::Cancel => {
                        this.renaming_path = None;
                        this.focus_list(window, cx);
                        cx.notify();
                    }
                    TextFieldEvent::Changed(_) => {}
                },
            ),
            cx.subscribe_in(
                settings_search_input,
                window,
                |this, _, event: &TextFieldEvent, _, cx| match event {
                    TextFieldEvent::Changed(q) => {
                        this.settings_search_query = q.clone();
                        cx.notify();
                    }
                    TextFieldEvent::Cancel => {
                        this.settings_search_query.clear();
                        this.settings_search_input
                            .update(cx, |f, cx| f.set_text("", None, cx));
                        cx.notify();
                    }
                    TextFieldEvent::Submit(_)
                    | TextFieldEvent::TabNext(_)
                    | TextFieldEvent::TabPrev(_) => {}
                },
            ),
        ]
    }

    fn submit_address_bar(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        match classify_address_input(raw) {
            AddressAction::NavigateLocation(loc) => {
                self.navigate_location(loc, window, cx);
            }
            AddressAction::OpenTerminal => {
                let dir = self.workspace.active_tab().current_path.clone();
                self.shell_worker.send(ShellRequest::OpenTerminal { dir });
            }
            AddressAction::OpenTarget(target) => {
                let work_dir = (!self.workspace.active_tab().is_virtual())
                    .then(|| self.workspace.active_tab().current_path.clone());
                self.shell_worker.send(ShellRequest::OpenTarget {
                    hwnd: super::extract_hwnd(window),
                    target,
                    work_dir,
                });
            }
            AddressAction::NavigatePath => {
                let cur = self.workspace.active_tab().current_path.clone();
                let target = normalize_user_input(raw, &cur);
                self.navigate_active_tab(target, window, cx);
            }
        }
    }

    fn commit_inline_rename(
        &mut self,
        new_name: &str,
        step_after: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(src) = self.renaming_path.take() {
            let trimmed = new_name.trim();
            let orig_name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // Match native Windows Explorer: clearing the entire name (or deleting the entire
            // stem of a non-dotfile so only `.txt` remains) cleanly preserves the default name!
            let empty_stem_only = !orig_name.starts_with('.')
                && trimmed.starts_with('.')
                && trimmed.len() > 1
                && !trimmed[1..].contains('.');
            if !trimmed.is_empty() && !empty_stem_only && orig_name != trimmed {
                self.shell_worker.send(ShellRequest::Rename {
                    src,
                    new_name: trimmed.to_string(),
                    origin: rs_explorer_shell::RenameOrigin::Normal,
                });
            }
        }
        if step_after != 0
            && let Some(next_row) = self
                .workspace
                .active_tab_mut()
                .move_focus(step_after, false)
            && let Some(entry) = self.workspace.active_tab().visible_entry(next_row).cloned()
        {
            self.start_rename_path(entry.path, window, cx);
            return;
        }
        self.focus_list(window, cx);
        cx.notify();
    }

    #[must_use]
    pub fn is_any_text_field_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.search_input.read(cx).is_focused(window)
            || self.address_input.read(cx).is_focused(window)
            || self.rename_input.read(cx).is_focused(window)
            || self.settings_search_input.read(cx).is_focused(window)
    }

    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input
            .update(cx, |f, cx| f.set_text("", None, cx));
        self.exit_deep_search(cx);
        self.focus_list(window, cx);
        cx.notify();
    }

    pub fn apply_quick_filter(&mut self, query: &str, cx: &mut Context<Self>) {
        self.search_input
            .update(cx, |f, cx| f.set_text(query, None, cx));
        if query.is_empty() {
            self.exit_deep_search(cx);
        } else {
            self.workspace
                .active_tab_mut()
                .set_filter_query(query.to_string());
        }
        cx.notify();
    }

    pub fn toggle_popover(&mut self, popover: ActivePopover, cx: &mut Context<Self>) {
        let same = matches!(
            (&self.active_popover, &popover),
            (Some(ActivePopover::New), ActivePopover::New)
                | (Some(ActivePopover::Sort), ActivePopover::Sort)
                | (Some(ActivePopover::View), ActivePopover::View)
                | (Some(ActivePopover::Filter), ActivePopover::Filter)
                | (
                    Some(ActivePopover::Overflow { .. }),
                    ActivePopover::Overflow { .. }
                )
                | (Some(ActivePopover::SkinPicker), ActivePopover::SkinPicker)
                | (Some(ActivePopover::HistoryBack), ActivePopover::HistoryBack)
                | (
                    Some(ActivePopover::HistoryForward),
                    ActivePopover::HistoryForward
                )
        );
        self.context_menu = None;
        self.active_popover = (!same).then_some(popover);
        cx.notify();
    }

    pub fn set_sort_column(&mut self, col: SortColumn, cx: &mut Context<Self>) {
        let tab = self.workspace.active_tab_mut();
        if tab.sort_column != col {
            tab.toggle_sort(col);
            self.config.sort_column = tab.sort_column;
            self.config.sort_direction = tab.sort_direction;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn set_sort_direction(&mut self, dir: SortDirection, cx: &mut Context<Self>) {
        let tab = self.workspace.active_tab_mut();
        if tab.sort_direction != dir {
            let col = tab.sort_column;
            tab.toggle_sort(col);
            self.config.sort_direction = tab.sort_direction;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.config.view_mode != mode {
            self.config.view_mode = mode;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn toggle_item_checkboxes(&mut self, cx: &mut Context<Self>) {
        self.config.item_checkboxes = !self.config.item_checkboxes;
        self.persist_config();
        cx.notify();
    }

    pub fn set_right_pane(&mut self, mode: RightPaneMode, cx: &mut Context<Self>) {
        self.config.right_pane = mode;
        self.persist_config();
        if mode != RightPaneMode::None {
            self.refresh_preview_for_selection(cx);
        }
        cx.notify();
    }

    pub fn toggle_preview_pane(&mut self, cx: &mut Context<Self>) {
        let next = if self.config.right_pane == RightPaneMode::Preview {
            RightPaneMode::None
        } else {
            RightPaneMode::Preview
        };
        self.set_right_pane(next, cx);
    }

    pub fn toggle_details_pane(&mut self, cx: &mut Context<Self>) {
        let next = if self.config.right_pane == RightPaneMode::Details {
            RightPaneMode::None
        } else {
            RightPaneMode::Details
        };
        self.set_right_pane(next, cx);
    }

    #[must_use]
    pub fn is_favorite_path(&self, path: &Path) -> bool {
        self.config.favorites.iter().any(|p| p == path)
    }

    pub fn toggle_favorite_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(pos) = self.config.favorites.iter().position(|p| p == &path) {
            self.config.favorites.remove(pos);
        } else {
            self.config.favorites.insert(0, path);
        }
        self.persist_config();
        cx.notify();
    }

    /// Handle interactive dragging for sidebar width, right preview pane width, and Details columns.
    pub fn handle_resize_mouse_move(
        &mut self,
        event: &gpui::MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((start_x, start_w)) = self.resizing_sidebar {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                self.resizing_sidebar = None;
                self.persist_config();
            } else {
                let cur_x: f32 = event.position.x.into();
                self.config.sidebar_width = (start_w + (cur_x - start_x)).clamp(176.0, 360.0);
            }
            cx.notify();
            return;
        }
        if let Some((start_x, start_w)) = self.resizing_preview_pane {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                self.resizing_preview_pane = None;
                self.persist_config();
            } else {
                let cur_x: f32 = event.position.x.into();
                let vp_w: f32 = window.viewport_size().width.into();
                let sidebar_w = self.config.sidebar_width.clamp(176.0, 360.0);
                let max_w = (vp_w - sidebar_w - 280.0).clamp(220.0, 760.0);
                self.config.preview_pane_width = (start_w + (start_x - cur_x)).clamp(220.0, max_w);
            }
            cx.notify();
            return;
        }
        if let Some((idx, start_x, start_w)) = self.resizing_col {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                self.resizing_col = None;
                self.persist_config();
            } else if idx < self.config.col_widths.len() {
                let cur_x: f32 = event.position.x.into();
                let vp_w: f32 = window.viewport_size().width.into();
                let sidebar_w = self.config.sidebar_width.clamp(176.0, 360.0);
                let pane_w = if self.config.right_pane != RightPaneMode::None {
                    self.config.preview_pane_width.clamp(220.0, 760.0) + 5.0
                } else {
                    0.0
                };
                let avail = (vp_w - sidebar_w - pane_w - 48.0).max(360.0);
                let others: f32 = self
                    .config
                    .col_widths
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &w)| (i != idx).then_some(w))
                    .sum();
                let min_w = if idx == 0 { 120.0 } else { 64.0 };
                let max_w = (avail - others).max(min_w).min(720.0);
                self.config.col_widths[idx] = (start_w + (cur_x - start_x)).clamp(min_w, max_w);
            }
            cx.notify();
        }
    }

    pub fn handle_resize_mouse_up(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.resizing_col.take().is_some() {
            changed = true;
        }
        if self.resizing_sidebar.take().is_some() {
            changed = true;
        }
        if self.resizing_preview_pane.take().is_some() {
            changed = true;
        }
        if changed {
            self.persist_config();
            cx.notify();
        }
    }

    /// Asynchronously load a native Windows thumbnail (images/videos/PDFs) or bounded UTF-8 text /
    /// Markdown preview off the GPUI UI thread, keeping UI frames strictly non-blocking.
    pub fn refresh_preview_for_selection(&mut self, cx: &mut Context<Self>) {
        let mode = self.config.right_pane;
        if mode == RightPaneMode::None && !self.quick_look_open {
            return;
        }
        let target: Option<(PathBuf, bool)> = if self.workspace.active_tab().is_virtual() {
            self.selected_home_item.clone()
        } else {
            self.workspace
                .active_tab()
                .focused_entry()
                .map(|e| (e.path.clone(), e.is_dir()))
        };
        let Some((path, is_dir)) = target else {
            self.preview_state = PreviewState::default();
            return;
        };
        if is_dir {
            self.preview_state = PreviewState {
                path: Some(path),
                image_preview: None,
                image_zoom: None,
                text_snippet: None,
                is_markdown: false,
                is_binary: false,
                loading: false,
            };
            return;
        }
        let text_enabled = mode == RightPaneMode::Preview || self.quick_look_open;
        if self.preview_state.path.as_ref() == Some(&path)
            && !self.preview_state.loading
            && (!text_enabled
                || self.preview_state.text_snippet.is_some()
                || self.preview_state.image_preview.is_some())
        {
            return;
        }

        self.preview_state = PreviewState {
            path: Some(path.clone()),
            image_preview: None,
            image_zoom: None,
            text_snippet: None,
            is_markdown: false,
            is_binary: false,
            loading: true,
        };

        let bg_path = path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { load_preview_payload(&bg_path, text_enabled) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.preview_state.path.as_ref() == Some(&path) {
                    app.preview_state.loading = false;
                    match result {
                        PreviewPayload::Image(pixels) => {
                            let w = pixels.width;
                            let h = pixels.height;
                            app.preview_state.image_preview =
                                crate::icon_cache::pixels_to_render_image(pixels)
                                    .map(|img| (img, w, h));
                            app.preview_state.text_snippet = None;
                            app.preview_state.is_markdown = false;
                            app.preview_state.is_binary = false;
                        }
                        PreviewPayload::Text { text, is_markdown } => {
                            app.preview_state.image_preview = None;
                            app.preview_state.text_snippet = Some(text);
                            app.preview_state.is_markdown = is_markdown;
                            app.preview_state.is_binary = false;
                        }
                        PreviewPayload::Unsupported => {
                            app.preview_state.image_preview = None;
                            app.preview_state.text_snippet = None;
                            app.preview_state.is_markdown = false;
                            app.preview_state.is_binary = true;
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn duplicate_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((tab_id, loc)) = self.workspace.duplicate_tab(index) {
            if let TabLocation::Directory(path) = loc {
                let gen_id = self.loader.request_load(tab_id, path);
                self.workspace.active_tab_mut().begin_refresh(gen_id);
            }
            self.sync_active_tab_chrome(window, cx);
        }
    }

    pub fn close_other_tabs_at(
        &mut self,
        keep_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for id in self.workspace.close_other_tabs(keep_idx) {
            self.loader.cancel_tab(id);
            self.search_engine.cancel_tab(id);
        }
        self.sync_active_tab_chrome(window, cx);
    }

    pub fn close_tabs_right_of(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for id in self.workspace.close_tabs_to_right(index) {
            self.loader.cancel_tab(id);
            self.search_engine.cancel_tab(id);
        }
        self.sync_active_tab_chrome(window, cx);
    }

    pub fn jump_history_back(&mut self, steps: usize, window: &mut Window, cx: &mut Context<Self>) {
        for _ in 0..steps {
            self.go_back(window, cx);
        }
    }

    pub fn toggle_sidebar_tree_node(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.expanded_tree_dirs.contains(&path) {
            self.expanded_tree_dirs.remove(&path);
        } else {
            self.expanded_tree_dirs.insert(path.clone());
            self.loader.request_tree_children(
                self.tree_generation,
                path,
                self.workspace.show_hidden,
                self.workspace.show_super_hidden,
            );
        }
        cx.notify();
    }

    pub fn jump_history_forward(
        &mut self,
        steps: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for _ in 0..steps {
            self.go_forward(window, cx);
        }
    }
}
