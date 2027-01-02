use std::collections::HashSet;
use std::path::PathBuf;

use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::transfer::{TopLevelTransfer, TransferEvent, TransferKind};

use crate::explorer_view::ExplorerApp;

use super::{UndoEntry, UndoInFlight, UndoTransferOrigin};

impl ExplorerApp {
    /// Process async [`TransferEvent`] updates, recording only non-replacing, complete top-level
    /// Copy/Move transfers and splitting partial failures cleanly so no item is ever replayed twice.
    pub(crate) fn handle_transfer_event(&mut self, evt: TransferEvent) {
        let s = current_strings();
        match evt {
            TransferEvent::Progress(mut prog) => {
                prog.paused = self.transfer.manager.is_paused(prog.job_id);
                self.transfer.active = Some(prog);
            }
            TransferEvent::Finished {
                job_id,
                kind,
                target_dir,
                source_dirs,
                completed_items,
                skipped_items,
                cancelled,
                errors,
                completed_top_level,
                undo_incomplete,
            } => {
                if self
                    .transfer
                    .active
                    .as_ref()
                    .is_some_and(|cur| cur.job_id == job_id)
                {
                    self.transfer.active = None;
                    self.transfer.apply_all = false;
                }
                let undo_origin = match self.undo_in_flight {
                    Some(UndoInFlight::Transfer { job_id: jid, .. }) if jid == job_id => {
                        match self.undo_in_flight.take() {
                            Some(UndoInFlight::Transfer { origin, .. }) => Some(origin),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let is_normal = undo_origin.is_none();
                let clean_ok = !cancelled && errors.is_empty() && skipped_items == 0;
                if let Some(op_id) = self.integrations.pending_ole_drops.remove(&job_id) {
                    rs_explorer_shell::complete_async_ole_drop(op_id, clean_ok);
                }
                if kind == TransferKind::Move && clean_ok {
                    self.cut_paths.clear();
                }

                match undo_origin {
                    Some(UndoTransferOrigin::UndoMove { batch, remaining }) => {
                        let moved_srcs: HashSet<PathBuf> =
                            completed_top_level.iter().map(|t| t.src.clone()).collect();
                        let mut unmoved: Vec<TopLevelTransfer> = batch
                            .into_iter()
                            .filter(|orig| !moved_srcs.contains(&orig.dst))
                            .collect();
                        unmoved.extend(remaining);
                        if !unmoved.is_empty() {
                            self.push_undo(UndoEntry::Move { items: unmoved });
                        }
                        if !completed_top_level.is_empty() && !undo_incomplete {
                            // Invert confirmed paths (`src` was old dst, `dst` is real restored path!).
                            let redo_items: Vec<TopLevelTransfer> = completed_top_level
                                .into_iter()
                                .map(|t| TopLevelTransfer {
                                    src: t.dst,
                                    dst: t.src,
                                    is_dir: t.is_dir,
                                    dst_identity: t.dst_identity,
                                })
                                .collect();
                            self.push_redo(UndoEntry::Move { items: redo_items });
                            self.toast_message = Some((s.msg_undone_move.to_string(), false));
                        }
                    }
                    Some(UndoTransferOrigin::RedoMove { batch, remaining }) => {
                        let moved_srcs: HashSet<PathBuf> =
                            completed_top_level.iter().map(|t| t.src.clone()).collect();
                        let mut unmoved: Vec<TopLevelTransfer> = batch
                            .into_iter()
                            .filter(|orig| !moved_srcs.contains(&orig.src))
                            .collect();
                        unmoved.extend(remaining);
                        if !unmoved.is_empty() {
                            self.push_redo(UndoEntry::Move { items: unmoved });
                        }
                        if !completed_top_level.is_empty() && !undo_incomplete {
                            self.push_undo(UndoEntry::Move {
                                items: completed_top_level,
                            });
                            self.toast_message = Some((s.msg_redone_move.to_string(), false));
                        }
                    }
                    Some(UndoTransferOrigin::RedoCopy { entry }) => {
                        if !completed_top_level.is_empty() && !undo_incomplete {
                            if completed_top_level
                                .iter()
                                .all(|t| !t.is_dir && t.dst_identity.is_some())
                            {
                                self.push_undo(UndoEntry::Copy {
                                    items: completed_top_level,
                                    target_dir: target_dir.clone(),
                                });
                            }
                            self.toast_message = Some((s.msg_redone_copy.to_string(), false));
                        } else {
                            self.push_redo(entry);
                        }
                    }
                    None => {
                        if !undo_incomplete && !completed_top_level.is_empty() {
                            match kind {
                                TransferKind::Move => {
                                    self.push_undo(UndoEntry::Move {
                                        items: completed_top_level,
                                    });
                                }
                                TransferKind::Copy => {
                                    // Only record identity-verified files for Copy Undo; never
                                    // auto-delete copied directories where untracked user edits could exist.
                                    if completed_top_level
                                        .iter()
                                        .all(|t| !t.is_dir && t.dst_identity.is_some())
                                    {
                                        self.push_undo(UndoEntry::Copy {
                                            items: completed_top_level,
                                            target_dir: target_dir.clone(),
                                        });
                                    }
                                }
                            }
                            self.redo_stack.clear();
                        }
                    }
                }

                if cancelled {
                    self.toast_message = Some((s.xfer_cancelled.to_string(), false));
                } else if let Some(first_err) = errors.first() {
                    self.toast_message = Some((first_err.clone(), true));
                } else if is_normal && (completed_items > 0 || skipped_items > 0) {
                    let mut parts = Vec::new();
                    if completed_items > 0 {
                        let tmpl = match kind {
                            TransferKind::Copy => s.xfer_done_copy,
                            TransferKind::Move => s.xfer_done_move,
                        };
                        parts.push(tmpl.replace("{count}", &completed_items.to_string()));
                    }
                    if skipped_items > 0 {
                        parts.push(
                            s.xfer_skipped_items
                                .replace("{count}", &skipped_items.to_string()),
                        );
                    }
                    self.toast_message =
                        Some((parts.join(" · "), skipped_items > 0 && completed_items == 0));
                }

                let active_tab = self.workspace.active_tab();
                if !active_tab.is_virtual()
                    && !active_tab.is_deep_search()
                    && (active_tab.current_path == target_dir
                        || source_dirs.contains(&active_tab.current_path))
                {
                    self.trigger_active_reload();
                }
            }
        }
    }
}
