pub(crate) mod archive_dotnet;
pub(crate) mod jump_list;
pub(crate) mod recycle;
mod recycle_sink;
#[cfg(test)]
mod recycle_tests;
mod request;
pub(crate) mod taskbar_identity;
pub(crate) mod terminal;
pub(crate) mod tray;
mod undo;

use crossbeam_channel::{Receiver, Sender, unbounded};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

#[cfg(windows)]
use crate::worker_guard::ComStaGuard;
pub use crate::worker_guard::wait_for_in_flight_mutations;
use crate::worker_guard::{MutationGuard, is_mutating_request};
pub use jump_list::{
    APP_USER_MODEL_ID, JumpListEntry, escape_win32_jump_arg, set_app_user_model_id,
};
pub use recycle::{
    RecycleDeleteOutcome, RecycledItem, RestoredRecycleItem, delete_paths_capturing_recycled,
    restore_recycled_items, sibling_recycle_metadata_path,
};
pub use request::ShellRequest;
pub use taskbar_identity::{
    apply_window_taskbar_identity, clear_window_taskbar_identity, format_relaunch_command,
    format_relaunch_icon_resource, sanitize_taskbar_display_name,
};
pub use tray::{SystemTrayHost, TrayEvent, TrayLabels, wait_for_tray_shutdown};
pub use undo::{RenameOrigin, ShellEvent, UndoRecycleItem};
use undo::{created_item_event, err_only, info_evt};

use crate::context_menu::show_native_context_menu;
use crate::native_menu::{NativeMenuSession, prepare_native_menu_session};
use crate::ops::{
    ClipboardMode, FileOpOutcome, create_folder, open_in_terminal, open_path,
    paste_clipboard_files, read_clipboard_files_with_seq, reconcile_cut_clipboard, rename_path,
    show_properties, write_clipboard_files_checked,
};
use crate::shell_ext::{
    compress_to_zip, create_bmp_file, create_empty_zip, create_shell_new_file, create_shortcut,
    create_shortcut_in_dir, create_text_file, extract_archive, is_navigable_shortcut_target,
    open_folder_options, open_network_drive_dialog, open_new_shortcut_wizard, open_with_dialog,
    pin_quick_access, resolve_shortcut_target, run_as_admin,
};

struct QueuedRequest {
    req: ShellRequest,
    _guard: Option<MutationGuard>,
}

/// Dedicated COM STA thread isolating all Windows Shell interactions from GPUI rendering.
pub struct ShellWorker {
    req_tx: Sender<QueuedRequest>,
    evt_rx: Receiver<ShellEvent>,
    shutdown: Arc<AtomicBool>,
}

impl ShellWorker {
    #[must_use]
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = unbounded::<QueuedRequest>();
        let (evt_tx, evt_rx) = unbounded::<ShellEvent>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shut = Arc::clone(&shutdown);

        // Detached COM STA thread: finishes any in-flight or queued file mutation, skips queued
        // non-mutating probes on shutdown, and cleans up COM on the same STA thread.
        let _ = thread::Builder::new()
            .name("rs-explorer-shell-sta".to_string())
            .spawn(move || run_sta_loop(req_rx, evt_tx, worker_shut));

        Self {
            req_tx,
            evt_rx,
            shutdown,
        }
    }

    pub fn send(&self, request: ShellRequest) {
        // Acquire `MutationGuard` BEFORE enqueuing so closing the last window waits for queued
        // mutations even if the STA thread is currently busy with an earlier request.
        let guard = is_mutating_request(&request).then(MutationGuard::enter);
        let _ = self.req_tx.send(QueuedRequest {
            req: request,
            _guard: guard,
        });
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<ShellEvent> {
        &self.evt_rx
    }
}

impl Drop for ShellWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = self.req_tx.send(QueuedRequest {
            req: ShellRequest::Shutdown,
            _guard: None,
        });
    }
}

