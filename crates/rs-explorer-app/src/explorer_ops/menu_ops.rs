use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{ClipboardItem, Context, Pixels, Point, RenderImage, ScrollHandle, Window};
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
        if self.active_popover.take().is_some() {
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
        let primary_pinned = primary_is_dir && self.is_pinned_quick_access(&entry.path);
        let primary_favorite = !primary_is_dir && self.is_favorite_path(&entry.path);
        let primary_icon =
            self.icon_cache
                .entry_icon_for_path(&entry.path, &entry.extension, primary_is_dir);
        self.open_gpui_menu(
            position,
            ContextMenuTarget::Entries {
                paths: paths.clone(),
                primary_path: entry.path,
                primary_is_dir,
                primary_pinned,
                primary_favorite,
                in_directory_list: true,
            },
            primary_icon,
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
            None,
            vec![dir.clone()],
            true,
            dir,
            cx,
        );
    }

    pub fn open_this_pc_context_menu(
        &mut self,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this_pc_clsid = PathBuf::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}");
        let refresh_dir = self.workspace.active_tab().current_path.clone();
        self.open_gpui_menu(
            position,
            ContextMenuTarget::ThisPc {
                expanded: self.this_pc_expanded,
            },
            None,
            vec![this_pc_clsid],
            false,
            refresh_dir,
            cx,
        );
    }

    pub fn open_drive_context_menu(
        &mut self,
        root: PathBuf,
        in_sidebar: bool,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let expanded = self.expanded_tree_dirs.contains(&root);
        let pinned = self.is_pinned_quick_access(&root);
        let icon = self.icon_cache.path_small_icon(&root);
        self.open_gpui_menu(
            position,
            ContextMenuTarget::Drive {
                root: root.clone(),
                expanded,
                pinned,
                in_sidebar,
            },
            icon,
            vec![root.clone()],
            false,
            root,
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
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let primary_pinned = is_dir && self.is_pinned_quick_access(&path);
        let primary_favorite = !is_dir && self.is_favorite_path(&path);
        let primary_icon = self.icon_cache.entry_icon_for_path(&path, &ext, is_dir);
        self.open_gpui_menu(
            position,
            ContextMenuTarget::Entries {
                paths: vec![path.clone()],
                primary_path: path.clone(),
                primary_is_dir: is_dir,
                primary_pinned,
                primary_favorite,
                in_directory_list: false,
            },
            primary_icon,
            vec![path],
            false,
            refresh_dir,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn open_gpui_menu(
        &mut self,
        position: Point<Pixels>,
        target: ContextMenuTarget,
        primary_icon: Option<Arc<RenderImage>>,
        native_paths: Vec<PathBuf>,
        is_background: bool,
        refresh_dir: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        let session_id = self.next_menu_session_id;
        self.next_menu_session_id = self.next_menu_session_id.wrapping_add(1);
        let modern_verbs = if self.integrations.modern_verbs.is_empty() {
            Vec::new()
        } else {
            match &target {
                ContextMenuTarget::Entries {
                    paths,
                    primary_is_dir,
                    ..
                } => {
                    let (all_files, all_dirs) = if paths.len() <= 1 {
                        (!*primary_is_dir, *primary_is_dir)
                    } else {
                        // Single linear O(N) scan with early exit once both files & dirs are seen.
                        let (mut has_file, mut has_dir) = (false, false);
                        for entry in self.workspace.active_tab().selected_entries() {
                            if entry.is_dir() {
                                has_dir = true;
                            } else {
                                has_file = true;
                            }
                            if has_file && has_dir {
                                break;
                            }
                        }
                        if !has_file && !has_dir {
                            (!*primary_is_dir, *primary_is_dir)
                        } else {
                            (has_file && !has_dir, has_dir && !has_file)
                        }
                    };
                    self.integrations
                        .modern_verbs
                        .iter()
                        .filter(|v| v.scope.matches_selection(false, all_files, all_dirs))
                        .cloned()
                        .collect()
                }
                ContextMenuTarget::Background { .. } => self
                    .integrations
                    .modern_verbs
                    .iter()
                    .filter(|v| v.scope.matches_selection(true, false, false))
                    .cloned()
                    .collect(),
                _ => Vec::new(),
            }
        };
        self.context_menu = Some(ContextMenuState {
            session_id,
            position,
            target,
            primary_icon,
            show_extended: false,
            native_items: None,
            native_error: None,
            modern_verbs,
            hovered_submenu: None,
            scroll_handle: ScrollHandle::new(),
        });
        // Pre-fetch real Windows Shell extensions off the UI thread so both Layer 1 app extensions
        // and "Show more options" render instantaneously inside our own themed GPUI window.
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
            menu.scroll_handle = ScrollHandle::new();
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
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        self.config.compact_mode = !self.config.compact_mode;
        self.config.compact_mode_override = Some(self.config.compact_mode);
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_hide_file_ext(&mut self, cx: &mut Context<Self>) {
        self.drag.prefs_rev = self.drag.prefs_rev.wrapping_add(1);
        self.config.hide_file_ext = !self.config.hide_file_ext;
        self.config.hide_file_ext_override = Some(self.config.hide_file_ext);
        self.persist_config();
        cx.notify();
    }

    #[must_use]
    pub fn is_pinned_quick_access(&self, path: &Path) -> bool {
        self.quick_access.iter().any(|q| {
            q.is_pinned
                && q.path
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&path.as_os_str().to_string_lossy())
        })
    }

    pub fn open_with_path(&self, path: PathBuf, window: &mut Window) {
        self.shell_worker.send(ShellRequest::OpenWith {
            hwnd: super::extract_hwnd(window),
            path,
        });
    }

    pub fn run_as_admin_path(&self, path: PathBuf, window: &mut Window) {
        self.shell_worker.send(ShellRequest::RunAsAdmin {
            hwnd: super::extract_hwnd(window),
            path,
        });
    }

    pub fn create_new_text_file(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::CreateTextFile {
            dir,
            base_stem: current_strings().cmd_new_text_doc.to_string(),
        });
        cx.notify();
    }

    pub fn create_new_bmp_file(&mut self, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::CreateBmpFile {
            dir,
            base_stem: current_strings().cmd_new_bmp.to_string(),
        });
        cx.notify();
    }

    pub fn create_new_empty_zip(&mut self, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::CreateEmptyZip {
            dir,
            base_stem: current_strings().cmd_new_zip.to_string(),
        });
        cx.notify();
    }

    pub fn open_new_shortcut_wizard(&mut self, cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker
            .send(ShellRequest::OpenNewShortcutWizard { dir });
        cx.notify();
    }

    pub fn compress_paths_to_zip(&self, paths: Vec<PathBuf>) {
        let Some(refresh_dir) = paths.first().and_then(|p| p.parent()).map(PathBuf::from) else {
            return;
        };
        self.shell_worker
            .send(ShellRequest::CompressToZip { paths, refresh_dir });
    }

    pub fn extract_archive_path(&self, archive: PathBuf) {
        let Some(refresh_dir) = archive.parent().map(PathBuf::from) else {
            return;
        };
        self.shell_worker.send(ShellRequest::ExtractArchive {
            archive,
            refresh_dir,
        });
    }

    pub fn toggle_pin_quick_access(
        &mut self,
        path: PathBuf,
        currently_pinned: bool,
        cx: &mut Context<Self>,
    ) {
        // Sidebar refresh fires on `ShellEvent::QuickAccessChanged` once the STA thread commits.
        self.shell_worker.send(ShellRequest::PinQuickAccess {
            path,
            pin: !currently_pinned,
        });
        cx.notify();
    }

    pub fn open_path_in_new_window(&self, dir: PathBuf) {
        if let Ok(exe) = std::env::current_exe() {
            self.shell_worker.send(ShellRequest::OpenNewWindow {
                exe,
                dir: Some(dir),
                virtual_loc: None,
                detach_tab_id: None,
            });
        }
    }
}
