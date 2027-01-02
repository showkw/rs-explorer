use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{ClipboardItem, Context, KeyDownEvent, ScrollStrategy, Window, WindowBounds};
use rs_explorer_core::config::{AppConfig, ThemePreference, ViewMode};
use rs_explorer_core::i18n::{UiLocale, current_strings, set_runtime_locale, system_locale};
use rs_explorer_core::search::cached_index_dir;
use rs_explorer_core::skin::ThemeSkin;
use rs_explorer_core::sort::GroupBy;
use rs_explorer_core::win_profile::{ShellNewEntry, read_windows_explorer_prefs};
use rs_explorer_shell::{CreateShellNewArgs, ShellRequest};
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;
use crate::settings_ui::SettingsSection;
use crate::views::ActivePopover;

impl ExplorerApp {
    pub fn active_skin(&self) -> &ThemeSkin {
        if let Some(ref hc) = self.integrations.high_contrast_skin {
            return hc;
        }
        self.skins
            .iter()
            .find(|s| s.id == self.config.skin_id)
            .or_else(|| self.skins.first())
            .expect("built-in default skin always exists")
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = match self.config.theme {
            ThemePreference::System => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::System,
        };
        self.refresh_high_contrast_async(cx);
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
        self.toast_message = Some((current_strings().skin_switched(next.display_name()), false));
        self.persist_config();
        cx.notify();
    }

    pub(crate) fn handle_list_key_down(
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
        if self.handle_special_list_key(ks, window, cx) {
            return;
        }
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
        match self.config.view_mode {
            ViewMode::Details => {
                let slot = if self.config.group_by != GroupBy::None {
                    self.grouped_slot_for_visible_row(row).unwrap_or(row)
                } else {
                    row
                };
                self.list_scroll_handle
                    .scroll_to_item(slot, ScrollStrategy::Nearest);
            }
            ViewMode::List => self.scroll_list_mode_to_row(row),
            _ => {
                let grid_row = row / self.grid_cols.max(1);
                self.grid_scroll_handle
                    .scroll_to_item(grid_row, ScrollStrategy::Nearest);
            }
        }
    }

