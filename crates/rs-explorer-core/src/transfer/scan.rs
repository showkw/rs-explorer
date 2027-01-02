use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;

use super::ops::{is_link_or_junction, long_path, normalize_compare_path};
use super::{
    JobControl, TransferConflict, TransferEvent, TransferJob, TransferKind, TransferProgress,
};

const MAX_SPEED_SAMPLES: usize = 24;
const SPEED_WINDOW: Duration = Duration::from_millis(250);
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(60);

pub(crate) struct ProgressTracker<'a> {
    pub(crate) job_id: u64,
    pub(crate) kind: TransferKind,
    pub(crate) target_dir: PathBuf,
    pub(crate) total_items: usize,
    pub(crate) completed_items: usize,
    pub(crate) skipped_items: usize,
    pub(crate) total_bytes: u64,
    pub(crate) transferred_bytes: u64,
    pub(crate) current_item: String,
    window_start: Instant,
    window_bytes: u64,
    bytes_per_sec: u64,
    speed_samples: Vec<u64>,
    last_emit: Instant,
    evt_tx: &'a Sender<TransferEvent>,
    ctrl: &'a JobControl,
}

impl<'a> ProgressTracker<'a> {
    pub(crate) fn new(
        job: &TransferJob,
        evt_tx: &'a Sender<TransferEvent>,
        ctrl: &'a JobControl,
    ) -> Self {
        let now = Instant::now();
        Self {
            job_id: job.job_id,
            kind: job.kind,
            target_dir: job.target_dir.clone(),
            total_items: 0,
            completed_items: 0,
            skipped_items: 0,
            total_bytes: 0,
            transferred_bytes: 0,
            current_item: String::new(),
            window_start: now,
            window_bytes: 0,
            bytes_per_sec: 0,
            speed_samples: Vec::with_capacity(MAX_SPEED_SAMPLES),
            last_emit: now.checked_sub(PROGRESS_EMIT_INTERVAL).unwrap_or(now),
            evt_tx,
            ctrl,
        }
    }

    pub(crate) fn record_bytes(&mut self, delta: u64) {
        self.transferred_bytes = self.transferred_bytes.saturating_add(delta);
        self.window_bytes = self.window_bytes.saturating_add(delta);
        let elapsed = self.window_start.elapsed();
        if elapsed >= SPEED_WINDOW {
            let secs = elapsed.as_secs_f64().max(0.001);
            let bps = (self.window_bytes as f64 / secs) as u64;
            self.bytes_per_sec = bps;
            if self.speed_samples.len() >= MAX_SPEED_SAMPLES {
                self.speed_samples.remove(0);
            }
            self.speed_samples.push(bps);
            self.window_start = Instant::now();
            self.window_bytes = 0;
        }
        self.emit_throttled();
    }

    pub(crate) fn emit_throttled(&mut self) {
        if self.last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
            self.emit(None);
        }
    }

    pub(crate) fn emit(&mut self, conflict: Option<TransferConflict>) {
        self.last_emit = Instant::now();
        let _ = self.evt_tx.send(TransferEvent::Progress(TransferProgress {
            job_id: self.job_id,
            kind: self.kind,
            target_dir: self.target_dir.clone(),
            total_items: self.total_items,
            completed_items: self.completed_items,
            total_bytes: self.total_bytes,
            transferred_bytes: self.transferred_bytes,
            current_item: self.current_item.clone(),
            bytes_per_sec: self.bytes_per_sec,
            speed_samples: self.speed_samples.clone(),
            paused: self.ctrl.is_paused(),
            conflict,
        }));
    }
}

struct ScanFrame {
    dir: PathBuf,
    pending_subdirs: Vec<PathBuf>,
    files: usize,
    bytes: u64,
}

fn scan_single_dir(
    dir: &Path,
    ctrl: &JobControl,
    tracker: &mut ProgressTracker<'_>,
    visited: &mut usize,
) -> Option<ScanFrame> {
    if ctrl.wait_if_paused_or_cancelled() {
        return None;
    }
    let Ok(rd) = fs::read_dir(long_path(dir).as_ref()) else {
        return Some(ScanFrame {
            dir: dir.to_path_buf(),
            pending_subdirs: Vec::new(),
            files: 0,
            bytes: 0,
        });
    };
    let mut pending_subdirs = Vec::new();
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry in rd.flatten() {
        *visited += 1;
        if visited.is_multiple_of(256) {
            if ctrl.wait_if_paused_or_cancelled() {
                return None;
            }
            tracker.current_item = entry.file_name().to_string_lossy().into_owned();
            tracker.emit_throttled();
        }
        let p = entry.path();
        let Ok(m) = fs::symlink_metadata(long_path(&p).as_ref()) else {
            continue;
        };
        if is_link_or_junction(&m) {
            continue;
        }
        if m.is_dir() {
            pending_subdirs.push(p);
        } else {
            let flen = m.len();
            files += 1;
            bytes = bytes.saturating_add(flen);
            tracker.total_items += 1;
            tracker.total_bytes = tracker.total_bytes.saturating_add(flen);
        }
    }
    pending_subdirs.reverse();
    Some(ScanFrame {
        dir: dir.to_path_buf(),
        pending_subdirs,
        files,
        bytes,
    })
}

/// Iteratively compute total item counts and byte sizes for `path` (plus per-directory stats for
/// fast-move accounting) using an explicit heap stack so deeply nested Windows extended paths can
/// never overflow the transfer worker's call stack.
pub(crate) fn scan_entry_totals(
    path: &Path,
    ctrl: &JobControl,
    tracker: &mut ProgressTracker<'_>,
    dir_stats: &mut HashMap<String, (usize, u64)>,
) -> (usize, u64) {
    if ctrl.wait_if_paused_or_cancelled() {
        return (0, 0);
    }
    let Ok(meta) = fs::symlink_metadata(long_path(path).as_ref()) else {
        return (0, 0);
    };
    if is_link_or_junction(&meta) {
        return (0, 0);
    }
    if !meta.is_dir() {
        let len = meta.len();
        tracker.total_items += 1;
        tracker.total_bytes = tracker.total_bytes.saturating_add(len);
        return (1, len);
    }

    let mut visited = 0usize;
    let Some(first) = scan_single_dir(path, ctrl, tracker, &mut visited) else {
        return (0, 0);
    };
    let mut stack = vec![first];

    while let Some(top) = stack.last_mut() {
        if ctrl.wait_if_paused_or_cancelled() {
            return (0, 0);
        }
        if let Some(child_dir) = top.pending_subdirs.pop() {
            let Some(child_frame) = scan_single_dir(&child_dir, ctrl, tracker, &mut visited) else {
                return (0, 0);
            };
            stack.push(child_frame);
        } else {
            let Some(frame) = stack.pop() else {
                break;
            };
            let stats = (frame.files.max(1), frame.bytes);
            dir_stats.insert(normalize_compare_path(&frame.dir), stats);
            if let Some(parent) = stack.last_mut() {
                parent.files += stats.0;
                parent.bytes = parent.bytes.saturating_add(stats.1);
            } else {
                return stats;
            }
        }
    }
    (0, 0)
}
