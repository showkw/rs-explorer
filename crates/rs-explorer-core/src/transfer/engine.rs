use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crossbeam_channel::Sender;

use crate::i18n::current_strings;

use super::ops::{
    CopyError, FileIdentity, copy_or_move_file_native, is_link_or_junction, is_same_or_descendant,
    long_path, modified_unix_secs, normalize_compare_path, query_path_identity, same_parent_dir,
    try_atomic_same_volume_move, unique_copy_destination,
};
use super::scan::{ProgressTracker, scan_entry_totals};
use super::{
    ConflictAction, ConflictDecision, JobControl, TransferConflict, TransferEvent, TransferJob,
    TransferKind,
};

struct DirFrame {
    src_dir: PathBuf,
    pending_subdirs: Vec<(PathBuf, PathBuf)>,
    all_children_ok: bool,
}

enum EnterDir {
    Done(bool),
    Frame(DirFrame),
}

struct ExecCtx<'a> {
    kind: TransferKind,
    global_conflict: Option<ConflictAction>,
    dir_stats: HashMap<String, (usize, u64)>,
    errors: Vec<String>,
    tracker: ProgressTracker<'a>,
    ctrl: &'a JobControl,
}

impl<'a> ExecCtx<'a> {
    fn resolve_conflict(&mut self, src: &Path, dst: &Path, is_dir: bool) -> ConflictAction {
        if let Some(policy) = self.global_conflict {
            return policy;
        }
        let src_meta = fs::symlink_metadata(long_path(src).as_ref()).ok();
        let dst_meta = fs::symlink_metadata(long_path(dst).as_ref()).ok();
        let conflict = TransferConflict {
            job_id: self.tracker.job_id,
            source: src.to_path_buf(),
            destination: dst.to_path_buf(),
            is_dir,
            src_size: src_meta.as_ref().map_or(0, fs::Metadata::len),
            dst_size: dst_meta.as_ref().map_or(0, fs::Metadata::len),
            src_modified: src_meta.as_ref().and_then(modified_unix_secs),
            dst_modified: dst_meta.as_ref().and_then(modified_unix_secs),
        };
        let rx = self.ctrl.register_conflict_waiter();
        self.tracker.emit(Some(conflict));
        let decision = rx.recv().unwrap_or(ConflictDecision {
            action: ConflictAction::CancelAll,
            apply_to_all: true,
        });
        if decision.apply_to_all && decision.action != ConflictAction::CancelAll {
            self.global_conflict = Some(decision.action);
        }
        if decision.action == ConflictAction::CancelAll {
            self.ctrl.cancel();
        }
        self.tracker.emit(None);
        decision.action
    }

