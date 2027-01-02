mod recycle_undo;
mod transfer;

use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{Context, Window};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::transfer::{FileIdentity, TopLevelTransfer, TransferKind};
use rs_explorer_shell::{
    RecycledItem, RenameOrigin, RestoredRecycleItem, ShellRequest, UndoRecycleItem,
};

use crate::explorer_view::ExplorerApp;

const MAX_UNDO_HISTORY: usize = 64;

/// Reversible local filesystem operation tracked for `Ctrl+Z` / `Ctrl+Y` undo/redo.
#[derive(Debug, Clone)]
pub enum UndoEntry {
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Create {
        path: PathBuf,
        is_dir: bool,
        identity: Option<FileIdentity>,
    },
    Move {
        items: Vec<TopLevelTransfer>,
    },
    Copy {
        items: Vec<TopLevelTransfer>,
        target_dir: PathBuf,
    },
    Recycle {
        items: Vec<RecycledItem>,
    },
    DeletedRedo {
        items: Vec<RestoredRecycleItem>,
    },
}

/// Request-scoped lock binding an active undo/redo operation to its exact background completion event
/// so unrelated renames or errors can never prematurely unlock or corrupt history ordering.
#[derive(Debug, Clone)]
pub enum UndoInFlight {
    Rename {
        origin: RenameOrigin,
    },
    Recycle {
        op_id: u64,
        entry: UndoEntry,
    },
    RestoreRecycled {
        op_id: u64,
        entry: UndoEntry,
    },
    RedoRecycle {
        op_id: u64,
        entry: UndoEntry,
    },
    RedoCreate {
        op_id: u64,
        entry: UndoEntry,
    },
    Transfer {
        job_id: u64,
        origin: UndoTransferOrigin,
    },
}

/// Tag distinguishing undo/redo transfer jobs from normal user paste transfers.
#[derive(Debug, Clone)]
pub enum UndoTransferOrigin {
    UndoMove {
        batch: Vec<TopLevelTransfer>,
        remaining: Vec<TopLevelTransfer>,
    },
    RedoMove {
        batch: Vec<TopLevelTransfer>,
        remaining: Vec<TopLevelTransfer>,
    },
    RedoCopy {
        entry: UndoEntry,
    },
}

impl ExplorerApp {
    fn next_undo_op_id(&mut self) -> u64 {
        let id = self.next_undo_op_id;
        self.next_undo_op_id = self.next_undo_op_id.wrapping_add(1);
        id
    }

    pub(super) fn push_undo(&mut self, entry: UndoEntry) {
        self.undo_stack.push(entry);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
    }

    pub(super) fn push_redo(&mut self, entry: UndoEntry) {
        self.redo_stack.push(entry);
        if self.redo_stack.len() > MAX_UNDO_HISTORY {
            self.redo_stack.remove(0);
        }
    }

    /// Record a confirmed newly created folder or file with its verified file identity.
    pub fn record_created_item(
        &mut self,
        path: PathBuf,
        is_dir: bool,
        identity: Option<FileIdentity>,
    ) {
        self.push_undo(UndoEntry::Create {
            path,
            is_dir,
            identity,
        });
        self.redo_stack.clear();
    }

    /// Update undo/redo stacks strictly after the Windows filesystem confirms a rename succeeded.
    pub fn handle_rename_confirmed(&mut self, from: PathBuf, to: PathBuf, origin: RenameOrigin) {
        match origin {
            RenameOrigin::Normal => {
                self.push_undo(UndoEntry::Rename { from, to });
                self.redo_stack.clear();
            }
            RenameOrigin::Undo => {
                if matches!(
                    self.undo_in_flight,
                    Some(UndoInFlight::Rename {
                        origin: RenameOrigin::Undo
                    })
                ) {
                    self.undo_in_flight = None;
                }
                if let Some(pos) = self
                    .undo_stack
                    .iter()
                    .rposition(|e| matches!(e, UndoEntry::Rename { to: t, .. } if *t == from))
                {
                    self.undo_stack.remove(pos);
                }
                self.push_redo(UndoEntry::Rename { from: to, to: from });
            }
            RenameOrigin::Redo => {
                if matches!(
                    self.undo_in_flight,
                    Some(UndoInFlight::Rename {
                        origin: RenameOrigin::Redo
                    })
                ) {
                    self.undo_in_flight = None;
                }
                if let Some(pos) = self
                    .redo_stack
                    .iter()
                    .rposition(|e| matches!(e, UndoEntry::Rename { from: f, .. } if *f == from))
                {
                    self.redo_stack.remove(pos);
                }
                self.push_undo(UndoEntry::Rename { from, to });
            }
        }
    }