fn run_sta_loop(
    req_rx: Receiver<QueuedRequest>,
    evt_tx: Sender<ShellEvent>,
    shutdown: Arc<AtomicBool>,
) {
    #[cfg(windows)]
    let _com_guard = ComStaGuard::init();
    let mut active_menu: Option<(u64, NativeMenuSession)> = None;
    // Tracks `(write_id, Some(seq))` on successful `ClipboardWrite` or `(write_id, None)` on
    // failure so dependent `ReadClipboardForPaste { after_write_id }` only pastes that exact batch.
    let mut last_write_result: Option<(u64, Option<u32>)> = None;

    while let Ok(queued) = req_rx.recv() {
        let QueuedRequest { req, _guard } = queued;
        if matches!(req, ShellRequest::Shutdown) {
            break;
        }
        // Skip queued non-mutating UI queries immediately during shutdown while preserving
        // any already-queued file mutations (`Delete`, `Paste`, `Rename`, `CreateFolder`, etc.).
        if shutdown.load(Ordering::Acquire) && !is_mutating_request(&req) {
            continue;
        }
        let event = handle_request(req, &mut active_menu, &mut last_write_result);
        drop(_guard);
        if let Some(evt) = event {
            let _ = evt_tx.send(evt);
        }
    }
    drop(active_menu);
}

