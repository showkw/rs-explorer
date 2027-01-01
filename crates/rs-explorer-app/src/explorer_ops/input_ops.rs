use std::path::{Path, PathBuf};

use gpui::{Context, Entity, Subscription, Window};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::sort::{SortColumn, SortDirection};
use rs_explorer_shell::ShellRequest;
use rs_explorer_view::{TabLocation, normalize_user_input};

use crate::explorer_view::ExplorerApp;
use crate::input::{TextField, TextFieldEvent};
use crate::views::{ActivePopover, PreviewState};

const MAX_PREVIEW_BYTES: u64 = 64 * 1024;

impl ExplorerApp {
    pub(crate) fn wire_input_subscriptions(
        address_input: &Entity<TextField>,
        search_input: &Entity<TextField>,
        rename_input: &Entity<TextField>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(
                address_input,
                window,
                |this, _, event: &TextFieldEvent, window, cx| match event {
                    TextFieldEvent::Submit(raw) => {
                        this.editing_address = false;
                        this.submit_address_bar(raw, window, cx);
                        this.focus_list(window, cx);
                    }
                    TextFieldEvent::Cancel => {
                        this.editing_address = false;
                        this.focus_list(window, cx);
                        cx.notify();
                    }
                    TextFieldEvent::Changed(_)
                    | TextFieldEvent::TabNext(_)
                    | TextFieldEvent::TabPrev(_) => {}
                },
            ),
            cx.subscribe_in(
                search_input,
                window,
                |this, _, event: &TextFieldEvent, window, cx| match event {
                    TextFieldEvent::Changed(query) => {
                        let is_deep = this.workspace.active_tab().is_deep_search();
                        if query.trim().is_empty() && is_deep {
                            this.exit_deep_search(cx);
                        } else if !is_deep {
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
        ]
    }

    fn submit_address_bar(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let trimmed = raw.trim();
        let s = current_strings();
        if trimmed.eq_ignore_ascii_case("home") || trimmed == s.home {
            self.navigate_location(TabLocation::Home, window, cx);
            return;
        }
        if trimmed.eq_ignore_ascii_case("this pc") || trimmed == s.this_pc {
            self.navigate_location(TabLocation::ThisPc, window, cx);
            return;
        }
        // Native Windows Explorer address-bar quick command execution (`cmd`, `wt`, `powershell`).
        let low = trimmed.to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "cmd" | "cmd.exe" | "wt" | "wt.exe" | "powershell" | "pwsh"
        ) {
            let dir = self.workspace.active_tab().current_path.clone();
            self.shell_worker.send(ShellRequest::OpenTerminal { dir });
            return;
        }
        let cur = self.workspace.active_tab().current_path.clone();
        let target = normalize_user_input(raw, &cur);
        self.navigate_active_tab(target, window, cx);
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
            let unchanged = src
                .file_name()
                .is_some_and(|n| n.to_string_lossy() == trimmed);
            if !unchanged && !trimmed.is_empty() {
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
                | (Some(ActivePopover::Overflow), ActivePopover::Overflow)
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

    /// Asynchronously load a bounded UTF-8 text preview off the GPUI UI thread when Preview Pane
    /// is open, keeping UI frames strictly non-blocking.
    pub fn refresh_preview_for_selection(&mut self, cx: &mut Context<Self>) {
        if self.config.right_pane != RightPaneMode::Preview {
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
                text_snippet: None,
                is_binary: false,
                loading: false,
            };
            return;
        }
        if self.preview_state.path.as_ref() == Some(&path) && !self.preview_state.loading {
            return;
        }

        self.preview_state = PreviewState {
            path: Some(path.clone()),
            text_snippet: None,
            is_binary: false,
            loading: true,
        };

        let bg_path = path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { read_text_preview(&bg_path) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.preview_state.path.as_ref() == Some(&path) {
                    app.preview_state.loading = false;
                    match result {
                        Some(text) => {
                            app.preview_state.text_snippet = Some(text);
                            app.preview_state.is_binary = false;
                        }
                        None => {
                            app.preview_state.text_snippet = None;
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

fn read_text_preview(path: &Path) -> Option<String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(meta.len().min(MAX_PREVIEW_BYTES) as usize);
    file.take(MAX_PREVIEW_BYTES).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8(buf).ok()?;
    let preview: String = text.lines().take(60).collect::<Vec<_>>().join("\n");
    Some(preview)
}