    /// Commit undo-recycle history ONLY after the background STA worker verifies identity & deletes.
    pub(crate) fn handle_undo_recycled(
        &mut self,
        op_id: u64,
        succeeded_paths: Vec<PathBuf>,
        skipped_modified: usize,
        error: Option<String>,
        refresh_dir: PathBuf,
    ) {
        let Some(UndoInFlight::Recycle { op_id: cur_id, .. }) = self.undo_in_flight else {
            return;
        };
        if cur_id != op_id {
            return;
        }
        let Some(UndoInFlight::Recycle { entry, .. }) = self.undo_in_flight.take() else {
            return;
        };
        let s = current_strings();
        let ok_set: HashSet<PathBuf> = succeeded_paths.into_iter().collect();

        if ok_set.is_empty() {
            // Nothing was recycled; restore original undo entry untouched and report error.
            self.push_undo(entry);
            if let Some(err) = error {
                self.toast_message = Some((err, true));
            }
            return;
        }

        match entry {
            UndoEntry::Create {
                path,
                is_dir,
                identity,
            } => {
                if ok_set.contains(&path) {
                    self.push_redo(UndoEntry::Create {
                        path,
                        is_dir,
                        identity,
                    });
                    self.toast_message = Some((s.msg_undone_create.to_string(), false));
                } else {
                    self.push_undo(UndoEntry::Create {
                        path,
                        is_dir,
                        identity,
                    });
                }
            }
            UndoEntry::Copy { items, target_dir } => {
                let (removed, kept): (Vec<_>, Vec<_>) =
                    items.into_iter().partition(|it| ok_set.contains(&it.dst));
                if !kept.is_empty() {
                    self.push_undo(UndoEntry::Copy {
                        items: kept,
                        target_dir: target_dir.clone(),
                    });
                }
                if !removed.is_empty() {
                    self.push_redo(UndoEntry::Copy {
                        items: removed,
                        target_dir,
                    });
                    self.toast_message =
                        Some((s.msg_undone_copy.to_string(), skipped_modified > 0));
                }
            }
            other => self.push_undo(other),
        }

        if let Some(err) = error {
            self.toast_message = Some((err, true));
        }
        if !self.workspace.active_tab().is_virtual()
            && self.workspace.active_tab().current_path == refresh_dir
        {
            self.trigger_active_reload();
        }
    }

    /// Commit redo-create history ONLY after the background STA worker recreates the item.
    pub(crate) fn handle_redo_created(
        &mut self,
        op_id: u64,
        path: PathBuf,
        is_dir: bool,
        identity: Option<FileIdentity>,
        error: Option<String>,
        refresh_dir: PathBuf,
    ) {
        let Some(UndoInFlight::RedoCreate { op_id: cur_id, .. }) = self.undo_in_flight else {
            return;
        };
        if cur_id != op_id {
            return;
        }
        let Some(UndoInFlight::RedoCreate { entry, .. }) = self.undo_in_flight.take() else {
            return;
        };
        if let Some(err) = error {
            self.push_redo(entry);
            self.toast_message = Some((err, true));
            return;
        }
        self.push_undo(UndoEntry::Create {
            path,
            is_dir,
            identity,
        });
        if !self.workspace.active_tab().is_virtual()
            && self.workspace.active_tab().current_path == refresh_dir
        {
            self.trigger_active_reload();
        }
    }

