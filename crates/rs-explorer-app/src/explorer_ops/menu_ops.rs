use std::path::PathBuf;

use gpui::{ClipboardItem, Context, Pixels, Point, Window};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_shell::ShellRequest;
use rs_explorer_view::{SelectionMode, TabLocation};

use crate::explorer_view::ExplorerApp;
use crate::views::{ContextMenuState, ContextMenuTarget};

impl ExplorerApp {
    /// Resolve authentic display title for a location (e.g. `C:\` -> `本地磁盘 (C:)`,
    /// Known Folders like `Desktop` -> `桌面`).
    #[must_use]
    pub fn display_title_for_location(&self, loc: &TabLocation) -> String {
        if let TabLocation::Directory(path) = loc {
            if let Some(drive) = self.drives.iter().find(|d| d.root_path == *path) {
                return drive.display_name();
            }
            if let Some(qa) = self
                .quick_access
                .iter()
                .find(|q| q.id != "home" && q.path == *path)
            {
                return qa.label.clone();
            }
        }
        loc.title()
    }

    pub fn dismiss_context_menu(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if let Some(menu) = self.context_menu.take() {
            self.shell_worker.send(ShellRequest::DismissContextMenu {
                session_id: menu.session_id,
            });
            changed = true;
        }
        if self.overflow_menu_open {
            self.overflow_menu_open = false;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub fn open_row_context_menu(
        &mut self,
        row_idx: usize,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row_entry = self.workspace.active_tab().visible_entry(row_idx).cloned();
        let Some(entry) = row_entry else {
            return;
        };
        if !self.workspace.active_tab().is_selected(&entry.path) {
            self.workspace
                .active_tab_mut()
                .select_row(row_idx, SelectionMode::Replace);
        }
        let paths = self.selected_path_vec();
        if paths.is_empty() {
            return;
        }
        let refresh_dir = self.workspace.active_tab().current_path.clone();
        let primary_is_dir = entry.is_dir();
        self.open_gpui_menu(
            position,
            ContextMenuTarget::Entries {
                paths: paths.clone(),
                primary_path: entry.path,
                primary_is_dir,
                in_directory_list: true,
            },
            paths,
            false,
            refresh_dir,
            cx,
        );
    }

    pub fn open_background_context_menu(
        &mut self,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.open_gpui_menu(
            position,
            ContextMenuTarget::Background { dir: dir.clone() },
            vec![dir.clone()],
            true,
            dir,
            cx,
        );
    }

    pub fn open_path_context_menu(
        &mut self,
        path: PathBuf,
        is_dir: bool,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let refresh_dir = path.parent().map_or_else(|| path.clone(), PathBuf::from);
        self.open_gpui_menu(
            position,
            ContextMenuTarget::Entries {
                paths: vec![path.clone()],
                primary_path: path.clone(),
                primary_is_dir: is_dir,
                in_directory_list: false,
            },
            vec![path],
            false,
            refresh_dir,
            cx,
        );
    }

    fn open_gpui_menu(
        &mut self,
        position: Point<Pixels>,
        target: ContextMenuTarget,
        native_paths: Vec<PathBuf>,
        is_background: bool,
        refresh_dir: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        let session_id = self.next_menu_session_id;
        self.next_menu_session_id = self.next_menu_session_id.wrapping_add(1);
        self.context_menu = Some(ContextMenuState {
            session_id,
            position,
            target,
            show_extended: false,
            native_items: None,
            native_error: None,
            hovered_submenu: None,
        });
        // Pre-fetch real Windows Shell extensions off the UI thread so "Show more options"
        // renders instantaneously inside our own themed GPUI window.
        self.shell_worker.send(ShellRequest::PrepareContextMenu {
            session_id,
            paths: native_paths,
            is_background,
            refresh_dir,
        });
        cx.notify();
    }

    pub fn show_extended_context_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut menu) = self.context_menu {
            menu.show_extended = true;
            menu.hovered_submenu = None;
            cx.notify();
        }
    }

    pub fn set_hovered_submenu(&mut self, idx: Option<usize>, cx: &mut Context<Self>) {
        if let Some(ref mut menu) = self.context_menu
            && menu.hovered_submenu != idx
        {
            menu.hovered_submenu = idx;
            cx.notify();
        }
    }

    pub fn invoke_native_menu_command(
        &mut self,
        session_id: u64,
        cmd_id: u32,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.shell_worker
            .send(ShellRequest::InvokeContextMenu { session_id, cmd_id });
        cx.notify();
    }

    pub fn copy_paths_as_text(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let joined = paths
            .iter()
            .map(|p| format!("\"{}\"", p.display()))
            .collect::<Vec<_>>()
            .join("\r\n");
        if !joined.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(joined));
            self.toast_message = Some((current_strings().msg_path_copied.to_string(), false));
            cx.notify();
        }
    }

    pub fn toggle_compact_mode(&mut self, cx: &mut Context<Self>) {
        self.config.compact_mode = !self.config.compact_mode;
        self.config.compact_mode_override = Some(self.config.compact_mode);
        self.persist_config();
        cx.notify();
    }

    pub fn open_path_in_new_window(&self, dir: PathBuf) {
        if let Ok(exe) = std::env::current_exe() {
            self.shell_worker
                .send(ShellRequest::OpenNewWindow { exe, dir });
        }
    }
}