    pub fn open_breadcrumb_menu(
        &mut self,
        parent: Option<PathBuf>,
        x: f32,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref dir) = parent
            && !self.tree_children_cache.contains_key(dir)
        {
            self.loader.request_tree_children(
                self.tree_generation,
                dir.clone(),
                self.workspace.show_hidden,
                self.workspace.show_super_hidden,
            );
        }
        self.context_menu = None;
        self.active_popover = Some(ActivePopover::BreadcrumbMenu { parent, x });
        cx.notify();
    }

    /// Native Windows Explorer `Ctrl+ScrollWheel` smooth view-mode zoom stepping.
    pub fn step_view_zoom(&mut self, delta: i32, cx: &mut Context<Self>) {
        const ORDER: [ViewMode; 6] = [
            ViewMode::Details,
            ViewMode::List,
            ViewMode::SmallIcons,
            ViewMode::MediumIcons,
            ViewMode::LargeIcons,
            ViewMode::ExtraLargeIcons,
        ];
        let cur = ORDER
            .iter()
            .position(|&m| m == self.config.view_mode)
            .unwrap_or(0);
        let next = (cur as isize + delta as isize).clamp(0, (ORDER.len() - 1) as isize) as usize;
        if ORDER[next] != self.config.view_mode {
            self.set_view_mode(ORDER[next], cx);
        }
    }

    /// Persist user window position, size, and maximized state cleanly without clobbering
    /// the windowed restore bounds while maximized.
    pub fn sync_window_size(&mut self, window: &Window) {
        match window.window_bounds() {
            WindowBounds::Maximized(_) | WindowBounds::Fullscreen(_) => {
                if !self.config.window_maximized {
                    self.config.window_maximized = true;
                    self.persist_config();
                }
            }
            WindowBounds::Windowed(b) => {
                let x = f32::from(b.origin.x);
                let y = f32::from(b.origin.y);
                let w = f32::from(b.size.width).clamp(640.0, 3840.0);
                let h = f32::from(b.size.height).clamp(420.0, 2160.0);
                let pos_changed = self.config.window_x.is_none_or(|ox| (ox - x).abs() >= 8.0)
                    || self.config.window_y.is_none_or(|oy| (oy - y).abs() >= 8.0);
                let size_changed = (w - self.config.window_width).abs() >= 8.0
                    || (h - self.config.window_height).abs() >= 8.0;
                if self.config.window_maximized || pos_changed || size_changed {
                    self.config.window_maximized = false;
                    self.config.window_x = Some(x);
                    self.config.window_y = Some(y);
                    self.config.window_width = w;
                    self.config.window_height = h;
                    self.persist_config();
                }
            }
        }
    }

    pub fn create_shell_new_entry(&mut self, entry: ShellNewEntry, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker
            .send(ShellRequest::CreateShellNew(CreateShellNewArgs {
                dir,
                base_stem: entry.label,
                ext: entry.ext,
                kind: entry.kind,
            }));
        cx.notify();
    }

    /// Open (or focus existing) independent Argus-style Settings tab at `section`.
    pub fn open_settings_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        self.settings_section = section;
        if let Some(idx) = self
            .workspace
            .tabs()
            .iter()
            .position(|t| t.location.is_settings())
        {
            self.workspace.switch_tab(idx);
            self.sync_active_tab_chrome(window, cx);
            return;
        }
        let fallback = self.workspace.active_tab().current_path.clone();
        self.workspace.open_tab_at(TabLocation::Settings, fallback);
        self.sync_active_tab_chrome(window, cx);
    }

    /// Toggle the independent Settings tab when clicking the top-right `设置` button.
    pub fn toggle_settings_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.active_tab().location.is_settings() {
            if self.workspace.tabs().len() > 1 {
                let idx = self.workspace.active_index();
                self.close_tab_at(idx, window, cx);
            } else {
                self.navigate_location(TabLocation::Home, window, cx);
            }
        } else {
            self.open_settings_section(SettingsSection::Appearance, window, cx);
        }
    }

    pub fn toggle_show_libraries(&mut self, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        self.config.show_libraries = !self.config.show_libraries;
        self.config.show_libraries_override = Some(self.config.show_libraries);
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_col_created(&mut self, cx: &mut Context<Self>) {
        self.config.show_col_created = !self.config.show_col_created;
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_col_attributes(&mut self, cx: &mut Context<Self>) {
        self.config.show_col_attributes = !self.config.show_col_attributes;
        self.persist_config();
        cx.notify();
    }

    /// Launch native Windows "Folder Options" dialog off the UI thread.
    pub fn open_windows_folder_options(&mut self, cx: &mut Context<Self>) {
        self.active_popover = None;
        self.shell_worker.send(ShellRequest::OpenFolderOptions);
        cx.notify();
    }

    /// Open a URL or external target via the non-blocking COM STA worker.
    pub fn open_external_url(&self, url: &str, window: &Window) {
        self.shell_worker.send(ShellRequest::OpenTarget {
            hwnd: super::extract_hwnd(window),
            target: url.to_string(),
            work_dir: None,
        });
    }

    /// Instantly switch UI language across all 7 built-in external JSON dictionaries without restart.
    pub fn set_ui_language(
        &mut self,
        locale: Option<UiLocale>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        set_runtime_locale(locale);
        self.config.language = locale.map(|l| l.tag().to_string());
        self.persist_config();
        let s = current_strings();
        self.address_input
            .update(cx, |f, cx| f.set_placeholder(s.address_placeholder, cx));
        self.rename_input
            .update(cx, |f, cx| f.set_placeholder(s.rename_placeholder, cx));
        self.settings_search_input
            .update(cx, |f, cx| f.set_placeholder(s.set_search_placeholder, cx));
        self.last_input_sync = None;
        self.apply_window_icon(window);
        self.sync_taskbar_jump_list();
        self.sync_watcher_and_title(window);
        crate::actions::window_host::defer_host_locale_sync(cx.entity_id(), cx);
        cx.notify();
    }

    pub fn set_theme_preference(&mut self, pref: ThemePreference, cx: &mut Context<Self>) {
        if self.config.theme != pref {
            self.config.theme = pref;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn set_skin_by_id(&mut self, skin_id: String, cx: &mut Context<Self>) {
        if self.config.skin_id != skin_id {
            self.config.skin_id = skin_id;
            self.persist_config();
            let s = current_strings();
            let name = self.active_skin().display_name().to_string();
            self.toast_message = Some((s.skin_switched(&name), false));
            cx.notify();
        }
    }

    pub fn set_show_super_hidden(&mut self, show: bool, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        self.config.show_super_hidden = show;
        self.config.show_super_hidden_override = Some(show);
        self.workspace.set_show_super_hidden(show);
        self.invalidate_and_reload_tree_cache();
        self.persist_config();
        cx.notify();
    }

    pub fn set_startup_mode(&mut self, mode: StartupMode, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        match mode {
            StartupMode::Home => {
                self.config.launch_to_this_pc = false;
                self.config.launch_to_this_pc_override = Some(false);
                self.config.startup_open_last_path = false;
            }
            StartupMode::ThisPc => {
                self.config.launch_to_this_pc = true;
                self.config.launch_to_this_pc_override = Some(true);
                self.config.startup_open_last_path = false;
            }
            StartupMode::LastPath => {
                self.config.startup_open_last_path = true;
            }
        }
        self.persist_config();
        cx.notify();
    }

    /// Read-only async re-sync of Explorer preferences from native Windows registry off UI thread.
    pub fn resync_from_windows_prefs(&mut self, cx: &mut Context<Self>) {
        let rev = self.drag.prefs_rev;
        cx.spawn(async move |this, cx| {
            let prefs = cx
                .background_executor()
                .spawn(async { read_windows_explorer_prefs() })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.drag.prefs_rev != rev {
                    return;
                }
                app.config.show_hidden = prefs.show_hidden;
                app.config.show_hidden_override = None;
                app.config.show_super_hidden = prefs.show_super_hidden;
                app.config.show_super_hidden_override = None;
                app.config.hide_file_ext = prefs.hide_file_ext;
                app.config.hide_file_ext_override = None;
                app.config.compact_mode = prefs.compact_mode;
                app.config.compact_mode_override = None;
                app.config.launch_to_this_pc = prefs.launch_to_this_pc;
                app.config.launch_to_this_pc_override = None;
                app.config.expand_to_current_folder = prefs.expand_to_current_folder;
                app.config.expand_to_current_folder_override = None;
                app.config.show_libraries = prefs.show_libraries;
                app.config.show_libraries_override = None;
                app.config.startup_open_last_path = false;
                if app.workspace.show_hidden != prefs.show_hidden {
                    app.workspace.toggle_hidden();
                }
                app.workspace.set_show_super_hidden(prefs.show_super_hidden);
                app.invalidate_and_reload_tree_cache();
                app.persist_config();
                cx.notify();
            });
        })
        .detach();
    }

    /// Restore `rs-explorer` preferences to clean defaults while keeping Windows registry untouched.
    pub fn restore_default_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        let favs = self.config.favorites.clone();
        let last = self.config.last_path.clone();
        self.config = AppConfig {
            favorites: favs,
            last_path: last,
            ..AppConfig::default()
        };
        set_runtime_locale(None);
        if self.workspace.show_hidden != self.config.show_hidden {
            self.workspace.toggle_hidden();
        }
        self.workspace
            .set_show_super_hidden(self.config.show_super_hidden);
        self.invalidate_and_reload_tree_cache();
        self.last_input_sync = None;
        self.apply_window_icon(window);
        self.sync_taskbar_jump_list();
        crate::actions::window_host::set_host_single_instance(
            self.config.single_instance,
            cx.entity_id(),
            cx,
        );
        crate::actions::window_host::set_host_keep_in_tray(
            self.config.keep_in_tray,
            cx.entity_id(),
            cx,
        );
        crate::actions::window_host::defer_host_locale_sync(cx.entity_id(), cx);
        self.persist_config();
        self.sync_watcher_and_title(window);
        cx.notify();
    }

    /// Copy sanitized diagnostic info for GitHub issue reports (zero username or private paths).
    pub fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let s = current_strings();
        let idx_drive = cached_index_dir()
            .and_then(|p| p.to_string_lossy().chars().next())
            .map_or_else(|| "fallback".to_string(), |c| format!("{c}:"));
        let report = format!(
            "rs-explorer v{}\nOS: {} ({})\nLocale: {}\nSkin: {} ({:?})\nView: {:?}\nDrives: {}\nIndexed entries: {} (cache drive: {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            system_locale().tag(),
            self.config.skin_id,
            self.config.theme,
            self.config.view_mode,
            self.drives.len(),
            self.indexed_entries_count,
            idx_drive,
        );
        cx.write_to_clipboard(ClipboardItem::new_string(report));
        self.toast_message = Some((s.about_diag_copied.to_string(), false));
        cx.notify();
    }

    /// Toggle `Space` Quick Look preview overlay on the focused file/folder.
    pub fn toggle_quick_look(&mut self, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        if self.quick_look_open {
            self.quick_look_open = false;
            cx.notify();
            return;
        }
        if self.workspace.active_tab().focused_entry().is_some() {
            self.dismiss_context_menu(cx);
            self.quick_look_open = true;
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }

    pub fn set_group_by(&mut self, group_by: GroupBy, cx: &mut Context<Self>) {
        if self.config.group_by != group_by {
            self.config.group_by = group_by;
            self.collapsed_groups.clear();
            self.record_current_folder_view();
            self.persist_config();
            cx.notify();
        }
    }

    pub fn toggle_group_collapsed(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed_groups.remove(&key) {
            self.collapsed_groups.insert(key);
        }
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
            return;
        }
        if let Some(zip_root) = self.workspace.active_tab().active_zip_root.clone()
            && let Ok(rel) = path.strip_prefix(&zip_root)
        {
            let inner = rel.to_string_lossy().replace('\\', "/");
            if !inner.is_empty() {
                self.shell_worker.send(ShellRequest::OpenZipMember {
                    hwnd: super::extract_hwnd(window),
                    zip_path: zip_root,
                    member: inner,
                });
                return;
            }
        }
        if rs_explorer_core::archive_fs::is_zip_ext(&path) {
            self.navigate_active_tab(path, window, cx);
            return;
        }
        let tab = self.workspace.active_tab();
        self.shell_worker.send(ShellRequest::Open {
            hwnd: super::extract_hwnd(window),
            path,
            tab_id: tab.id,
            expected_dir: tab
                .location
                .directory_path()
                .map(std::path::Path::to_path_buf),
        });
    }

    /// Record currently open directory tabs for optional session restore on next launch.
    pub(crate) fn sync_saved_tabs_config(&mut self) {
        let dirs: Vec<PathBuf> = self
            .workspace
            .tabs()
            .iter()
            .filter_map(|t| {
                t.location
                    .directory_path()
                    .map(std::path::Path::to_path_buf)
            })
            .take(16)
            .collect();
        self.config.saved_tabs = dirs;
    }

    pub fn toggle_restore_tabs(&mut self, cx: &mut Context<Self>) {
        self.config.restore_tabs_on_startup = !self.config.restore_tabs_on_startup;
        self.sync_saved_tabs_config();
        self.persist_config();
        cx.notify();
    }

    /// Trigger non-blocking child directory lookup for address bar real-time path auto-complete.
    pub(crate) fn update_address_autocomplete(&mut self, raw: &str, cx: &mut Context<Self>) {
        self.address_draft = raw.to_string();
        let tab = self.workspace.active_tab();
        let base_dir = if tab.is_virtual() {
            std::path::Path::new("")
        } else {
            tab.current_path.as_path()
        };
        if let Some((parent, _)) = crate::views::split_address_prefix(raw, base_dir)
            && !self.tree_children_cache.contains_key(&parent)
        {
            self.loader.request_tree_children(
                self.tree_generation,
                parent,
                self.workspace.show_hidden,
                self.workspace.show_super_hidden,
            );
        }
        cx.notify();
    }

    /// Open a local directory (themes, config, index cache) in a new Explorer tab cleanly
    /// without blocking the UI thread on synchronous `exists()` checks.
    pub fn open_dir_in_new_tab(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = self.workspace.open_tab(dir.clone());
        let gen_id = self.loader.request_load(tab_id, dir);
        self.workspace.active_tab_mut().begin_refresh(gen_id);
        self.sync_active_tab_chrome(window, cx);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupMode {
    Home,
    ThisPc,
    LastPath,
}