    fn transfer_file(&mut self, src: &Path, initial_dst: PathBuf, file_size: u64) -> bool {
        if self.ctrl.wait_if_paused_or_cancelled() {
            return false;
        }
        let mut dst = initial_dst;
        let mut replace = false;
        let mut expected_dst: Option<FileIdentity> = None;

        if let Ok(dst_meta) = fs::symlink_metadata(long_path(&dst).as_ref()) {
            let dst_is_dir = dst_meta.is_dir();
            let dst_is_link = is_link_or_junction(&dst_meta);
            // Snapshot destination identity BEFORE presenting the conflict prompt so concurrent
            // modifications during either confirmation or a long copy are detected before overwrite.
            let dst_identity = if !dst_is_dir && !dst_is_link {
                Some(query_path_identity(&dst))
            } else {
                None
            };
            let action = self.resolve_conflict(src, &dst, dst_is_dir);
            if self.ctrl.wait_if_paused_or_cancelled() {
                return false;
            }
            match action {
                ConflictAction::CancelAll => return false,
                ConflictAction::Skip => {
                    self.tracker.skipped_items += 1;
                    self.tracker.transferred_bytes =
                        self.tracker.transferred_bytes.saturating_add(file_size);
                    return false;
                }
                ConflictAction::KeepBoth => {
                    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
                    let name = dst
                        .file_name()
                        .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
                    dst = unique_copy_destination(parent, &name, false);
                }
                ConflictAction::Replace => {
                    if dst_is_dir || dst_is_link {
                        self.errors.push(format!(
                            "{}: {}",
                            current_strings().xfer_err_type_conflict,
                            dst.display()
                        ));
                        return false;
                    }
                    match dst_identity {
                        Some(Ok(id)) => {
                            replace = true;
                            expected_dst = Some(id);
                        }
                        Some(Err(e)) if e.kind() == io::ErrorKind::NotFound => {
                            // Target disappeared before publish; fall back to fail-if-exists.
                            replace = false;
                            expected_dst = None;
                        }
                        Some(Err(e)) => {
                            self.errors.push(format!("{}: {e}", dst.display()));
                            return false;
                        }
                        None => return false,
                    }
                }
            }
        }

        self.tracker.current_item = src.file_name().map_or_else(
            || src.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.tracker.emit_throttled();

        if self.kind == TransferKind::Move {
            match try_atomic_same_volume_move(src, &dst, replace, expected_dst) {
                Ok(true) => {
                    self.tracker.completed_items += 1;
                    self.tracker.record_bytes(file_size);
                    return true;
                }
                Ok(false) => {}
                Err(e) => {
                    self.errors.push(format!("{}: {e}", src.display()));
                    return false;
                }
            }
        }

        let delete_source_after = self.kind == TransferKind::Move;
        let tracker = &mut self.tracker;
        let res = copy_or_move_file_native(
            src,
            &dst,
            replace,
            expected_dst,
            delete_source_after,
            self.ctrl,
            &mut |n| tracker.record_bytes(n),
        );
        match res {
            Ok(()) => {
                self.tracker.completed_items += 1;
                true
            }
            Err(CopyError::Cancelled) => false,
            Err(CopyError::Io(e)) => {
                self.errors.push(format!("{}: {e}", src.display()));
                false
            }
        }
    }

    fn enter_dir_frame(
        &mut self,
        src_dir: &Path,
        dst_dir: PathBuf,
        dir_items: usize,
        dir_bytes: u64,
    ) -> EnterDir {
        if self.ctrl.wait_if_paused_or_cancelled() {
            return EnterDir::Done(false);
        }
        let mut target_dir = dst_dir;
        let dst_meta = fs::symlink_metadata(long_path(&target_dir).as_ref()).ok();

        if self.kind == TransferKind::Move && dst_meta.is_none() {
            self.tracker.current_item = src_dir.file_name().map_or_else(
                || src_dir.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            self.tracker.emit_throttled();
            match try_atomic_same_volume_move(src_dir, &target_dir, false, None) {
                Ok(true) => {
                    self.tracker.completed_items += dir_items.max(1);
                    self.tracker.record_bytes(dir_bytes);
                    return EnterDir::Done(true);
                }
                Ok(false) => {}
                Err(e) => {
                    self.errors.push(format!("{}: {e}", src_dir.display()));
                    return EnterDir::Done(false);
                }
            }
        }

        if let Some(meta) = dst_meta {
            if is_link_or_junction(&meta) {
                self.errors.push(format!(
                    "{}: {}",
                    current_strings().xfer_err_reparse_dst,
                    target_dir.display()
                ));
                return EnterDir::Done(false);
            }
            if !meta.is_dir() {
                let action = self.resolve_conflict(src_dir, &target_dir, false);
                if self.ctrl.wait_if_paused_or_cancelled() {
                    return EnterDir::Done(false);
                }
                match action {
                    ConflictAction::CancelAll | ConflictAction::Skip => {
                        if action == ConflictAction::Skip {
                            self.tracker.skipped_items += 1;
                        }
                        return EnterDir::Done(false);
                    }
                    ConflictAction::KeepBoth => {
                        let parent = target_dir.parent().unwrap_or_else(|| Path::new("."));
                        let name = target_dir.file_name().map_or_else(
                            || "folder".to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        target_dir = unique_copy_destination(parent, &name, true);
                    }
                    ConflictAction::Replace => {
                        self.errors.push(format!(
                            "{}: {}",
                            current_strings().xfer_err_type_conflict,
                            target_dir.display()
                        ));
                        return EnterDir::Done(false);
                    }
                }
            } else if is_same_or_descendant(src_dir, &target_dir) {
                self.errors.push(format!(
                    "{}: {}",
                    current_strings().xfer_err_self_cycle,
                    target_dir.display()
                ));
                return EnterDir::Done(false);
            }
        }

        if let Err(e) = fs::create_dir_all(long_path(&target_dir).as_ref()) {
            self.errors.push(format!("{}: {e}", target_dir.display()));
            return EnterDir::Done(false);
        }

        let entries = match fs::read_dir(long_path(src_dir).as_ref()) {
            Ok(rd) => rd,
            Err(e) => {
                self.errors.push(format!("{}: {e}", src_dir.display()));
                return EnterDir::Done(false);
            }
        };

        let mut all_children_ok = true;
        let mut pending_subdirs = Vec::new();
        for entry_res in entries {
            if self.ctrl.wait_if_paused_or_cancelled() {
                return EnterDir::Done(false);
            }
            let entry = match entry_res {
                Ok(e) => e,
                Err(e) => {
                    self.errors.push(format!("{}: {e}", src_dir.display()));
                    all_children_ok = false;
                    continue;
                }
            };
            let child_src = entry.path();
            let meta = match fs::symlink_metadata(long_path(&child_src).as_ref()) {
                Ok(m) => m,
                Err(e) => {
                    self.errors.push(format!("{}: {e}", child_src.display()));
                    all_children_ok = false;
                    continue;
                }
            };
            if is_link_or_junction(&meta) {
                self.tracker.skipped_items += 1;
                all_children_ok = false;
                continue;
            }
            let child_dst = target_dir.join(entry.file_name());
            if meta.is_dir() {
                pending_subdirs.push((child_src, child_dst));
            } else if !self.transfer_file(&child_src, child_dst, meta.len()) {
                all_children_ok = false;
            }
        }
        pending_subdirs.reverse();
        EnterDir::Frame(DirFrame {
            src_dir: src_dir.to_path_buf(),
            pending_subdirs,
            all_children_ok,
        })
    }

    /// Iteratively copy or move a directory tree using an explicit heap stack (post-order source
    /// cleanup on Move) so arbitrarily deep Windows extended paths never risk stack overflow.
    fn transfer_dir(
        &mut self,
        src_dir: &Path,
        dst_dir: PathBuf,
        dir_items: usize,
        dir_bytes: u64,
    ) -> bool {
        let first = match self.enter_dir_frame(src_dir, dst_dir, dir_items, dir_bytes) {
            EnterDir::Done(ok) => return ok,
            EnterDir::Frame(frame) => frame,
        };
        let mut stack = vec![first];

        while let Some(top) = stack.last_mut() {
            if self.ctrl.wait_if_paused_or_cancelled() {
                return false;
            }
            if let Some((child_src, child_dst)) = top.pending_subdirs.pop() {
                let key = normalize_compare_path(&child_src);
                let (sub_items, sub_bytes) = self.dir_stats.get(&key).copied().unwrap_or((1, 0));
                match self.enter_dir_frame(&child_src, child_dst, sub_items, sub_bytes) {
                    EnterDir::Done(ok) => {
                        if !ok && let Some(parent) = stack.last_mut() {
                            parent.all_children_ok = false;
                        }
                    }
                    EnterDir::Frame(child_frame) => {
                        stack.push(child_frame);
                    }
                }
            } else {
                let Some(frame) = stack.pop() else {
                    break;
                };
                let mut dir_ok = frame.all_children_ok;
                if self.kind == TransferKind::Move
                    && dir_ok
                    && !self.ctrl.is_cancelled()
                    && let Err(e) = fs::remove_dir(long_path(&frame.src_dir).as_ref())
                {
                    self.errors
                        .push(format!("{}: {e}", frame.src_dir.display()));
                    dir_ok = false;
                }
                if let Some(parent) = stack.last_mut() {
                    if !dir_ok {
                        parent.all_children_ok = false;
                    }
                } else {
                    return dir_ok;
                }
            }
        }
        true
    }
}

pub(crate) fn run_transfer_job(
    job: TransferJob,
    ctrl: &JobControl,
    evt_tx: &Sender<TransferEvent>,
) {
    let mut source_dirs = Vec::new();
    let mut seen_dirs = HashSet::new();
    for src in &job.sources {
        if let Some(parent) = src.parent() {
            let key = normalize_compare_path(parent);
            if seen_dirs.insert(key) {
                source_dirs.push(parent.to_path_buf());
            }
        }
    }

    let mut ctx = ExecCtx {
        kind: job.kind,
        global_conflict: None,
        dir_stats: HashMap::new(),
        errors: Vec::new(),
        tracker: ProgressTracker::new(&job, evt_tx, ctrl),
        ctrl,
    };

    ctx.tracker.total_items = job.sources.len().max(1);
    ctx.tracker.current_item = job
        .sources
        .first()
        .and_then(|p| p.file_name())
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    ctx.tracker.emit(None);

    if let Ok(target_meta) = fs::symlink_metadata(long_path(&job.target_dir).as_ref())
        && is_link_or_junction(&target_meta)
    {
        ctx.errors.push(format!(
            "{}: {}",
            current_strings().xfer_err_reparse_dst,
            job.target_dir.display()
        ));
        let _ = evt_tx.send(TransferEvent::Finished {
            job_id: job.job_id,
            kind: job.kind,
            target_dir: job.target_dir,
            source_dirs,
            completed_items: 0,
            skipped_items: 0,
            cancelled: ctrl.is_cancelled(),
            errors: ctx.errors,
        });
        return;
    }

    let mut plan: Vec<(PathBuf, PathBuf, bool, usize, u64)> = Vec::with_capacity(job.sources.len());
    ctx.tracker.total_items = 0;

    for src in &job.sources {
        if ctrl.wait_if_paused_or_cancelled() {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(long_path(src).as_ref()) else {
            ctx.errors.push(format!(
                "{}: {}",
                current_strings().xfer_err_not_found,
                src.display()
            ));
            continue;
        };
        if is_link_or_junction(&meta) {
            ctx.tracker.skipped_items += 1;
            continue;
        }
        let is_dir = meta.is_dir();
        if is_dir && is_same_or_descendant(src, &job.target_dir) {
            ctx.errors.push(format!(
                "{}: {}",
                current_strings().xfer_err_self_cycle,
                src.display()
            ));
            continue;
        }
        let Some(name_os) = src.file_name() else {
            continue;
        };
        let name = name_os.to_string_lossy().into_owned();
        let same_dir = same_parent_dir(src, &job.target_dir);
        if same_dir && job.kind == TransferKind::Move {
            ctx.tracker.skipped_items += 1;
            continue;
        }
        let dst = if same_dir && job.kind == TransferKind::Copy {
            unique_copy_destination(&job.target_dir, &name, is_dir)
        } else {
            job.target_dir.join(&name)
        };

        if is_dir
            && job.kind == TransferKind::Move
            && fs::symlink_metadata(long_path(&dst).as_ref()).is_err()
        {
            match try_atomic_same_volume_move(src, &dst, false, None) {
                Ok(true) => {
                    ctx.tracker.total_items += 1;
                    ctx.tracker.completed_items += 1;
                    ctx.tracker.current_item = name;
                    ctx.tracker.emit_throttled();
                    continue;
                }
                Ok(false) => {}
                Err(e) => {
                    ctx.errors.push(format!("{}: {e}", src.display()));
                    continue;
                }
            }
        }

        let (items, bytes) = scan_entry_totals(src, ctrl, &mut ctx.tracker, &mut ctx.dir_stats);
        plan.push((src.clone(), dst, is_dir, items, bytes));
    }

    ctx.tracker.emit(None);

    for (src, dst, is_dir, items, bytes) in plan {
        if ctrl.wait_if_paused_or_cancelled() {
            break;
        }
        if is_dir {
            ctx.transfer_dir(&src, dst, items, bytes);
        } else {
            ctx.transfer_file(&src, dst, bytes);
        }
    }

    let _ = evt_tx.send(TransferEvent::Finished {
        job_id: job.job_id,
        kind: job.kind,
        target_dir: job.target_dir,
        source_dirs,
        completed_items: ctx.tracker.completed_items,
        skipped_items: ctx.tracker.skipped_items,
        cancelled: ctrl.is_cancelled(),
        errors: ctx.errors,
    });
}
