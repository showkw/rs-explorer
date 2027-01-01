use crossbeam_channel::{Receiver, Sender, unbounded};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

static IN_FLIGHT_MUTATIONS: AtomicUsize = AtomicUsize::new(0);
static MUTATION_DONE_LOCK: Mutex<()> = Mutex::new(());
static MUTATION_DONE_CV: Condvar = Condvar::new();

/// Wait up to `timeout` after the last window closes for any already-started filesystem mutations
/// (`CreateFolder`, `Rename`, `Delete`, `Paste`) to finish cleanly before process termination.
pub fn wait_for_in_flight_mutations(timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut guard = MUTATION_DONE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    while IN_FLIGHT_MUTATIONS.load(Ordering::Acquire) > 0 {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let (next_guard, res) = MUTATION_DONE_CV
            .wait_timeout(guard, remaining)
            .unwrap_or_else(|e| e.into_inner());
        guard = next_guard;
        if res.timed_out() {
            break;
        }
    }
}

struct MutationGuard;
impl MutationGuard {
    fn enter() -> Self {
        IN_FLIGHT_MUTATIONS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}
impl Drop for MutationGuard {
    fn drop(&mut self) {
        if IN_FLIGHT_MUTATIONS.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _guard = MUTATION_DONE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            MUTATION_DONE_CV.notify_all();
        }
    }
}

use crate::context_menu::show_native_context_menu;
use crate::native_menu::{NativeMenuItem, NativeMenuSession, prepare_native_menu_session};
use crate::ops::{
    ClipboardMode, FileOpOutcome, create_folder, delete_paths, open_in_terminal, open_path,
    paste_clipboard_files, rename_path, show_properties, write_clipboard_files,
};

/// Requests executed on the dedicated Windows COM STA worker thread.
#[derive(Debug)]
pub enum ShellRequest {
    Open {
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
    Rename {
        src: PathBuf,
        new_name: String,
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

/// Dedicated COM STA thread isolating all Windows Shell interactions from GPUI rendering.
pub struct ShellWorker {
    req_tx: Sender<ShellRequest>,
    evt_rx: Receiver<ShellEvent>,
    shutdown: Arc<AtomicBool>,
}

impl ShellWorker {
    #[must_use]
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = unbounded::<ShellRequest>();
        let (evt_tx, evt_rx) = unbounded::<ShellEvent>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shut = Arc::clone(&shutdown);

        // Detached COM STA thread: finishes any in-flight file mutation, skips queued non-mutating
        // probes on shutdown, and cleans up COM on the same STA thread without stalling GPUI drop.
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
        let _ = self.req_tx.send(request);
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<ShellEvent> {
        &self.evt_rx
    }
}

impl Drop for ShellWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = self.req_tx.send(ShellRequest::Shutdown);
    }
}

fn run_sta_loop(
    req_rx: Receiver<ShellRequest>,
    evt_tx: Sender<ShellEvent>,
    shutdown: Arc<AtomicBool>,
) {
    #[cfg(windows)]
    let _com_guard = ComStaGuard::init();
    let mut active_menu: Option<(u64, NativeMenuSession)> = None;

    while let Ok(req) = req_rx.recv() {
        if matches!(req, ShellRequest::Shutdown) {
            break;
        }
        // Skip queued non-mutating UI queries immediately during shutdown while preserving
        // any already-queued file mutations (`Delete`, `Paste`, `Rename`, `CreateFolder`).
        if shutdown.load(Ordering::Acquire)
            && matches!(
                req,
                ShellRequest::PrepareContextMenu { .. }
                    | ShellRequest::ContextMenu { .. }
                    | ShellRequest::Open { .. }
                    | ShellRequest::ShowProperties { .. }
                    | ShellRequest::OpenTerminal { .. }
                    | ShellRequest::OpenNewWindow { .. }
            )
        {
            continue;
        }
        let is_mutation = matches!(
            req,
            ShellRequest::CreateFolder { .. }
                | ShellRequest::Rename { .. }
                | ShellRequest::Delete { .. }
                | ShellRequest::Paste { .. }
        );
        let _mut_guard = is_mutation.then(MutationGuard::enter);
        let event = handle_request(req, &mut active_menu);
        if let Some(evt) = event {
            let _ = evt_tx.send(evt);
        }
    }
    drop(active_menu);
}

fn handle_request(
    req: ShellRequest,
    active_menu: &mut Option<(u64, NativeMenuSession)>,
) -> Option<ShellEvent> {
    let s = rs_explorer_core::i18n::current_strings();
    match req {
        ShellRequest::Shutdown => None,
        ShellRequest::Open { hwnd, path } => match open_path(hwnd, &path) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::ShowProperties { hwnd, path } => match show_properties(hwnd, &path) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::OpenTerminal { dir } => match open_in_terminal(&dir) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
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
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::Rename { src, new_name } => {
            let parent = src.parent().map(PathBuf::from);
            match rename_path(&src, &new_name) {
                Ok(renamed) => Some(ShellEvent::Info {
                    message: s.renamed_to(&new_name),
                    refresh_dir: parent,
                    select_path: Some(renamed),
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
            }),
            Ok(FileOpOutcome::Aborted) => Some(ShellEvent::Info {
                message: s.msg_delete_cancelled.to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: None,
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
                }),
                Ok(FileOpOutcome::Completed(count)) => Some(ShellEvent::Info {
                    message: s.pasted_items(count),
                    refresh_dir: Some(target_dir),
                    select_path: None,
                }),
                Ok(FileOpOutcome::Aborted) => Some(ShellEvent::Info {
                    message: s.msg_paste_cancelled.to_string(),
                    refresh_dir: Some(target_dir),
                    select_path: None,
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

#[cfg(windows)]
struct ComStaGuard {
    initialized: bool,
}

#[cfg(windows)]
impl ComStaGuard {
    fn init() -> Self {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: Initialize single-threaded COM apartment once on this dedicated worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

#[cfg(windows)]
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.initialized {
            use windows::Win32::System::Com::CoUninitialize;
            // SAFETY: Matches `CoInitializeEx` on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}
