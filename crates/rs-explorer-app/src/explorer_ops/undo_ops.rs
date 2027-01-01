use std::path::PathBuf;

use gpui::Context;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_shell::{RenameOrigin, ShellRequest};

use crate::explorer_view::ExplorerApp;

/// Reversible local filesystem operation tracked for `Ctrl+Z` / `Ctrl+Y` undo/redo.
#[derive(Debug, Clone)]
pub enum UndoEntry {
    Rename { from: PathBuf, to: PathBuf },
}

impl ExplorerApp {
    /// Update undo/redo stacks strictly after the Windows filesystem confirms a rename succeeded,
    /// using the real paths returned by `rs-explorer-shell`.
    pub fn handle_rename_confirmed(&mut self, from: PathBuf, to: PathBuf, origin: RenameOrigin) {
        self.undo_in_flight = false;
        match origin {
            RenameOrigin::Normal => {
                self.undo_stack.push(UndoEntry::Rename { from, to });
                if self.undo_stack.len() > 64 {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
            }
            RenameOrigin::Undo => {
                if let Some(pos) = self
                    .undo_stack
                    .iter()
                    .rposition(|e| matches!(e, UndoEntry::Rename { to: t, .. } if *t == from))
                {
                    self.undo_stack.remove(pos);
                }
                // `from` was the newer path and `to` is the restored original path.
                self.redo_stack
                    .push(UndoEntry::Rename { from: to, to: from });
                if self.redo_stack.len() > 64 {
                    self.redo_stack.remove(0);
                }
            }
            RenameOrigin::Redo => {
                if let Some(pos) = self
                    .redo_stack
                    .iter()
                    .rposition(|e| matches!(e, UndoEntry::Rename { from: f, .. } if *f == from))
                {
                    self.redo_stack.remove(pos);
                }
                self.undo_stack.push(UndoEntry::Rename { from, to });
                if self.undo_stack.len() > 64 {
                    self.undo_stack.remove(0);
                }
            }
        }
    }

    pub fn undo_last_action(&mut self, cx: &mut Context<Self>) {
        if self.undo_in_flight {
            return;
        }
        let Some(op) = self.undo_stack.last().cloned() else {
            self.toast_message = Some((current_strings().msg_nothing_to_undo.to_string(), false));
            cx.notify();
            return;
        };
        match op {
            UndoEntry::Rename { from, to } => {
                if let Some(orig_name) = from.file_name().map(|n| n.to_string_lossy().into_owned())
                {
                    self.undo_in_flight = true;
                    self.shell_worker.send(ShellRequest::Rename {
                        src: to,
                        new_name: orig_name,
                        origin: RenameOrigin::Undo,
                    });
                }
            }
        }
        cx.notify();
    }

    pub fn redo_last_action(&mut self, cx: &mut Context<Self>) {
        if self.undo_in_flight {
            return;
        }
        let Some(op) = self.redo_stack.last().cloned() else {
            self.toast_message = Some((current_strings().msg_nothing_to_redo.to_string(), false));
            cx.notify();
            return;
        };
        match op {
            UndoEntry::Rename { from, to } => {
                if let Some(new_name) = to.file_name().map(|n| n.to_string_lossy().into_owned()) {
                    self.undo_in_flight = true;
                    self.shell_worker.send(ShellRequest::Rename {
                        src: from,
                        new_name,
                        origin: RenameOrigin::Redo,
                    });
                }
            }
        }
        cx.notify();
    }
}
