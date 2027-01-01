use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection, ParentElement, Render,
    ScrollStrategy, Styled, Subscription, UniformListScrollHandle, Window, div, prelude::*,
};
use rs_explorer_core::config::{AppConfig, RightPaneMode, ViewMode};
use rs_explorer_core::entry::{DriveInfo, QuickAccessItem, RecentFileItem};
use rs_explorer_core::fs_win::default_start_directory;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::loader::DirectoryLoader;
use rs_explorer_core::search::SearchEngine;
use rs_explorer_core::skin::{ThemeSkin, windows11_native_skin};
use rs_explorer_core::watcher::DirectoryWatcher;
use rs_explorer_core::win_profile::{OneDriveFolder, WslDistro};
use rs_explorer_shell::{ShellRequest, ShellWorker};
use rs_explorer_view::{ExplorerWorkspace, TabLocation};

use crate::actions::{
    CancelInlineEdit, CloseTab, CopySelected, CutSelected, DeleteSelected, FocusAddressBar,
    FocusSearch, GoBack, GoForward, GoUp, MoveDown, MoveUp, NewFolder, NewTab, NextTab,
    OpenSelected, OpenTerminal, PasteFiles, PermanentDeleteSelected, PrevTab, RedoAction, Refresh,
    SelectAll, SelectDown, SelectUp, ShowProperties, StartRename, ToggleDetailsPane, ToggleHidden,
    TogglePreviewPane, UndoAction,
};
use crate::explorer_ops::undo_ops::UndoEntry;
use crate::file_list::render_file_list;
use crate::icon_cache::IconCache;
use crate::input::TextField;
use crate::sidebar::render_sidebar;
use crate::statusbar::render_statusbar;
use crate::theme::ExplorerTheme;
use crate::titlebar::render_titlebar;
use crate::toolbar::render_toolbar;
use crate::views::{
    ActivePopover, ContextMenuState, HomeSubTab, PreviewState, render_active_popover,
    render_context_menu, render_home_view, render_icon_grid, render_linux_view,
    render_network_view, render_side_pane, render_this_pc_view,
};

/// Root GPUI view uniting the headless workspace state machine with non-blocking workers.
pub struct ExplorerApp {
    pub workspace: ExplorerWorkspace,
    pub config: AppConfig,
    pub config_path: PathBuf,
    pub themes_dir: PathBuf,
    pub skins: Vec<ThemeSkin>,
    pub loader: DirectoryLoader,
    pub search_engine: SearchEngine,
    pub watcher: Option<DirectoryWatcher>,
    pub shell_worker: ShellWorker,
    pub icon_cache: IconCache,
    pub quick_access: Vec<QuickAccessItem>,
    pub recent_files: Vec<RecentFileItem>,
    pub drives: Vec<DriveInfo>,
    pub wsl_distros: Vec<WslDistro>,
    pub onedrive_folders: Vec<OneDriveFolder>,
    pub this_pc_expanded: bool,
    pub linux_expanded: bool,
    pub expanded_tree_dirs: HashSet<PathBuf>,
    pub tree_children_cache: HashMap<PathBuf, Vec<(String, PathBuf)>>,
    pub tree_generation: u64,
    pub focus_handle: FocusHandle,
    pub list_scroll_handle: UniformListScrollHandle,
    pub grid_scroll_handle: UniformListScrollHandle,
    pub grid_cols: usize,
    pub address_input: Entity<TextField>,
    pub search_input: Entity<TextField>,
    pub rename_input: Entity<TextField>,
    pub editing_address: bool,
    pub renaming_path: Option<PathBuf>,
    pub pending_rename_path: Option<PathBuf>,
    pub ready_rename_path: Option<PathBuf>,
    pub undo_stack: Vec<UndoEntry>,
    pub redo_stack: Vec<UndoEntry>,
    pub undo_in_flight: bool,
    pub context_menu: Option<ContextMenuState>,
    pub active_popover: Option<ActivePopover>,
    pub home_tab: HomeSubTab,
    pub preview_state: PreviewState,
    pub next_menu_session_id: u64,
    pub resizing_col: Option<(usize, f32, f32)>,
    pub resizing_sidebar: Option<(f32, f32)>,
    pub selected_home_item: Option<(PathBuf, bool)>,
    pub startup_fallback_gen: Option<u64>,
    pub pending_title_sync: bool,
    pub toast_message: Option<(String, bool)>,
    last_input_sync: Option<(String, bool, String)>,
    jump_buffer: String,
    jump_last_at: Instant,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for ExplorerApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ExplorerApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        initial_arg: Option<PathBuf>,
        config_path: PathBuf,
        config: AppConfig,
        themes_dir: PathBuf,
        skins: Vec<ThemeSkin>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = current_strings();
        // Never synchronously probe paths on the UI thread; open Home by default like Windows 11
        // File Explorer, or open a CLI path directly with async fallback if unreachable.
        let fallback_dir = default_start_directory();
        let (initial_location, allow_startup_fallback) = match initial_arg {
            Some(path) => {
                let allow = path != fallback_dir;
                (TabLocation::Directory(path), allow)
            }
            None => {
                let default_loc = if config.launch_to_this_pc {
                    TabLocation::ThisPc
                } else {
                    TabLocation::Home
                };
                (default_loc, false)
            }
        };

