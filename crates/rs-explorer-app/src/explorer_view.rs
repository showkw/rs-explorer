use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, NavigationDirection, ParentElement, Render, ScrollStrategy, Styled,
    Subscription, UniformListScrollHandle, Window, div, prelude::*,
};
use rs_explorer_core::config::AppConfig;
use rs_explorer_core::entry::{DriveInfo, QuickAccessItem};
use rs_explorer_core::fs_win::default_start_directory;
use rs_explorer_core::loader::DirectoryLoader;
use rs_explorer_core::search::SearchEngine;
use rs_explorer_core::skin::{ThemeSkin, windows11_native_skin};
use rs_explorer_core::watcher::DirectoryWatcher;
use rs_explorer_shell::{ShellRequest, ShellWorker};
use rs_explorer_view::{ExplorerWorkspace, normalize_user_input};

use crate::actions::{
    CancelInlineEdit, CloseTab, CopySelected, CutSelected, DeleteSelected, FocusAddressBar,
    FocusSearch, GoBack, GoForward, GoUp, MoveDown, MoveUp, NewFolder, NewTab, NextTab,
    OpenSelected, OpenTerminal, PasteFiles, PermanentDeleteSelected, PrevTab, Refresh, SelectAll,
    SelectDown, SelectUp, ShowProperties, StartRename, ToggleHidden,
};
use crate::file_list::render_file_list;
use crate::icon_cache::IconCache;
use crate::input::{TextField, TextFieldEvent};
use crate::sidebar::render_sidebar;
use crate::statusbar::render_statusbar;
use crate::theme::ExplorerTheme;
use crate::titlebar::render_titlebar;
use crate::toolbar::render_toolbar;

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
    pub drives: Vec<DriveInfo>,
    pub focus_handle: FocusHandle,
    pub list_scroll_handle: UniformListScrollHandle,
    pub address_input: Entity<TextField>,
    pub search_input: Entity<TextField>,
    pub rename_input: Entity<TextField>,
    pub editing_address: bool,
    pub renaming_path: Option<PathBuf>,
    pub startup_fallback_gen: Option<u64>,
    pub toast_message: Option<(String, bool)>,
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
        // Never synchronously call `is_dir()` on potentially offline UNC / network paths on the
        // UI thread; let the background loader verify and asynchronously fall back if unreachable.
        let fallback_dir = default_start_directory();
        let start_dir = initial_arg
            .or_else(|| config.last_path.clone())
            .unwrap_or_else(|| fallback_dir.clone());
        let allow_startup_fallback = start_dir != fallback_dir;

        let mut workspace = ExplorerWorkspace::new(
            start_dir.clone(),
            config.show_hidden,
            config.sort_column,
            config.sort_direction,
        );

        let loader = DirectoryLoader::spawn();
        let search_engine = SearchEngine::spawn();
        let watcher = DirectoryWatcher::new(Duration::from_millis(160)).ok();
        let shell_worker = ShellWorker::spawn();

        let initial_tab_id = workspace.active_tab().id;
        let gen_id = loader.request_load(initial_tab_id, start_dir);
        workspace.active_tab_mut().begin_refresh(gen_id);
        loader.request_sidebar_refresh();
        loader.request_skins_reload(themes_dir.clone());

        let active_skin = skins
            .iter()
            .find(|s| s.id == config.skin_id)
            .cloned()
            .unwrap_or_else(windows11_native_skin);
        let theme = ExplorerTheme::from_skin(&active_skin, config.theme, window.appearance());

        let address_input = cx.new(|cx| {
            TextField::new(
                "输入路径或环境变量（如 %USERPROFILE%）",
                theme.text_primary,
                theme.text_muted,
                theme.row_selected_bg,
                theme.accent,
                cx,
            )
        });
        let search_input = cx.new(|cx| {
            TextField::new(
                "筛选当前目录 · 按 Enter 深度搜索 (支持拼音 / ext:rs)",
                theme.text_primary,
                theme.text_muted,
                theme.row_selected_bg,
                theme.accent,
                cx,
            )
        });
        let rename_input = cx.new(|cx| {
            TextField::new(
                "输入新名称",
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
            drives: Vec::new(),
            focus_handle: cx.focus_handle(),
            list_scroll_handle: UniformListScrollHandle::new(),
            address_input,
            search_input,
            rename_input,
            editing_address: false,
            renaming_path: None,
            startup_fallback_gen: allow_startup_fallback.then_some(gen_id),
            toast_message: None,
            jump_buffer: String::new(),
            jump_last_at: Instant::now(),
            _subscriptions: subscriptions,
        };

        app.sync_watcher_and_title(window);
        app.spawn_event_bridge(cx);
        app.focus_handle.focus(window, cx);
        app
    }

    fn wire_input_subscriptions(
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
                        let cur = this.workspace.active_tab().current_path.clone();
                        let target = normalize_user_input(raw, &cur);
                        this.navigate_active_tab(target, window, cx);
                        this.focus_list(window, cx);
                    }
                    TextFieldEvent::Cancel => {
                        this.editing_address = false;
                        this.focus_list(window, cx);
                        cx.notify();
                    }
                    TextFieldEvent::Changed(_) => {}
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
                        this.search_input
                            .update(cx, |f, cx| f.set_text("", None, cx));
                        this.exit_deep_search(cx);
                        this.focus_list(window, cx);
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                rename_input,
                window,
                |this, _, event: &TextFieldEvent, window, cx| match event {
                    TextFieldEvent::Submit(new_name) => {
                        if let Some(src) = this.renaming_path.take() {
                            this.shell_worker.send(ShellRequest::Rename {
                                src,
                                new_name: new_name.clone(),
                            });
                        }
                        this.focus_list(window, cx);
                        cx.notify();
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
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                self.list_scroll_handle
                    .scroll_to_item(row, ScrollStrategy::Nearest);
                cx.notify();
            }
        }
    }

    fn move_selection(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.workspace.active_tab_mut().move_focus(delta, extend) {
            self.list_scroll_handle
                .scroll_to_item(row, ScrollStrategy::Nearest);
            cx.notify();
        }
    }
}

impl Render for ExplorerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme =
            ExplorerTheme::from_skin(self.active_skin(), self.config.theme, window.appearance());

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

        let titlebar = render_titlebar(self, &theme, window, cx);
        let toolbar = render_toolbar(self, &theme, cx);
        let sidebar = render_sidebar(self, &theme, cx);
        let file_list = render_file_list(self, &theme, cx);
        let statusbar = render_statusbar(self, &theme, cx);

        div()
            .key_context("Explorer")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme.ui_font.clone())
            .bg(theme.window_bg)
            .text_color(theme.text_primary)
            .on_key_down(cx.listener(Self::handle_list_key_down))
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
                this.search_input
                    .update(cx, |f, cx| f.focus_and_select_all(window, cx));
            }))
            .on_action(cx.listener(|this, _: &CancelInlineEdit, window, cx| {
                this.editing_address = false;
                this.renaming_path = None;
                if this.workspace.active_tab().is_deep_search() {
                    this.search_input
                        .update(cx, |f, cx| f.set_text("", None, cx));
                    this.exit_deep_search(cx);
                }
                this.focus_list(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.move_selection(-1, false, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.move_selection(1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_selection(-1, true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_selection(1, true, cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.workspace.active_tab_mut().select_all();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, window, cx| {
                if let Some(entry) = this.workspace.active_tab().focused_entry().cloned() {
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
                    .child(file_list),
            )
            .child(statusbar)
    }
}
