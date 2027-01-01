use crossbeam_channel::{Receiver, Sender, unbounded};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

#[cfg(windows)]
use crate::worker_guard::ComStaGuard;
use crate::worker_guard::MutationGuard;
pub use crate::worker_guard::wait_for_in_flight_mutations;

use crate::context_menu::show_native_context_menu;
use crate::native_menu::{NativeMenuItem, NativeMenuSession, prepare_native_menu_session};
use crate::ops::{
    ClipboardMode, FileOpOutcome, create_folder, delete_paths, open_in_terminal, open_path,
    paste_clipboard_files, rename_path, show_properties, write_clipboard_files,
};
use crate::shell_ext::{
    compress_to_zip, create_bmp_file, create_empty_zip, create_shortcut, create_text_file,
    extract_archive, open_folder_options, open_network_drive_dialog, open_new_shortcut_wizard,
    open_with_dialog, pin_quick_access, resolve_shortcut_target, run_as_admin,
};

/// Distinguishes user-initiated renames from Undo/Redo replays so the UI updates its undo/redo
/// stacks strictly after the Windows filesystem confirms the rename succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameOrigin {
    Normal,
    Undo,
    Redo,
}

/// Requests executed on the dedicated Windows COM STA worker thread.
#[derive(Debug)]
pub enum ShellRequest {
    Open {
        hwnd: isize,
        path: PathBuf,
    },
    OpenZipMember {
        hwnd: isize,
        zip_path: PathBuf,
        member: String,
    },
    OpenTarget {
        hwnd: isize,
        target: String,
        work_dir: Option<PathBuf>,
    },
    OpenWith {
        hwnd: isize,
        path: PathBuf,
    },
    RunAsAdmin {
        hwnd: isize,
        path: PathBuf,
    },
    ShowProperties {
        hwnd: isize,
        path: PathBuf,
    },
    OpenTerminal {
        dir: PathBuf,
    },
    OpenNewWindow {
        exe: PathBuf,
        dir: PathBuf,
    },
    CreateFolder {
        dir: PathBuf,
        base_name: String,
    },
    CreateTextFile {
        dir: PathBuf,
        base_stem: String,
    },
    CreateBmpFile {
        dir: PathBuf,
        base_stem: String,
    },
    CreateEmptyZip {
        dir: PathBuf,
        base_stem: String,
    },
    OpenNewShortcutWizard {
        dir: PathBuf,
    },
    OpenFolderOptions,
    MapNetworkDrive {
        connect: bool,
    },
    CreateShortcut {
        target: PathBuf,
    },
    PinQuickAccess {
        path: PathBuf,
        pin: bool,
    },
    CompressToZip {
        paths: Vec<PathBuf>,
        refresh_dir: PathBuf,
    },
    ExtractArchive {
        archive: PathBuf,
        refresh_dir: PathBuf,
    },
    Rename {
        src: PathBuf,
        new_name: String,
        origin: RenameOrigin,
    },
    Delete {
        hwnd: isize,
        paths: Vec<PathBuf>,
        permanent: bool,
        refresh_dir: PathBuf,
    },
    ClipboardWrite {
        hwnd: isize,
        paths: Vec<PathBuf>,
        mode: ClipboardMode,
    },
    Paste {
        hwnd: isize,
        target_dir: PathBuf,
    },
    ContextMenu {
        hwnd: isize,
        paths: Vec<PathBuf>,
        screen_x: i32,
        screen_y: i32,
        refresh_dir: PathBuf,
    },
    PrepareContextMenu {
        session_id: u64,
        paths: Vec<PathBuf>,
        is_background: bool,
        refresh_dir: PathBuf,
    },
    InvokeContextMenu {
        session_id: u64,
        cmd_id: u32,
    },
    DismissContextMenu {
        session_id: u64,
    },
    Shutdown,
}

/// Asynchronous results emitted back to the UI thread.
#[derive(Debug, Clone)]
pub enum ShellEvent {
    Info {
        message: String,
        refresh_dir: Option<PathBuf>,
        select_path: Option<PathBuf>,
        auto_rename: bool,
    },
    Renamed {
        from: PathBuf,
        to: PathBuf,
        origin: RenameOrigin,
        message: String,
        refresh_dir: Option<PathBuf>,
    },
    QuickAccessChanged {
        message: String,
    },
    /// Emitted when opening a `.lnk` shortcut that resolves to an existing directory so
    /// `rs-explorer` navigates internally instead of spawning Windows `explorer.exe`.
    NavigateToDir {
        path: PathBuf,
    },
    ContextMenuReady {
        session_id: u64,
        items: Vec<NativeMenuItem>,
    },
    ContextMenuFailed {
        session_id: u64,
        message: String,
    },
    Error {
        message: String,
    },
}

struct QueuedRequest {
    req: ShellRequest,
    _guard: Option<MutationGuard>,
}

