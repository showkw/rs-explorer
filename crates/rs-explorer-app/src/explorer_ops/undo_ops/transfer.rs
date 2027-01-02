use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{Context, Window};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::transfer::{TopLevelTransfer, TransferEvent, TransferKind};
use rs_explorer_shell::{
    ClipboardClearOutcome, ClipboardMode, ShellEvent, ShellRequest,
    claim_cut_clipboard_seq_with_job_token, clipboard_has_files, clipboard_sequence_number,
    is_cut_clipboard_seq_claimed, release_cut_clipboard_seq,
};

use crate::explorer_ops::extract_hwnd;
use crate::explorer_view::ExplorerApp;
use crate::views::TransferUiState;

use super::{UndoEntry, UndoInFlight, UndoTransferOrigin};

impl TransferUiState {
    /// Apply a newly observed `(seq, has_files)` snapshot. Returns `true` when `cut_paths`
    /// should be cleared because another app or window replaced/emptied the active Cut clipboard.
    /// Never overwrites `clipboard_has_files` during pending reconciliation (`can_paste_files()`
    /// already gates via `pending_clear_clipboard_seq`), preventing stale cache lockups if
    /// reconciliation later returns `SkippedChanged` or `Err` with an unchanged OS `seq`.
    pub fn apply_clipboard_snapshot(&mut self, seq: u32, has_files: bool) -> bool {
        if let Some(clearing) = self.pending_clear_clipboard_seq {
            if seq != clearing {
                self.pending_clear_clipboard_seq = None;
            } else {
                self.clipboard_seq = seq;
                self.clipboard_has_files = has_files;
                return false;
            }
        }
        let changed = seq != self.clipboard_seq;
        if changed {
            self.clipboard_seq = seq;
            self.clipboard_has_files = has_files;
        }
        if changed && self.cut_clipboard_seq.is_some_and(|cut_seq| cut_seq != seq) {
            self.cut_clipboard_seq = None;
            return true;
        }
        false
    }

    /// Lock-free refresh of whether the Windows clipboard currently holds pasteable `CF_HDROP`
    /// files (fast-path single `GetClipboardSequenceNumber()` integer comparison).
    pub fn sync_clipboard_state(&mut self) -> bool {
        let seq = clipboard_sequence_number();
        if seq == self.clipboard_seq && self.pending_clear_clipboard_seq != Some(seq) {
            return false;
        }
        let has_files = clipboard_has_files();
        self.apply_clipboard_snapshot(seq, has_files)
    }

    /// Record exact confirmed in-lock sequence number from `ShellEvent::ClipboardWritten`.
    /// Returns `true` if `cut_paths` must be cleared (e.g., Copy or already superseded externally).
    pub fn on_clipboard_written(
        &mut self,
        write_id: u64,
        mode: ClipboardMode,
        written_seq: u32,
        live_seq: u32,
        live_has_files: bool,
    ) -> bool {
        self.pending_clipboard_writes = self.pending_clipboard_writes.saturating_sub(1);
        let cleared_by_snapshot = self.apply_clipboard_snapshot(live_seq, live_has_files);
        if write_id != self.latest_clipboard_write_id {
            return cleared_by_snapshot;
        }
        match mode {
            ClipboardMode::Copy => {
                self.cut_clipboard_seq = None;
                true
            }
            ClipboardMode::Cut => {
                if live_seq == written_seq && live_has_files {
                    self.cut_clipboard_seq = Some(written_seq);
                    false
                } else {
                    self.cut_clipboard_seq = None;
                    true
                }
            }
        }
    }

    /// Roll back Cut state if the most recent `ClipboardWrite` failed on `ShellWorker`.
    pub fn on_clipboard_write_failed(&mut self, write_id: u64) -> bool {
        self.pending_clipboard_writes = self.pending_clipboard_writes.saturating_sub(1);
        if write_id == self.latest_clipboard_write_id {
            self.cut_clipboard_seq = None;
            return true;
        }
        false
    }

