use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, NavigationDirection, ParentElement, Render, ScrollEvent, Styled,
    Subscription, UniformListScrollHandle, Window, div, prelude::*,
};
use rs_explorer_core::config::{AppConfig, RightPaneMode, ViewMode};
use rs_explorer_core::entry::{DriveInfo, QuickAccessItem, RecentFileItem};
use rs_explorer_core::fs_win::default_start_directory;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::loader::DirectoryLoader;
use rs_explorer_core::search::{SearchEngine, SearchOptions, SearchScope};
use rs_explorer_core::skin::{ThemeSkin, windows11_native_skin};
use rs_explorer_core::watcher::DirectoryWatcher;
use rs_explorer_core::win_profile::{OneDriveFolder, ShellNewEntry, WslDistro};
use rs_explorer_shell::{ShellRequest, ShellWorker};
use rs_explorer_view::{ExplorerWorkspace, TabLocation};

use crate::actions::{
    CancelInlineEdit, CloseTab, CopySelected, CutSelected, DeleteSelected, FocusAddressBar,
    FocusSearch, GoBack, GoForward, GoUp, MoveDown, MoveUp, NewFolder, NewTab, NextTab,
    OpenContainingFolder, OpenSelected, OpenSettings, OpenTerminal, PasteFiles,
    PermanentDeleteSelected, PrevTab, RedoAction, Refresh, SelectAll, SelectDown, SelectUp,
    ShowProperties, StartRename, ToggleDetailsPane, ToggleHidden, TogglePreviewPane,
    ToggleQuickLook, ToggleSearchPanel, UndoAction,
};
use crate::explorer_ops::marquee_ops::DragUiState;
use crate::explorer_ops::undo_ops::UndoEntry;
use crate::file_list::{render_file_list, render_quick_look};
use crate::icon_cache::IconCache;
use crate::input::TextField;
use crate::search_ui::render_search_panel;
use crate::settings_ui::{SettingsSection, render_settings_view};
use crate::sidebar::render_sidebar;
use crate::statusbar::render_statusbar;
use crate::theme::ExplorerTheme;
use crate::titlebar::render_titlebar;
use crate::toolbar::render_toolbar;
use crate::views::{
    ActivePopover, ContextMenuState, HomeSubTab, PreviewState, render_active_popover,
    render_address_autocomplete, render_context_menu, render_home_view, render_icon_grid,
    render_linux_view, render_network_view, render_side_pane, render_this_pc_view,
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
    pub shell_new_entries: Vec<ShellNewEntry>,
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
    pub settings_search_input: Entity<TextField>,
    pub settings_section: SettingsSection,
    pub settings_search_query: String,
    pub editing_address: bool,
    pub address_draft: String,
    pub address_ac_index: Option<usize>,
    pub search_panel_open: bool,
    pub search_scope: SearchScope,
    pub search_options: SearchOptions,
    pub indexed_entries_count: usize,
    pub indexing_in_progress: bool,
    pub renaming_path: Option<PathBuf>,
    pub pending_rename_path: Option<PathBuf>,
    pub ready_rename_path: Option<PathBuf>,
    pub pending_nav_dir: Option<(u64, Option<PathBuf>, PathBuf)>,
    pub undo_stack: Vec<UndoEntry>,
    pub redo_stack: Vec<UndoEntry>,
    pub undo_in_flight: bool,
    pub cut_paths: HashSet<PathBuf>,
    pub collapsed_groups: HashSet<String>,
    pub quick_look_open: bool,
    pub context_menu: Option<ContextMenuState>,
    pub active_popover: Option<ActivePopover>,
    pub home_tab: HomeSubTab,
    pub preview_state: PreviewState,
    pub next_menu_session_id: u64,
    pub drag: DragUiState,
    pub selected_home_item: Option<(PathBuf, bool)>,
    pub startup_fallback_gen: Option<u64>,
    pub pending_title_sync: bool,
    pub toast_message: Option<(String, bool)>,
    pub(crate) last_input_sync: Option<(String, bool, String)>,
    pub(crate) jump_buffer: String,
    pub(crate) jump_last_at: Instant,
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
        let has_cli_arg = initial_arg.is_some();
        let (initial_location, allow_startup_fallback) = match initial_arg {
            Some(path) => {
                let allow = path != fallback_dir;
                (TabLocation::Directory(path), allow)
            }
            None => {
                if config.startup_open_last_path
                    && let Some(ref last) = config.last_path
                {
                    let allow = *last != fallback_dir;
                    (TabLocation::Directory(last.clone()), allow)
                } else {
                    let default_loc = if config.launch_to_this_pc {
                        TabLocation::ThisPc
                    } else {
                        TabLocation::Home
                    };
                    (default_loc, false)
                }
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

        // Optional multi-tab session restore (skips when launched with an explicit CLI folder arg).
        let mut restored_any = false;
        if !has_cli_arg && config.restore_tabs_on_startup && !config.saved_tabs.is_empty() {
            for dir in &config.saved_tabs {
                let tid = workspace.open_tab(dir.clone());
                let g = loader.request_load(tid, dir.clone());
                workspace.active_tab_mut().begin_refresh(g);
                restored_any = true;
            }
            if restored_any && workspace.tabs().len() > 1 {
                let _ = workspace.close_tab(0);
            }
            if restored_any
                && let Some(ref last) = config.last_path
                && let Some(ix) = workspace
                    .tabs()
                    .iter()
                    .position(|t| t.location.directory_path() == Some(last.as_path()))
            {
                workspace.switch_tab(ix);
            }
        }

        let initial_tab_id = workspace.active_tab().id;
        let startup_fallback_gen =
            if !restored_any && let TabLocation::Directory(ref start_dir) = initial_location {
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
        let settings_search_input = cx.new(|cx| {
            TextField::new(
                s.set_search_placeholder,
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
            &settings_search_input,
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
            shell_new_entries: Vec::new(),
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
            settings_search_input,
            settings_section: SettingsSection::default(),
            settings_search_query: String::new(),
            editing_address: false,
            address_draft: String::new(),
            address_ac_index: None,
            search_panel_open: false,
            search_scope: SearchScope::CurrentDir,
            search_options: SearchOptions::default(),
            indexed_entries_count: 0,
            indexing_in_progress: false,
            renaming_path: None,
            pending_rename_path: None,
            ready_rename_path: None,
            pending_nav_dir: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_in_flight: false,
            cut_paths: HashSet::new(),
            collapsed_groups: HashSet::new(),
            quick_look_open: false,
            context_menu: None,
            active_popover: None,
            home_tab: HomeSubTab::Recent,
            preview_state: PreviewState::default(),
            next_menu_session_id: 1,
            drag: DragUiState::default(),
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
        if let TabLocation::Directory(dir) = app.workspace.active_tab().location.clone() {
            app.apply_folder_view_pref(&dir);
        }
        app.sync_sidebar_expand_to_current();
        app.sync_watcher_and_title(window);
        app.spawn_event_bridge(cx);
        app.focus_handle.focus(window, cx);
        app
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
        if let Some((src_tab_id, expected_dir, target_dir)) = self.pending_nav_dir.take() {
            self.apply_pending_lnk_nav(src_tab_id, expected_dir, target_dir, window, cx);
        }
        self.sync_window_size(window);

        let theme =
            ExplorerTheme::from_skin(self.active_skin(), self.config.theme, window.appearance());
        self.sync_input_theme_if_needed(&theme, &active_title, cx);

        let is_settings = self.workspace.active_tab().location.is_settings();
        let titlebar = render_titlebar(self, &theme, window, cx);
        let toolbar = render_toolbar(self, &theme, cx);
        let sidebar = (!is_settings).then(|| render_sidebar(self, &theme, cx));
        let main_pane = match self.workspace.active_tab().location {
            TabLocation::Home => render_home_view(self, &theme, cx).into_any_element(),
            TabLocation::ThisPc => render_this_pc_view(self, &theme, cx).into_any_element(),
            TabLocation::Network => render_network_view(self, &theme, cx).into_any_element(),
            TabLocation::Linux => render_linux_view(self, &theme, cx).into_any_element(),
            TabLocation::Settings => {
                render_settings_view(self, &theme, window, cx).into_any_element()
            }
            TabLocation::Directory(_) => match self.config.view_mode {
                ViewMode::Details => render_file_list(self, &theme, window, cx).into_any_element(),
                _ => render_icon_grid(self, &theme, window, cx).into_any_element(),
            },
        };
        let side_pane = (!is_settings && self.config.right_pane != RightPaneMode::None)
            .then(|| render_side_pane(self, &theme, cx));
        let statusbar = render_statusbar(self, &theme, cx);
        let popover_overlay = self
            .active_popover
            .clone()
            .map(|pop| render_active_popover(&pop, self, &theme, window, cx));
        let context_overlay = self
            .context_menu
            .clone()
            .map(|menu| render_context_menu(&menu, &theme, window, cx));
        let quick_look_overlay = (self.quick_look_open && !is_settings)
            .then(|| render_quick_look(self, &theme, window, cx));
        let autocomplete_overlay = render_address_autocomplete(self, &theme, cx);
        let marquee_overlay = self.render_marquee_overlay(&theme);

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
                this.handle_drag_mouse_move(event, window, cx);
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                if event.modifiers.control {
                    let dy: f32 = event.delta.pixel_delta(gpui::px(24.0)).y.into();
                    if dy.abs() > 0.1 {
                        this.step_view_zoom(if dy > 0.0 { 1 } else { -1 }, cx);
                        cx.stop_propagation();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.handle_drag_mouse_up(cx);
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
            .on_action(cx.listener(|this, _: &ToggleSearchPanel, window, cx| {
                this.dismiss_context_menu(cx);
                this.search_panel_open = !this.search_panel_open;
                if this.search_panel_open {
                    this.search_input
                        .update(cx, |f, cx| f.focus_and_select_all(window, cx));
                } else {
                    this.focus_list(window, cx);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenContainingFolder, window, cx| {
                this.open_selected_containing_folder(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelInlineEdit, window, cx| {
                this.dismiss_context_menu(cx);
                this.drag.marquee = None;
                this.drag.dragging_tab = None;
                this.quick_look_open = false;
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
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.toggle_settings_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleQuickLook, _, cx| {
                this.toggle_quick_look(cx);
            }))
            .child(titlebar)
            .child(toolbar)
            .when(
                !is_settings
                    && (self.search_panel_open || self.workspace.active_tab().is_deep_search()),
                |el| el.child(render_search_panel(self, &theme, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .when_some(sidebar, |el, sb| el.child(sb))
                    .child(main_pane)
                    .when_some(side_pane, |el, sp| el.child(sp)),
            )
            .child(statusbar)
            .when_some(marquee_overlay, |el, mq| el.child(mq))
            .when_some(popover_overlay, |el, ov| el.child(ov))
            .when_some(autocomplete_overlay, |el, ac| el.child(ac))
            .when_some(context_overlay, |el, menu| el.child(menu))
            .when_some(quick_look_overlay, |el, ql| el.child(ql))
    }
}