fn is_mutating_request(req: &ShellRequest) -> bool {
    matches!(
        req,
        ShellRequest::CreateFolder { .. }
            | ShellRequest::CreateTextFile { .. }
            | ShellRequest::CreateBmpFile { .. }
            | ShellRequest::CreateEmptyZip { .. }
            | ShellRequest::CreateShortcut { .. }
            | ShellRequest::PinQuickAccess { .. }
            | ShellRequest::CompressToZip { .. }
            | ShellRequest::ExtractArchive { .. }
            | ShellRequest::Rename { .. }
            | ShellRequest::Delete { .. }
            | ShellRequest::Paste { .. }
    )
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
        let event = handle_request(req, &mut active_menu);
        drop(_guard);
        if let Some(evt) = event {
            let _ = evt_tx.send(evt);
        }
    }
    drop(active_menu);
}

fn err_only(res: Result<(), crate::ShellError>) -> Option<ShellEvent> {
    res.err().map(|e| ShellEvent::Error {
        message: e.to_string(),
    })
}

fn created_file_event(res: Result<PathBuf, crate::ShellError>, dir: PathBuf) -> Option<ShellEvent> {
    match res {
        Ok(created) => Some(ShellEvent::Info {
            message: created
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            refresh_dir: Some(dir),
            select_path: Some(created),
            auto_rename: true,
        }),
        Err(e) => Some(ShellEvent::Error {
            message: e.to_string(),
        }),
    }
}

fn handle_request(
    req: ShellRequest,
    active_menu: &mut Option<(u64, NativeMenuSession)>,
) -> Option<ShellEvent> {
    let s = rs_explorer_core::i18n::current_strings();
    match req {
        ShellRequest::Shutdown => None,
        ShellRequest::Open { hwnd, path } => {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                && let Some(target) = resolve_shortcut_target(&path)
                && target.is_dir()
            {
                return Some(ShellEvent::NavigateToDir { path: target });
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
        ShellRequest::OpenWith { hwnd, path } => err_only(open_with_dialog(hwnd, &path)),
        ShellRequest::RunAsAdmin { hwnd, path } => err_only(run_as_admin(hwnd, &path)),
        ShellRequest::ShowProperties { hwnd, path } => err_only(show_properties(hwnd, &path)),
        ShellRequest::OpenTerminal { dir } => err_only(open_in_terminal(&dir)),
        ShellRequest::OpenNewWindow { exe, dir } => match Command::new(&exe)
            .arg(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => None,
            Err(e) => Some(ShellEvent::Error {
                message: format!("Failed to open new window: {e}"),
            }),
        },
        ShellRequest::CreateFolder { dir, base_name } => match create_folder(&dir, &base_name) {
            Ok(created) => Some(ShellEvent::Info {
                message: s
                    .created_folder(&created.file_name().unwrap_or_default().to_string_lossy()),
                refresh_dir: Some(dir),
                select_path: Some(created),
                auto_rename: true,
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::CreateTextFile { dir, base_stem } => {
            created_file_event(create_text_file(&dir, &base_stem), dir)
        }
        ShellRequest::CreateBmpFile { dir, base_stem } => {
            created_file_event(create_bmp_file(&dir, &base_stem), dir)
        }
        ShellRequest::CreateEmptyZip { dir, base_stem } => {
            created_file_event(create_empty_zip(&dir, &base_stem), dir)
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
        } => match delete_paths(hwnd, &paths, permanent) {
            Ok(FileOpOutcome::Completed(count)) => Some(ShellEvent::Info {
                message: s.deleted_items(count, permanent),
                refresh_dir: Some(refresh_dir),
                select_path: None,
                auto_rename: false,
            }),
            Ok(FileOpOutcome::Aborted) => Some(ShellEvent::Info {
                message: s.msg_delete_cancelled.to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: None,
                auto_rename: false,
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::ClipboardWrite { hwnd, paths, mode } => {
            let count = paths.len();
            match write_clipboard_files(hwnd, &paths, mode) {
                Ok(()) => Some(ShellEvent::Info {
                    message: s.clipboard_items(count, matches!(mode, ClipboardMode::Cut)),
                    refresh_dir: None,
                    select_path: None,
                    auto_rename: false,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::Paste { hwnd, target_dir } => {
            match paste_clipboard_files(hwnd, &target_dir) {
                Ok(FileOpOutcome::Completed(0)) => Some(ShellEvent::Info {
                    message: s.msg_clipboard_empty.to_string(),
                    refresh_dir: None,
                    select_path: None,
                    auto_rename: false,
                }),
                Ok(FileOpOutcome::Completed(count)) => Some(ShellEvent::Info {
                    message: s.pasted_items(count),
                    refresh_dir: Some(target_dir),
                    select_path: None,
                    auto_rename: false,
                }),
                Ok(FileOpOutcome::Aborted) => Some(ShellEvent::Info {
                    message: s.msg_paste_cancelled.to_string(),
                    refresh_dir: Some(target_dir),
                    select_path: None,
                    auto_rename: false,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::ContextMenu {
            hwnd,
            paths,
            screen_x,
            screen_y,
            refresh_dir,
        } => match show_native_context_menu(hwnd, &paths, screen_x, screen_y) {
            Ok(true) => Some(ShellEvent::Info {
                message: s.msg_context_cmd_done.to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: None,
                auto_rename: false,
            }),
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
                Ok(true) => Some(ShellEvent::Info {
                    message: s.msg_context_cmd_done.to_string(),
                    refresh_dir: Some(refresh_dir),
                    select_path: None,
                    auto_rename: false,
                }),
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
