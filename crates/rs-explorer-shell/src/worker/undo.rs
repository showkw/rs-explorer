use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rs_explorer_core::transfer::{FileIdentity, query_path_identity};

use crate::ShellError;
use crate::native_menu::NativeMenuItem;
use crate::ops::{ClipboardClearOutcome, ClipboardMode, FileOpOutcome, delete_paths};
use crate::worker::recycle::{RecycledItem, RestoredRecycleItem};

/// Distinguishes user-initiated renames from Undo/Redo replays so the UI updates its undo/redo
/// stacks strictly after the Windows filesystem confirms the rename succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameOrigin {
    Normal,
    Undo,
    Redo,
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
    Created {
        path: PathBuf,
        is_dir: bool,
        identity: Option<FileIdentity>,
        message: String,
        refresh_dir: PathBuf,
    },
    DetachedTabSpawned {
        tab_id: u64,
    },
    UndoRecycled {
        op_id: u64,
        succeeded_paths: Vec<PathBuf>,
        skipped_modified: usize,
        error: Option<String>,
        refresh_dir: PathBuf,
    },
    Deleted {
        message: String,
        recycled: Vec<RecycledItem>,
        refresh_dir: PathBuf,
    },
    RecycledRestored {
        op_id: u64,
        restored: Vec<RestoredRecycleItem>,
        remaining: Vec<RecycledItem>,
        error: Option<String>,
        refresh_dir: PathBuf,
    },
    DeleteRedone {
        op_id: u64,
        recycled: Vec<RecycledItem>,
        remaining: Vec<RestoredRecycleItem>,
        error: Option<String>,
        refresh_dir: PathBuf,
    },
    RedoCreated {
        op_id: u64,
        path: PathBuf,
        is_dir: bool,
        identity: Option<FileIdentity>,
        error: Option<String>,
        refresh_dir: PathBuf,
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
        tab_id: u64,
        expected_dir: Option<PathBuf>,
        path: PathBuf,
    },
    ClipboardWritten {
        write_id: u64,
        mode: ClipboardMode,
        seq: u32,
        message: String,
    },
    ClipboardWriteFailed {
        write_id: u64,
        message: String,
    },
    ClipboardPasteReady {
        sources: Vec<PathBuf>,
        mode: ClipboardMode,
        target_dir: PathBuf,
        clipboard_seq: u32,
    },
    ClipboardClearCompleted {
        expected_seq: u32,
        outcome: Result<ClipboardClearOutcome, String>,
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

pub(crate) fn err_only(res: Result<(), ShellError>) -> Option<ShellEvent> {
    res.err().map(|e| ShellEvent::Error {
        message: e.to_string(),
    })
}

pub(crate) fn info_evt(message: String, refresh_dir: Option<PathBuf>) -> Option<ShellEvent> {
    Some(ShellEvent::Info {
        message,
        refresh_dir,
        select_path: None,
        auto_rename: false,
    })
}

pub(crate) fn created_item_event(
    res: Result<PathBuf, ShellError>,
    dir: PathBuf,
    is_dir: bool,
) -> Option<ShellEvent> {
    match res {
        Ok(created) => {
            let s = rs_explorer_core::i18n::current_strings();
            let name = created
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let message = if is_dir {
                s.created_folder(&name)
            } else {
                name
            };
            let identity = (!is_dir)
                .then(|| query_path_identity(&created).ok())
                .flatten();
            Some(ShellEvent::Created {
                path: created,
                is_dir,
                identity,
                message,
                refresh_dir: dir,
            })
        }
        Err(e) => Some(ShellEvent::Error {
            message: e.to_string(),
        }),
    }
}

/// Target item verified by the Shell STA worker BEFORE recycling during `Ctrl+Z` undo.
#[derive(Debug, Clone)]
pub struct UndoRecycleItem {
    pub path: PathBuf,
    pub is_dir: bool,
    pub expected_identity: Option<FileIdentity>,
    pub require_empty_dir: bool,
}

/// Spawn a detached `rs-explorer` window for either a physical directory or a virtual location
/// strictly off the GPUI UI thread.
pub(crate) fn spawn_new_window_ext(
    exe: &Path,
    dir: Option<&Path>,
    virtual_loc: Option<&str>,
) -> Result<(), ShellError> {
    let mut cmd = Command::new(exe);
    cmd.arg("--new-window");
    if let Some(vloc) = virtual_loc {
        cmd.arg(format!("--loc={vloc}"));
    } else if let Some(d) = dir {
        cmd.arg(d);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| ShellError::Windows(format!("打开新窗口失败: {e}")))
}

/// Verify each undo-recycle target on the background STA thread so externally replaced files or
/// newly populated directories are NEVER auto-deleted by `Ctrl+Z`.
pub(crate) fn execute_undo_recycle(
    op_id: u64,
    hwnd: isize,
    items: &[UndoRecycleItem],
    refresh_dir: PathBuf,
) -> ShellEvent {
    let mut verified_paths = Vec::new();
    let mut skipped_modified = 0usize;

    for item in items {
        let Ok(meta) = fs::symlink_metadata(&item.path) else {
            skipped_modified += 1;
            continue;
        };
        if meta.file_type().is_symlink() {
            skipped_modified += 1;
            continue;
        }
        if item.is_dir {
            if !meta.is_dir() || !item.require_empty_dir {
                skipped_modified += 1;
                continue;
            }
            let is_empty = fs::read_dir(&item.path)
                .ok()
                .and_then(|mut rd| rd.next().transpose().ok())
                .is_some_and(|first| first.is_none());
            if !is_empty {
                skipped_modified += 1;
                continue;
            }
            verified_paths.push(item.path.clone());
        } else {
            if meta.is_dir() {
                skipped_modified += 1;
                continue;
            }
            if let Some(expected) = item.expected_identity {
                if query_path_identity(&item.path).ok() != Some(expected) {
                    skipped_modified += 1;
                    continue;
                }
            } else {
                // Never auto-recycle a file without a verified creation/copy identity snapshot.
                skipped_modified += 1;
                continue;
            }
            verified_paths.push(item.path.clone());
        }
    }

    if verified_paths.is_empty() {
        return ShellEvent::UndoRecycled {
            op_id,
            succeeded_paths: Vec::new(),
            skipped_modified,
            error: Some(
                "Target item changed or contains new files; kept intact instead of auto-recycling"
                    .to_string(),
            ),
            refresh_dir,
        };
    }

    match delete_paths(hwnd, &verified_paths, false) {
        Ok(FileOpOutcome::Completed(_)) => {
            let succeeded: Vec<PathBuf> = verified_paths
                .into_iter()
                .filter(|p| fs::symlink_metadata(p).is_err())
                .collect();
            ShellEvent::UndoRecycled {
                op_id,
                succeeded_paths: succeeded,
                skipped_modified,
                error: None,
                refresh_dir,
            }
        }
        Ok(FileOpOutcome::Aborted) => ShellEvent::UndoRecycled {
            op_id,
            succeeded_paths: Vec::new(),
            skipped_modified,
            error: Some(
                rs_explorer_core::i18n::current_strings()
                    .msg_delete_cancelled
                    .to_string(),
            ),
            refresh_dir,
        },
        Err(e) => ShellEvent::UndoRecycled {
            op_id,
            succeeded_paths: Vec::new(),
            skipped_modified,
            error: Some(e.to_string()),
            refresh_dir,
        },
    }
}

/// Recreate an empty folder or empty file during `Ctrl+Y` redo of a previously undone creation
/// (strictly fail-if-exists so existing user data is never overwritten).
pub(crate) fn execute_redo_create(
    op_id: u64,
    path: PathBuf,
    is_dir: bool,
    refresh_dir: PathBuf,
) -> ShellEvent {
    let res = if is_dir {
        fs::create_dir(&path)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map(|_| ())
    };
    match res {
        Ok(()) => {
            let identity = (!is_dir).then(|| query_path_identity(&path).ok()).flatten();
            ShellEvent::RedoCreated {
                op_id,
                path,
                is_dir,
                identity,
                error: None,
                refresh_dir,
            }
        }
        Err(e) => ShellEvent::RedoCreated {
            op_id,
            path,
            is_dir,
            identity: None,
            error: Some(e.to_string()),
            refresh_dir,
        },
    }
}
