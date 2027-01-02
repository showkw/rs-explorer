use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use crossbeam_channel::Sender;

use crate::i18n::current_strings;

use super::engine::ExecCtx;
use super::ops::{
    is_link_or_junction, is_same_or_descendant, long_path, normalize_compare_path, same_parent_dir,
    try_atomic_same_volume_move, unique_copy_destination,
};
use super::scan::{ProgressTracker, scan_entry_totals};
use super::{JobControl, TransferEvent, TransferJob, TransferKind};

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
        expected_source_ids: job.expected_source_ids.clone(),
        errors: Vec::new(),
        completed_top_level: Vec::new(),
        undo_incomplete: false,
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
            completed_top_level: Vec::new(),
            undo_incomplete: true,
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
        if !ctx.verify_expected_source(src, is_dir) {
            continue;
        }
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
                    ctx.record_top_level(src.clone(), dst, true);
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
            let merged_existing = fs::symlink_metadata(long_path(&dst).as_ref()).is_ok();
            let ok = ctx.transfer_dir(&src, dst.clone(), items, bytes);
            if merged_existing {
                ctx.undo_incomplete = true;
            } else if ok {
                ctx.record_top_level(src, dst, true);
            }
        } else {
            ctx.transfer_file(&src, dst, bytes, true);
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
        completed_top_level: ctx.completed_top_level,
        undo_incomplete: ctx.undo_incomplete,
    });
}
