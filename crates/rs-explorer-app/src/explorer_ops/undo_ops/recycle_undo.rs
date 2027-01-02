use std::path::PathBuf;

use gpui::Context;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_shell::{RecycledItem, RestoredRecycleItem, ShellEvent};

use crate::explorer_view::ExplorerApp;

use super::{UndoEntry, UndoInFlight};

impl ExplorerApp {
    /// Record confirmed items moved to the Windows Recycle Bin so `Ctrl+Z` restores them intact.
    pub fn record_recycled_delete(&mut self, items: Vec<RecycledItem>) {
        if !items.is_empty() {
            self.push_undo(UndoEntry::Recycle { items });
            self.redo_stack.clear();
        }
    }

    /// Dispatch recycle-delete / undo-restore / redo-delete events emitted by `ShellWorker`.
    pub(crate) fn handle_recycle_shell_event(&mut self, evt: ShellEvent, cx: &mut Context<Self>) {
        match evt {
            ShellEvent::Deleted {
                message,
                recycled,
                refresh_dir,
            } => {
                self.toast_message = Some((message, false));
                self.record_recycled_delete(recycled);
                self.reload_if_showing_dir(&refresh_dir, cx);
            }
            ShellEvent::RecycledRestored {
                op_id,
                restored,
                remaining,
                error,
                refresh_dir,
            } => self.handle_recycled_restored(op_id, restored, remaining, error, refresh_dir),
            ShellEvent::DeleteRedone {
                op_id,
                recycled,
                remaining,
                error,
                refresh_dir,
            } => self.handle_delete_redone(op_id, recycled, remaining, error, refresh_dir),
            _ => {}
        }
    }

    /// Commit `Ctrl+Z` Recycle Bin restore strictly after the STA worker moves `$R` back & cleans `$I`.
    pub(crate) fn handle_recycled_restored(
        &mut self,
        op_id: u64,
        restored: Vec<RestoredRecycleItem>,
        remaining: Vec<RecycledItem>,
        error: Option<String>,
        refresh_dir: PathBuf,
    ) {
        let Some(UndoInFlight::RestoreRecycled { op_id: cur_id, .. }) = self.undo_in_flight else {
            return;
        };
        if cur_id != op_id {
            return;
        }
        let Some(UndoInFlight::RestoreRecycled { entry, .. }) = self.undo_in_flight.take() else {
            return;
        };
        let s = current_strings();
        if restored.is_empty() {
            self.push_undo(entry);
            if let Some(err) = error {
                self.toast_message = Some((err, true));
            }
            return;
        }
        if !remaining.is_empty() {
            self.push_undo(UndoEntry::Recycle { items: remaining });
        }
        self.push_redo(UndoEntry::DeletedRedo { items: restored });
        self.toast_message = Some(match error {
            Some(err) => (err, true),
            None => (s.msg_undone_delete.to_string(), false),
        });
        if !self.workspace.active_tab().is_virtual()
            && self.workspace.active_tab().current_path == refresh_dir
        {
            self.trigger_active_reload();
        }
    }

    /// Commit `Ctrl+Y` redo-delete strictly after the STA worker re-recycles verified items.
    pub(crate) fn handle_delete_redone(
        &mut self,
        op_id: u64,
        recycled: Vec<RecycledItem>,
        remaining: Vec<RestoredRecycleItem>,
        error: Option<String>,
        refresh_dir: PathBuf,
    ) {
        let Some(UndoInFlight::RedoRecycle { op_id: cur_id, .. }) = self.undo_in_flight else {
            return;
        };
        if cur_id != op_id {
            return;
        }
        let Some(UndoInFlight::RedoRecycle { entry, .. }) = self.undo_in_flight.take() else {
            return;
        };
        let s = current_strings();
        if recycled.is_empty() {
            self.push_redo(entry);
            if let Some(err) = error {
                self.toast_message = Some((err, true));
            }
            return;
        }
        if !remaining.is_empty() {
            self.push_redo(UndoEntry::DeletedRedo { items: remaining });
        }
        self.push_undo(UndoEntry::Recycle { items: recycled });
        self.toast_message = Some(match error {
            Some(err) => (err, true),
            None => (s.msg_redone_delete.to_string(), false),
        });
        if !self.workspace.active_tab().is_virtual()
            && self.workspace.active_tab().current_path == refresh_dir
        {
            self.trigger_active_reload();
        }
    }
}