    /// Clear ONLY an in-flight Rename undo lock if a Shell error occurs during an undo/redo rename.
    pub(crate) fn clear_rename_undo_lock_on_error(&mut self) {
        if matches!(self.undo_in_flight, Some(UndoInFlight::Rename { .. })) {
            self.undo_in_flight = None;
        }
    }

    pub fn undo_last_action(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.undo_in_flight.is_some() {
            return;
        }
        let s = current_strings();
        let Some(op) = self.undo_stack.last().cloned() else {
            self.toast_message = Some((s.msg_nothing_to_undo.to_string(), false));
            cx.notify();
            return;
        };
        let refresh_dir = self.workspace.active_tab().current_path.clone();
        match op {
            UndoEntry::Rename { from, to } => {
                if let Some(orig_name) = from.file_name().map(|n| n.to_string_lossy().into_owned())
                {
                    self.undo_in_flight = Some(UndoInFlight::Rename {
                        origin: RenameOrigin::Undo,
                    });
                    self.shell_worker.send(ShellRequest::Rename {
                        src: to,
                        new_name: orig_name,
                        origin: RenameOrigin::Undo,
                    });
                }
            }
            UndoEntry::Create {
                ref path,
                is_dir,
                identity,
            } => {
                if let Some(entry) = self.undo_stack.pop() {
                    let op_id = self.next_undo_op_id();
                    let target = UndoRecycleItem {
                        path: path.clone(),
                        is_dir,
                        expected_identity: identity,
                        require_empty_dir: is_dir,
                    };
                    self.undo_in_flight = Some(UndoInFlight::Recycle { op_id, entry });
                    self.shell_worker.send(ShellRequest::UndoRecycle {
                        op_id,
                        hwnd: super::extract_hwnd(window),
                        items: vec![target],
                        refresh_dir,
                    });
                }
            }
            UndoEntry::Move { .. } => {
                let Some(UndoEntry::Move { items }) = self.undo_stack.pop() else {
                    return;
                };
                let Some(orig_parent) = items
                    .first()
                    .and_then(|it| it.src.parent())
                    .map(PathBuf::from)
                else {
                    return;
                };
                // Partition by parent dir and pass verified `FileIdentity` preconditions so
                // externally swapped/unrelated files at the old destination are NEVER moved!
                let (batch, remaining): (Vec<_>, Vec<_>) = items
                    .into_iter()
                    .partition(|it| it.src.parent() == Some(orig_parent.as_path()));
                let mut expected_ids = std::collections::HashMap::new();
                let mut moved_dsts = Vec::new();
                for it in &batch {
                    if let Some(id) = it.dst_identity {
                        expected_ids.insert(it.dst.clone(), id);
                        moved_dsts.push(it.dst.clone());
                    }
                }
                if moved_dsts.is_empty() {
                    return;
                }
                let job_id = self.transfer.manager.enqueue_with_identities(
                    TransferKind::Move,
                    moved_dsts,
                    orig_parent,
                    expected_ids,
                );
                self.undo_in_flight = Some(UndoInFlight::Transfer {
                    job_id,
                    origin: UndoTransferOrigin::UndoMove { batch, remaining },
                });
            }
            UndoEntry::Copy { ref items, .. } => {
                if let Some(entry) = self.undo_stack.pop() {
                    let op_id = self.next_undo_op_id();
                    let targets: Vec<UndoRecycleItem> = items
                        .iter()
                        .map(|it| UndoRecycleItem {
                            path: it.dst.clone(),
                            is_dir: it.is_dir,
                            expected_identity: it.dst_identity,
                            require_empty_dir: false,
                        })
                        .collect();
                    self.undo_in_flight = Some(UndoInFlight::Recycle { op_id, entry });
                    self.shell_worker.send(ShellRequest::UndoRecycle {
                        op_id,
                        hwnd: super::extract_hwnd(window),
                        items: targets,
                        refresh_dir,
                    });
                }
            }
            UndoEntry::Recycle { ref items } => {
                let to_restore = items.clone();
                if let Some(entry) = self.undo_stack.pop() {
                    let op_id = self.next_undo_op_id();
                    self.undo_in_flight = Some(UndoInFlight::RestoreRecycled { op_id, entry });
                    self.shell_worker.send(ShellRequest::RestoreRecycled {
                        op_id,
                        items: to_restore,
                        refresh_dir,
                    });
                }
            }
            UndoEntry::DeletedRedo { .. } => {}
        }
        cx.notify();
    }