    /// Mark a finished Cut transfer's clipboard sequence as pending STA reconciliation without
    /// ever clobbering a newer Cut batch or mutating cached `clipboard_has_files`.
    pub fn mark_cut_clipboard_reconciling(&mut self, expected_seq: u32, clear_active_cut: bool) {
        let owned = self.cut_clipboard_seq == Some(expected_seq);
        if owned {
            if clear_active_cut {
                self.cut_clipboard_seq = None;
            } else {
                self.pending_reconcile_owned_cut = Some(expected_seq);
            }
        }
        self.pending_clear_clipboard_seq = Some(expected_seq);
    }

    /// Reconcile local clipboard state once `ShellEvent::ClipboardClearCompleted` returns.
    /// Forces a fresh `(live_seq, live_has_files)` sync even if `live_seq == self.clipboard_seq`,
    /// returning `(should_clear_cut_paths, optional_trimmed_remaining_paths)`.
    pub fn on_clipboard_clear_completed(
        &mut self,
        expected_seq: u32,
        outcome: &Result<ClipboardClearOutcome, String>,
        live_seq: u32,
        live_has_files: bool,
    ) -> (bool, Option<Vec<PathBuf>>) {
        if self.pending_clear_clipboard_seq == Some(expected_seq) {
            self.pending_clear_clipboard_seq = None;
        }
        let owned_cut = self
            .pending_reconcile_owned_cut
            .take_if(|s| *s == expected_seq)
            .is_some();
        let matches_active = self.cut_clipboard_seq == Some(expected_seq);
        let mut clear_cut = false;
        let mut trimmed_remaining = None;

        match outcome {
            Ok(ClipboardClearOutcome::Cleared { .. }) | Err(_) => {
                if matches_active || owned_cut {
                    self.cut_clipboard_seq = None;
                    clear_cut = true;
                }
            }
            Ok(ClipboardClearOutcome::Trimmed { new_seq, remaining }) => {
                if (matches_active || owned_cut) && live_seq == *new_seq {
                    self.cut_clipboard_seq = Some(*new_seq);
                    trimmed_remaining = Some(remaining.clone());
                } else if matches_active || owned_cut {
                    self.cut_clipboard_seq = None;
                    clear_cut = true;
                }
            }
            Ok(ClipboardClearOutcome::SkippedChanged) => {}
        }

        // Always write live `(seq, has_files)` unconditionally so unchanged-seq `SkippedChanged`
        // or `Err` never leaves Paste stuck disabled.
        self.clipboard_seq = live_seq;
        self.clipboard_has_files = live_has_files;
        if self
            .cut_clipboard_seq
            .is_some_and(|cut_seq| cut_seq != live_seq)
        {
            self.cut_clipboard_seq = None;
            clear_cut = true;
        }
        (clear_cut, trimmed_remaining)
    }

    /// Whether Paste should be enabled/shown right now: clipboard has `CF_HDROP` files (or a
    /// local Copy/Cut write is in flight) and is not a Cut payload actively claimed across any
    /// window in this process or awaiting reconciliation.
    #[must_use]
    pub fn can_paste_files(&self) -> bool {
        if !self.clipboard_has_files {
            return false;
        }
        if self.pending_clear_clipboard_seq == Some(self.clipboard_seq) {
            return false;
        }
        if is_cut_clipboard_seq_claimed(self.clipboard_seq)
            || self
                .pending_cut_clipboard
                .values()
                .any(|&s| s == self.clipboard_seq)
        {
            return false;
        }
        true
    }
}

impl ExplorerApp {
    /// Lock-free refresh of system clipboard file availability; auto-clears dimmed `cut_paths`
    /// if another app or window replaced or emptied our Cut clipboard.
    pub(crate) fn sync_clipboard_status(&mut self) {
        if self.transfer.sync_clipboard_state() {
            self.cut_paths.clear();
        }
    }