        let mut workspace = ExplorerWorkspace::new_at(
            initial_location.clone(),
            fallback_dir,
            config.show_hidden,
            config.sort_column,
            config.sort_direction,
        );
        workspace.set_show_super_hidden(config.show_super_hidden);

        let loader = DirectoryLoader::spawn();
        let search_engine = SearchEngine::spawn();
        let watcher = DirectoryWatcher::new(Duration::from_millis(160)).ok();
        let shell_worker = ShellWorker::spawn();

        let initial_tab_id = workspace.active_tab().id;
        let startup_fallback_gen = if let TabLocation::Directory(ref start_dir) = initial_location {
            let gen_id = loader.request_load(initial_tab_id, start_dir.clone());
            workspace.active_tab_mut().begin_refresh(gen_id);
            allow_startup_fallback.then_some(gen_id)
        } else {
            None
        };
        loader.request_sidebar_refresh();
        loader.request_skins_reload(themes_dir.clone());

        let active_skin = skins
            .iter()
            .find(|sk| sk.id == config.skin_id)
            .cloned()
            .unwrap_or_else(windows11_native_skin);
        let theme = ExplorerTheme::from_skin(&active_skin, config.theme, window.appearance());
        let initial_title = workspace.active_tab().title();

        let address_input = cx.new(|cx| {
            TextField::new(
                s.address_placeholder,
                theme.text_primary,
                theme.text_muted,
                theme.row_selected_bg,
                theme.accent,
                cx,
            )
        });
        let search_input = cx.new(|cx| {
            TextField::new(
                s.search_placeholder_in(&initial_title),
                theme.text_primary,
                theme.text_muted,
                theme.row_selected_bg,
                theme.accent,
                cx,
            )
        });
        let rename_input = cx.new(|cx| {
            TextField::new(
                s.rename_placeholder,
                theme.text_primary,
                theme.text_muted,
                theme.row_selected_bg,
                theme.accent,
                cx,
            )
        });

        let subscriptions = Self::wire_input_subscriptions(
            &address_input,
            &search_input,
            &rename_input,
            window,
            cx,
        );

        let mut app = Self {
            workspace,
            config,
            config_path,
            themes_dir,
            skins,
            loader,
            search_engine,
            watcher,
            shell_worker,
            icon_cache: IconCache::new(),
            quick_access: Vec::new(),
            recent_files: Vec::new(),
            drives: Vec::new(),
            wsl_distros: Vec::new(),
            onedrive_folders: Vec::new(),
            this_pc_expanded: true,
            linux_expanded: false,
            expanded_tree_dirs: HashSet::new(),
            tree_children_cache: HashMap::new(),
            tree_generation: 1,
            focus_handle: cx.focus_handle(),
            list_scroll_handle: UniformListScrollHandle::new(),
            grid_scroll_handle: UniformListScrollHandle::new(),
            grid_cols: 1,
            address_input,
            search_input,
            rename_input,
            editing_address: false,
            renaming_path: None,
            pending_rename_path: None,
            ready_rename_path: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_in_flight: false,
            context_menu: None,
            active_popover: None,
            home_tab: HomeSubTab::Recent,
            preview_state: PreviewState::default(),
            next_menu_session_id: 1,
            resizing_col: None,
            resizing_sidebar: None,
            selected_home_item: None,
            startup_fallback_gen,
            pending_title_sync: false,
            toast_message: None,
            last_input_sync: Some((theme.skin_id, theme.is_dark, initial_title)),
            jump_buffer: String::new(),
            jump_last_at: Instant::now(),
            _subscriptions: subscriptions,
        };