fn handle_request(
    req: ShellRequest,
    active_menu: &mut Option<(u64, NativeMenuSession)>,
    last_write_result: &mut Option<(u64, Option<u32>)>,
) -> Option<ShellEvent> {
    let s = rs_explorer_core::i18n::current_strings();
    match req {
        ShellRequest::Shutdown => None,
        ShellRequest::Open {
            hwnd,
            path,
            tab_id,
            expected_dir,
        } => {
            if tab_id != 0
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                && let Some(target) = resolve_shortcut_target(&path)
                && is_navigable_shortcut_target(&target)
            {
                return Some(ShellEvent::NavigateToDir {
                    tab_id,
                    expected_dir,
                    path: target,
                });
            }
            err_only(open_path(hwnd, &path))
        }
        ShellRequest::OpenZipMember {
            hwnd,
            zip_path,
            member,
        } => match crate::archive::open_zip_member(&zip_path, &member) {
            Ok(extracted) => err_only(open_path(hwnd, &extracted)),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::OpenTarget {
            hwnd,
            target,
            work_dir,
        } => err_only(crate::ops::open_target(hwnd, &target, work_dir.as_deref())),
        ShellRequest::OpenApplet { hwnd, applet } => {
            match terminal::resolve_windows_applet_path(&applet) {
                Ok(abs) => err_only(crate::ops::open_target(hwnd, &abs.to_string_lossy(), None)),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::OpenWith { hwnd, path } => err_only(open_with_dialog(hwnd, &path)),
        ShellRequest::RunAsAdmin { hwnd, path } => err_only(run_as_admin(hwnd, &path)),
        ShellRequest::ShowProperties { hwnd, path } => err_only(show_properties(hwnd, &path)),
        ShellRequest::OpenTerminal { dir } => err_only(open_in_terminal(&dir)),
        ShellRequest::OpenNewWindow {
            exe,
            dir,
            virtual_loc,
            detach_tab_id,
        } => match undo::spawn_new_window_ext(&exe, dir.as_deref(), virtual_loc.as_deref()) {
            Ok(()) => detach_tab_id.map(|tab_id| ShellEvent::DetachedTabSpawned { tab_id }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::SyncJumpList {
            pinned_title,
            pinned,
            frequent_title,
            frequent,
        } => {
            if let Err(err) = jump_list::sync_taskbar_jump_list(
                &pinned_title,
                &pinned,
                &frequent_title,
                &frequent,
            ) {
                log::debug!("Jump List sync skipped: {err}");
            }
            None
        }
        ShellRequest::SetWindowTaskbarIdentity { hwnd, display_name } => {
            taskbar_identity::apply_window_taskbar_identity(hwnd, &display_name);
            None
        }
        ShellRequest::UndoRecycle {
            op_id,
            hwnd,
            items,
            refresh_dir,
        } => Some(undo::execute_undo_recycle(op_id, hwnd, &items, refresh_dir)),
        ShellRequest::RestoreRecycled {
            op_id,
            items,
            refresh_dir,
        } => {
            let (restored, remaining, error) = recycle::restore_recycled_items(&items);
            Some(ShellEvent::RecycledRestored {
                op_id,
                restored,
                remaining,
                error,
                refresh_dir,
            })
        }
        ShellRequest::RedoRecycle {
            op_id,
            hwnd,
            items,
            refresh_dir,
        } => {
            let (recycled, remaining, error) = recycle::redo_recycle_items(hwnd, &items);
            Some(ShellEvent::DeleteRedone {
                op_id,
                recycled,
                remaining,
                error,
                refresh_dir,
            })
        }
        ShellRequest::RedoCreate {
            op_id,
            path,
            is_dir,
            refresh_dir,
        } => Some(undo::execute_redo_create(op_id, path, is_dir, refresh_dir)),
        ShellRequest::CreateFolder { dir, base_name } => {
            created_item_event(create_folder(&dir, &base_name), dir, true)
        }
        ShellRequest::CreateTextFile { dir, base_stem } => {
            created_item_event(create_text_file(&dir, &base_stem), dir, false)
        }
        ShellRequest::CreateBmpFile { dir, base_stem } => {
            created_item_event(create_bmp_file(&dir, &base_stem), dir, false)
        }
        ShellRequest::CreateEmptyZip { dir, base_stem } => {
            created_item_event(create_empty_zip(&dir, &base_stem), dir, false)
        }
        ShellRequest::CreateShellNew(args) => {
            let dir = args.dir.clone();
            created_item_event(create_shell_new_file(&args), dir, false)
        }
        ShellRequest::OpenNewShortcutWizard { dir } => match open_new_shortcut_wizard(&dir) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::OpenFolderOptions => err_only(open_folder_options()),
        ShellRequest::MapNetworkDrive { connect } => err_only(open_network_drive_dialog(connect)),
        ShellRequest::CreateShortcut { target } => {
            let parent = target.parent().map(PathBuf::from);
            match create_shortcut(&target) {
                Ok(created) => Some(ShellEvent::Info {
                    message: created
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    refresh_dir: parent,
                    select_path: Some(created),
                    auto_rename: false,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::CreateShortcutInDir { target, dest_dir } => {
            match create_shortcut_in_dir(&target, &dest_dir) {
                Ok(created) => Some(ShellEvent::Info {
                    message: created
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    refresh_dir: Some(dest_dir),
                    select_path: Some(created),
                    auto_rename: false,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::InvokeModernVerb {
            clsid,
            paths,
            refresh_dir,
        } => match crate::explorer_cmd::invoke_modern_explorer_command(&clsid, &paths) {
            Ok(()) => Some(ShellEvent::Info {
                message: s.msg_context_cmd_done.to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: None,
                auto_rename: false,
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::PinQuickAccess { path, pin } => match pin_quick_access(&path, pin) {
            Ok(()) => Some(ShellEvent::QuickAccessChanged {
                message: if pin {
                    s.msg_pinned_qa.to_string()
                } else {
                    s.msg_unpinned_qa.to_string()
                },
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::CompressToZip { paths, refresh_dir } => match compress_to_zip(&paths) {
            Ok(zip_path) => Some(ShellEvent::Info {
                message: s.msg_compressed_zip.to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: Some(zip_path),
                auto_rename: false,
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::ExtractArchive {
            archive,
            refresh_dir,
        } => match extract_archive(&archive) {
            Ok(dest) => Some(ShellEvent::Info {
                message: s.msg_extracted_zip.to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: Some(dest),
                auto_rename: false,
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::Rename {
            src,
            new_name,
            origin,
        } => {
            let parent = src.parent().map(PathBuf::from);
            match rename_path(&src, &new_name) {
                Ok(renamed) => Some(ShellEvent::Renamed {
                    from: src,
                    to: renamed,
                    origin,
                    message: s.renamed_to(&new_name),
                    refresh_dir: parent,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::Delete {
            hwnd,
            paths,
            permanent,
            refresh_dir,
        } => match recycle::delete_paths_capturing_recycled(hwnd, &paths, permanent, true) {
            Ok(res) => match res.outcome {
                FileOpOutcome::Completed(count) => Some(ShellEvent::Deleted {
                    message: s.deleted_items(count, permanent),
                    recycled: res.recycled,
                    refresh_dir,
                }),
                FileOpOutcome::Aborted => Some(ShellEvent::Deleted {
                    message: s.msg_delete_cancelled.to_string(),
                    recycled: res.recycled,
                    refresh_dir,
                }),
            },
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::ClipboardWrite {
            write_id,
            hwnd,
            paths,
            mode,
            expected_seq,
        } => {
            let count = paths.len();
            match write_clipboard_files_checked(hwnd, &paths, mode, expected_seq) {
                Ok(Some(seq)) => {
                    *last_write_result = Some((write_id, Some(seq)));
                    Some(ShellEvent::ClipboardWritten {
                        write_id,
                        mode,
                        seq,
                        message: s.clipboard_items(count, matches!(mode, ClipboardMode::Cut)),
                    })
                }
                Ok(None) => {
                    *last_write_result = Some((write_id, None));
                    Some(ShellEvent::ClipboardWriteFailed {
                        write_id,
                        message: "clipboard changed concurrently".to_string(),
                    })
                }
                Err(e) => {
                    *last_write_result = Some((write_id, None));
                    Some(ShellEvent::ClipboardWriteFailed {
                        write_id,
                        message: e.to_string(),
                    })
                }
            }
        }
        ShellRequest::Paste { hwnd, target_dir } => {
            match paste_clipboard_files(hwnd, &target_dir) {
                Ok(FileOpOutcome::Completed(0)) => {
                    info_evt(s.msg_clipboard_empty.to_string(), None)
                }
                Ok(FileOpOutcome::Completed(count)) => {
                    info_evt(s.pasted_items(count), Some(target_dir))
                }
                Ok(FileOpOutcome::Aborted) => {
                    info_evt(s.msg_paste_cancelled.to_string(), Some(target_dir))
                }
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::ReadClipboardForPaste {
            hwnd,
            target_dir,
            after_write_id,
        } => {
            let required_seq = match (after_write_id, *last_write_result) {
                (Some(dep_id), Some((last_id, None))) if dep_id == last_id => return None,
                (Some(dep_id), Some((last_id, Some(seq)))) if dep_id == last_id => Some(seq),
                _ => None,
            };
            match read_clipboard_files_with_seq(hwnd) {
                Ok((_, _, seq)) if required_seq.is_some_and(|exp| seq != exp) => None,
                Ok((sources, _, _)) if sources.is_empty() => {
                    info_evt(s.msg_clipboard_empty.to_string(), None)
                }
                Ok((sources, mode, clipboard_seq)) => Some(ShellEvent::ClipboardPasteReady {
                    sources,
                    mode,
                    target_dir,
                    clipboard_seq,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::ReconcileCutClipboard {
            hwnd,
            expected_seq,
            full_consume,
        } => {
            let outcome = reconcile_cut_clipboard(hwnd, expected_seq, full_consume)
                .map_err(|e| e.to_string());
            if let Err(ref err) = outcome {
                log::warn!("清理已完成剪切的剪贴板失败: {err}");
            }
            Some(ShellEvent::ClipboardClearCompleted {
                expected_seq,
                outcome,
            })
        }
        ShellRequest::ContextMenu {
            hwnd,
            paths,
            screen_x,
            screen_y,
            refresh_dir,
        } => match show_native_context_menu(hwnd, &paths, screen_x, screen_y) {
            Ok(true) => info_evt(s.msg_context_cmd_done.to_string(), Some(refresh_dir)),
            Ok(false) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::PrepareContextMenu {
            session_id,
            paths,
            is_background,
            refresh_dir,
        } => {
            *active_menu = None;
            match prepare_native_menu_session(&paths, is_background, refresh_dir) {
                Ok((session, items)) => {
                    *active_menu = Some((session_id, session));
                    Some(ShellEvent::ContextMenuReady { session_id, items })
                }
                Err(e) => Some(ShellEvent::ContextMenuFailed {
                    session_id,
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::InvokeContextMenu { session_id, cmd_id } => {
            let session = active_menu
                .take()
                .filter(|(id, _)| *id == session_id)
                .map(|(_, sess)| sess)?;
            let refresh_dir = session.refresh_dir.clone();
            match session.invoke(cmd_id) {
                Ok(true) => info_evt(s.msg_context_cmd_done.to_string(), Some(refresh_dir)),
                Ok(false) => None,
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::DismissContextMenu { session_id } => {
            if active_menu
                .as_ref()
                .is_some_and(|(id, _)| *id == session_id)
            {
                *active_menu = None;
            }
            None
        }
    }
}