    pub(crate) fn note_clipboard_write_started(
        &mut self,
        paths: &[PathBuf],
        mode: ClipboardMode,
    ) -> u64 {
        self.transfer.pending_clear_clipboard_seq = None;
        self.transfer.pending_reconcile_owned_cut = None;
        self.transfer.pending_clipboard_writes =
            self.transfer.pending_clipboard_writes.saturating_add(1);
        self.transfer.latest_clipboard_write_id =
            self.transfer.latest_clipboard_write_id.wrapping_add(1);
        match mode {
            ClipboardMode::Copy => {
                self.cut_paths.clear();
                self.transfer.cut_clipboard_seq = None;
            }
            ClipboardMode::Cut => {
                self.cut_paths = paths.iter().cloned().collect();
                self.transfer.cut_clipboard_seq = None;
            }
        }
        self.transfer.latest_clipboard_write_id
    }

    pub(crate) fn handle_clipboard_shell_event(&mut self, evt: ShellEvent) {
        match evt {
            ShellEvent::ClipboardWritten {
                write_id,
                mode,
                seq,
                message,
            } => self.handle_clipboard_written(write_id, mode, seq, message),
            ShellEvent::ClipboardWriteFailed { write_id, message } => {
                self.handle_clipboard_write_failed(write_id, message);
            }
            ShellEvent::ClipboardPasteReady {
                sources,
                mode,
                target_dir,
                clipboard_seq,
            } => self.handle_clipboard_paste_ready(sources, mode, target_dir, clipboard_seq),
            ShellEvent::ClipboardClearCompleted {
                expected_seq,
                outcome,
            } => self.handle_clipboard_clear_completed(expected_seq, outcome),
            _ => {}
        }
    }

    pub(crate) fn handle_clipboard_written(
        &mut self,
        write_id: u64,
        mode: ClipboardMode,
        seq: u32,
        message: String,
    ) {
        let live_seq = clipboard_sequence_number();
        let live_has_files = clipboard_has_files();
        if self
            .transfer
            .on_clipboard_written(write_id, mode, seq, live_seq, live_has_files)
        {
            self.cut_paths.clear();
        }
        self.toast_message = Some((message, false));
    }

    pub(crate) fn handle_clipboard_write_failed(&mut self, write_id: u64, message: String) {
        if self.transfer.on_clipboard_write_failed(write_id) {
            self.cut_paths.clear();
        }
        self.toast_message = Some((message, true));
    }

    pub(crate) fn handle_clipboard_clear_completed(
        &mut self,
        expected_seq: u32,
        outcome: Result<ClipboardClearOutcome, String>,
    ) {
        let live_seq = clipboard_sequence_number();
        let live_has_files = clipboard_has_files();
        let (clear_cut, trimmed) = self.transfer.on_clipboard_clear_completed(
            expected_seq,
            &outcome,
            live_seq,
            live_has_files,
        );
        if let Some(remaining) = trimmed {
            self.cut_paths = remaining.into_iter().collect();
        } else if clear_cut {
            self.cut_paths.clear();
        }
        if let Err(err) = outcome {
            log::warn!("剪贴板清理回执失败 (seq={expected_seq}): {err}");
            self.toast_message = Some((err, true));
        }
    }

    pub fn clipboard_write_paths(
        &mut self,
        paths: Vec<PathBuf>,
        mode: ClipboardMode,
        window: &Window,
    ) {
        if !paths.is_empty() {
            let write_id = self.note_clipboard_write_started(&paths, mode);
            self.shell_worker.send(ShellRequest::ClipboardWrite {
                write_id,
                hwnd: extract_hwnd(window),
                paths,
                mode,
                expected_seq: None,
            });
        }
    }