        app.apply_window_icon(window);
        app.sync_watcher_and_title(window);
        app.spawn_event_bridge(cx);
        app.focus_handle.focus(window, cx);
        app
    }

    pub fn active_skin(&self) -> &ThemeSkin {
        self.skins
            .iter()
            .find(|s| s.id == self.config.skin_id)
            .or_else(|| self.skins.first())
            .expect("built-in default skin always exists")
    }

    fn handle_list_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.context_menu.is_some()
            || self.active_popover.is_some()
            || self.workspace.active_tab().is_virtual()
            || self.is_any_text_field_focused(window, cx)
        {
            return;
        }
        let ks = &event.keystroke;
        if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
            return;
        }
        if let Some(ch_str) = ks.key_char.as_deref()
            && ch_str.chars().count() == 1
            && let Some(ch) = ch_str.chars().next()
            && ch.is_alphanumeric()
        {
            let now = Instant::now();
            if now.duration_since(self.jump_last_at) > Duration::from_millis(750) {
                self.jump_buffer.clear();
            }
            self.jump_last_at = now;
            self.jump_buffer.push(ch.to_ascii_lowercase());
            if let Some(row) = self
                .workspace
                .active_tab_mut()
                .jump_to_prefix(&self.jump_buffer)
            {
                self.scroll_to_visible_row(row);
                self.refresh_preview_for_selection(cx);
                cx.notify();
            }
        }
    }

    pub fn scroll_to_visible_row(&self, row: usize) {
        if self.config.view_mode == ViewMode::Details {
            self.list_scroll_handle
                .scroll_to_item(row, ScrollStrategy::Nearest);
        } else {
            let grid_row = row / self.grid_cols.max(1);
            self.grid_scroll_handle
                .scroll_to_item(grid_row, ScrollStrategy::Nearest);
        }
    }

    fn move_selection(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        if let Some(row) = self.workspace.active_tab_mut().move_focus(delta, extend) {
            self.scroll_to_visible_row(row);
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }
}