    pub fn redo_last_action(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.undo_in_flight.is_some() {
            return;
        }
        let s = current_strings();
        let Some(op) = self.redo_stack.last().cloned() else {
            self.toast_message = Some((s.msg_nothing_to_redo.to_string(), false));
            cx.notify();
            return;
        };
        let refresh_dir = self.workspace.active_tab().current_path.clone();
        match op {
            UndoEntry::Rename { from, to } => {
                if let Some(new_name) = to.file_name().map(|n| n.to_string_lossy().into_owned()) {
                    self.undo_in_flight = Some(UndoInFlight::Rename {
                        origin: RenameOrigin::Redo,
                    });
                    self.shell_worker.send(ShellRequest::Rename {
                        src: from,
                        new_name,
                        origin: RenameOrigin::Redo,
                    });
                }
            }
            UndoEntry::Create {
                ref path, is_dir, ..
            } => {
                if let Some(entry) = self.redo_stack.pop() {
                    let op_id = self.next_undo_op_id();
                    self.undo_in_flight = Some(UndoInFlight::RedoCreate { op_id, entry });
                    self.shell_worker.send(ShellRequest::RedoCreate {
                        op_id,
                        path: path.clone(),
                        is_dir,
                        refresh_dir,
                    });
                }
            }
            UndoEntry::Move { .. } => {
                let Some(UndoEntry::Move { items }) = self.redo_stack.pop() else {
                    return;
                };
                let Some(dst_parent) = items
                    .first()
                    .and_then(|it| it.dst.parent())
                    .map(PathBuf::from)
                else {
                    return;
                };
                let (batch, remaining): (Vec<_>, Vec<_>) = items
                    .into_iter()
                    .partition(|it| it.dst.parent() == Some(dst_parent.as_path()));
                let mut expected_ids = std::collections::HashMap::new();
                let mut srcs = Vec::new();
                for it in &batch {
                    if let Some(id) = it.dst_identity {
                        expected_ids.insert(it.src.clone(), id);
                        srcs.push(it.src.clone());
                    }
                }
                if srcs.is_empty() {
                    return;
                }
                let job_id = self.transfer.manager.enqueue_with_identities(
                    TransferKind::Move,
                    srcs,
                    dst_parent,
                    expected_ids,
                );
                self.undo_in_flight = Some(UndoInFlight::Transfer {
                    job_id,
                    origin: UndoTransferOrigin::RedoMove { batch, remaining },
                });
            }
            UndoEntry::Copy {
                ref items,
                ref target_dir,
            } => {
                if let Some(entry) = self.redo_stack.pop() {
                    let srcs: Vec<PathBuf> = items.iter().map(|it| it.src.clone()).collect();
                    let job_id =
                        self.transfer
                            .manager
                            .enqueue(TransferKind::Copy, srcs, target_dir.clone());
                    self.undo_in_flight = Some(UndoInFlight::Transfer {
                        job_id,
                        origin: UndoTransferOrigin::RedoCopy { entry },
                    });
                }
            }
            UndoEntry::DeletedRedo { ref items } => {
                let to_delete = items.clone();
                if let Some(entry) = self.redo_stack.pop() {
                    let op_id = self.next_undo_op_id();
                    self.undo_in_flight = Some(UndoInFlight::RedoRecycle { op_id, entry });
                    self.shell_worker.send(ShellRequest::RedoRecycle {
                        op_id,
                        hwnd: super::extract_hwnd(window),
                        items: to_delete,
                        refresh_dir,
                    });
                }
            }
            UndoEntry::Recycle { .. } => {}
        }
        cx.notify();
    }
}