    pub fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_path_vec();
        if !self.cut_paths.is_empty() {
            self.cut_paths.clear();
            cx.notify();
        }
        self.clipboard_write_paths(paths, ClipboardMode::Copy, window);
    }

    pub fn cut_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_path_vec();
        self.cut_paths = paths.iter().cloned().collect();
        self.clipboard_write_paths(paths, ClipboardMode::Cut, window);
        cx.notify();
    }

    pub fn paste_here(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        self.sync_clipboard_status();
        // Allow queued Ctrl+V right behind an in-flight Ctrl+C/Ctrl+X on the same FIFO ShellWorker;
        // bind `after_write_id` so a failed write cancels the dependent paste instead of pasting
        // stale clipboard contents.
        let after_write_id = (self.transfer.pending_clipboard_writes > 0)
            .then_some(self.transfer.latest_clipboard_write_id);
        if !self.transfer.can_paste_files() && after_write_id.is_none() {
            return;
        }
        let target_dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::ReadClipboardForPaste {
            hwnd: extract_hwnd(window),
            target_dir,
            after_write_id,
        });
    }

    pub(crate) fn handle_clipboard_paste_ready(
        &mut self,
        sources: Vec<PathBuf>,
        mode: ClipboardMode,
        target_dir: PathBuf,
        clipboard_seq: u32,
    ) {
        let job_claim_guard: Option<Box<dyn std::any::Any + Send>> = if mode == ClipboardMode::Cut {
            // Drop stale queued Cut pastes (rapid double Ctrl+V or already-cleared clipboard)
            // and atomically claim process-wide ownership across all sibling windows; the second
            // refcount lives inside `TransferJob` until the worker thread actually terminates.
            if clipboard_seq != clipboard_sequence_number()
                || self.transfer.pending_clear_clipboard_seq == Some(clipboard_seq)
            {
                return;
            }
            let Some(token) = claim_cut_clipboard_seq_with_job_token(clipboard_seq) else {
                return;
            };
            Some(Box::new(token))
        } else {
            None
        };
        let kind = match mode {
            ClipboardMode::Copy => TransferKind::Copy,
            ClipboardMode::Cut => TransferKind::Move,
        };
        self.transfer.collapsed = false;
        self.transfer.apply_all = false;
        let job_id =
            self.transfer
                .manager
                .enqueue_with_guard(kind, sources, target_dir, job_claim_guard);
        if mode == ClipboardMode::Cut {
            self.transfer
                .pending_cut_clipboard
                .insert(job_id, clipboard_seq);
        }
    }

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
                let cut_clip_seq = self.transfer.pending_cut_clipboard.remove(&job_id);
                let is_normal = undo_origin.is_none();
                let clean_ok = !cancelled && errors.is_empty() && skipped_items == 0;
                if let Some(op_id) = self.integrations.pending_ole_drops.remove(&job_id) {
                    rs_explorer_shell::complete_async_ole_drop(op_id, clean_ok);
                }
                if kind == TransferKind::Move
                    && let Some(expected_seq) = cut_clip_seq
                {
                    // `clean_ok` covers empty cross-volume dirs; `undo_incomplete` also catches
                    // merged empty directories in partial moves where `completed_items == 0`.
                    let may_have_moved_any = clean_ok
                        || completed_items > 0
                        || !completed_top_level.is_empty()
                        || undo_incomplete;
                    let matches_active = self.transfer.cut_clipboard_seq == Some(expected_seq);
                    if may_have_moved_any {
                        if clean_ok && matches_active {
                            self.cut_paths.clear();
                        }
                        self.transfer
                            .mark_cut_clipboard_reconciling(expected_seq, clean_ok);
                        self.shell_worker.send(ShellRequest::ReconcileCutClipboard {
                            hwnd: self.transfer.window_hwnd,
                            expected_seq,
                            full_consume: clean_ok,
                        });
                    } else {
                        // Zero items moved (e.g. cancelled before moving): release caller claim ref.
                        release_cut_clipboard_seq(expected_seq);
                    }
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

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