impl Render for ExplorerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_loc = self.workspace.active_tab().location.clone();
        let active_title = self.display_title_for_location(&active_loc);
        if self.pending_title_sync {
            self.pending_title_sync = false;
            let title = format!("{active_title} - rs-explorer");
            window.set_window_title(&title);
        }
        if let Some(new_path) = self.ready_rename_path.take() {
            self.start_rename_path(new_path, window, cx);
        }

        let theme =
            ExplorerTheme::from_skin(self.active_skin(), self.config.theme, window.appearance());

        let sync_key = (theme.skin_id.clone(), theme.is_dark, active_title.clone());
        if self.last_input_sync.as_ref() != Some(&sync_key) {
            let s = current_strings();
            for field in [&self.address_input, &self.search_input, &self.rename_input] {
                field.update(cx, |f, _| {
                    f.update_colors(
                        theme.text_primary,
                        theme.text_muted,
                        theme.row_selected_bg,
                        theme.accent,
                    );
                });
            }
            let placeholder = s.search_placeholder_in(&active_title);
            self.search_input
                .update(cx, |f, cx| f.set_placeholder(placeholder, cx));
            self.last_input_sync = Some(sync_key);
        }

        let titlebar = render_titlebar(self, &theme, window, cx);
        let toolbar = render_toolbar(self, &theme, cx);
        let sidebar = render_sidebar(self, &theme, cx);
        let main_pane = match self.workspace.active_tab().location {
            TabLocation::Home => render_home_view(self, &theme, cx).into_any_element(),
            TabLocation::ThisPc => render_this_pc_view(self, &theme, cx).into_any_element(),
            TabLocation::Network => render_network_view(self, &theme, cx).into_any_element(),
            TabLocation::Linux => render_linux_view(self, &theme, cx).into_any_element(),
            TabLocation::Directory(_) => match self.config.view_mode {
                ViewMode::Details => render_file_list(self, &theme, window, cx).into_any_element(),
                _ => render_icon_grid(self, &theme, window, cx).into_any_element(),
            },
        };
        let side_pane = (self.config.right_pane != RightPaneMode::None)
            .then(|| render_side_pane(self, &theme, cx));
        let statusbar = render_statusbar(self, &theme, cx);
        let popover_overlay = self
            .active_popover
            .clone()
            .map(|pop| render_active_popover(&pop, self, &theme, cx));
        let context_overlay = self
            .context_menu
            .clone()
            .map(|menu| render_context_menu(&menu, &theme, window, cx));

        div()
            .key_context("Explorer")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme.ui_font.clone())
            .bg(theme.window_bg)
            .text_color(theme.text_primary)
            .on_key_down(cx.listener(Self::handle_list_key_down))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some((start_x, start_w)) = this.resizing_sidebar {
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.resizing_sidebar = None;
                        this.persist_config();
                    } else {
                        let cur_x: f32 = event.position.x.into();
                        this.config.sidebar_width =
                            (start_w + (cur_x - start_x)).clamp(176.0, 360.0);
                    }
                    cx.notify();
                    return;
                }
                if let Some((idx, start_x, start_w)) = this.resizing_col {
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.resizing_col = None;
                        this.persist_config();
                    } else if idx < this.config.col_widths.len() {
                        let cur_x: f32 = event.position.x.into();
                        let vp_w: f32 = window.viewport_size().width.into();
                        let sidebar_w = this.config.sidebar_width.clamp(176.0, 360.0);
                        let avail = (vp_w - sidebar_w - 48.0).max(420.0);
                        let others: f32 = this
                            .config
                            .col_widths
                            .iter()
                            .enumerate()
                            .filter_map(|(i, &w)| (i != idx).then_some(w))
                            .sum();
                        let min_w = if idx == 0 { 120.0 } else { 64.0 };
                        let max_w = (avail - others).max(min_w).min(720.0);
                        this.config.col_widths[idx] =
                            (start_w + (cur_x - start_x)).clamp(min_w, max_w);
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    let mut changed = false;
                    if this.resizing_col.take().is_some() {
                        changed = true;
                    }
                    if this.resizing_sidebar.take().is_some() {
                        changed = true;
                    }
                    if changed {
                        this.persist_config();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.go_back(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.go_forward(window, cx)),
            )
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_new_tab(window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                let idx = this.workspace.active_index();
                this.close_tab_at(idx, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.cycle_tab(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                this.cycle_tab(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go_back(window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go_forward(window, cx)))
            .on_action(cx.listener(|this, _: &GoUp, window, cx| this.go_up(window, cx)))
            .on_action(
                cx.listener(|this, _: &Refresh, window, cx| this.refresh_active_tab(window, cx)),
            )
            .on_action(cx.listener(|this, _: &FocusAddressBar, window, cx| {
                this.begin_address_edit(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.dismiss_context_menu(cx);
                this.search_input
                    .update(cx, |f, cx| f.focus_and_select_all(window, cx));
            }))
            .on_action(cx.listener(|this, _: &CancelInlineEdit, window, cx| {
                this.dismiss_context_menu(cx);
                this.editing_address = false;
                this.renaming_path = None;
                if this.workspace.active_tab().is_deep_search() {
                    this.clear_search(window, cx);
                } else {
                    this.focus_list(window, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.context_menu.is_none() {
                    this.move_selection(-1, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.context_menu.is_none() {
                    this.move_selection(1, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                if this.context_menu.is_none() {
                    this.move_selection(-1, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                if this.context_menu.is_none() {
                    this.move_selection(1, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if this.context_menu.is_none() {
                    this.workspace.active_tab_mut().select_all();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, window, cx| {
                if this.context_menu.is_some() {
                    return;
                }
                if this.workspace.active_tab().is_virtual() {
                    if let Some((path, is_dir)) = this.selected_home_item.clone() {
                        this.open_entry_path(path, is_dir, window, cx);
                    }
                } else if let Some(entry) = this.workspace.active_tab().focused_entry().cloned() {
                    let is_dir = entry.is_dir();
                    this.open_entry_path(entry.path, is_dir, window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &NewFolder, window, cx| this.create_new_folder(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &StartRename, window, cx| this.start_rename(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &CopySelected, window, cx| this.copy_selected(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &CutSelected, window, cx| this.cut_selected(window, cx)),
            )
            .on_action(cx.listener(|this, _: &PasteFiles, window, cx| this.paste_here(window, cx)))
            .on_action(cx.listener(|this, _: &DeleteSelected, window, cx| {
                this.delete_selected(false, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &PermanentDeleteSelected, window, cx| {
                    this.delete_selected(true, window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &ShowProperties, window, cx| {
                this.show_properties(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleHidden, _, cx| this.toggle_hidden(cx)))
            .on_action(
                cx.listener(|this, _: &TogglePreviewPane, _, cx| this.toggle_preview_pane(cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleDetailsPane, _, cx| this.toggle_details_pane(cx)),
            )
            .on_action(cx.listener(|this, _: &UndoAction, _, cx| this.undo_last_action(cx)))
            .on_action(cx.listener(|this, _: &RedoAction, _, cx| this.redo_last_action(cx)))
            .on_action(cx.listener(|this, _: &OpenTerminal, _, _| {
                let dir = this.workspace.active_tab().current_path.clone();
                this.shell_worker.send(ShellRequest::OpenTerminal { dir });
            }))
            .child(titlebar)
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(sidebar)
                    .child(main_pane)
                    .when_some(side_pane, |el, sp| el.child(sp)),
            )
            .child(statusbar)
            .when_some(popover_overlay, |el, ov| el.child(ov))
            .when_some(context_overlay, |el, menu| el.child(menu))
    }
}
