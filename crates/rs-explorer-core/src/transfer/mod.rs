mod engine;
mod ops;
mod path_util;
mod runner;
mod scan;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

static IN_FLIGHT_TRANSFERS: AtomicUsize = AtomicUsize::new(0);
static TRANSFER_DONE_LOCK: Mutex<()> = Mutex::new(());
static TRANSFER_DONE_CV: Condvar = Condvar::new();

/// Wait up to `timeout` on process shutdown for cancelled/active transfers to finish cleaning up
/// staging files (`.rsx-part-*.tmp`) so closing the last window never leaves partial artifacts.
pub fn wait_for_in_flight_transfers(timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut guard = TRANSFER_DONE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    while IN_FLIGHT_TRANSFERS.load(Ordering::Acquire) > 0 {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let (next, res) = TRANSFER_DONE_CV
            .wait_timeout(guard, remaining)
            .unwrap_or_else(|e| e.into_inner());
        guard = next;
        if res.timed_out() {
            break;
        }
    }
}

struct TransferActiveGuard;

impl TransferActiveGuard {
    fn enter() -> Self {
        IN_FLIGHT_TRANSFERS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for TransferActiveGuard {
    fn drop(&mut self) {
        if IN_FLIGHT_TRANSFERS.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _guard = TRANSFER_DONE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            TRANSFER_DONE_CV.notify_all();
        }
    }
}

/// Kind of filesystem transfer executed by [`TransferManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    Copy,
    Move,
}

/// User decision when a destination path already exists during transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    Replace,
    Skip,
    KeepBoth,
    CancelAll,
}

/// Interactive conflict resolution reply sent from the UI to the paused transfer worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictDecision {
    pub action: ConflictAction,
    pub apply_to_all: bool,
}

/// Details of an active destination collision awaiting user decision.
#[derive(Debug, Clone)]
pub struct TransferConflict {
    pub job_id: u64,
    pub source: PathBuf,
    pub destination: PathBuf,
    pub is_dir: bool,
    pub src_size: u64,
    pub dst_size: u64,
    pub src_modified: Option<i64>,
    pub dst_modified: Option<i64>,
}

/// Coalesced live progress snapshot rendered by the non-blocking transfer panel.
#[derive(Debug, Clone)]
pub struct TransferProgress {
    pub job_id: u64,
    pub kind: TransferKind,
    pub target_dir: PathBuf,
    pub total_items: usize,
    pub completed_items: usize,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub current_item: String,
    pub bytes_per_sec: u64,
    /// Rolling throughput history (up to 24 samples, bytes/sec) for the live speed sparkline.
    pub speed_samples: Vec<u64>,
    pub paused: bool,
    pub conflict: Option<TransferConflict>,
}

pub use ops::{FileIdentity, query_path_identity};

/// A single top-level item that transferred cleanly without replacing or merging into existing data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopLevelTransfer {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub is_dir: bool,
    pub dst_identity: Option<FileIdentity>,
}

/// Events emitted asynchronously from [`TransferManager`] to the UI event bridge.
#[derive(Debug, Clone)]
pub enum TransferEvent {
    Progress(TransferProgress),
    Finished {
        job_id: u64,
        kind: TransferKind,
        target_dir: PathBuf,
        source_dirs: Vec<PathBuf>,
        completed_items: usize,
        skipped_items: usize,
        cancelled: bool,
        errors: Vec<String>,
        /// Top-level non-replacing, non-merging completed transfers safe to record for undo/redo.
        completed_top_level: Vec<TopLevelTransfer>,
        /// `true` when any item replaced existing data, merged into an existing dir, or exceeded cap.
        undo_incomplete: bool,
    },
}

pub(crate) struct TransferJob {
    pub job_id: u64,
    pub kind: TransferKind,
    pub sources: Vec<PathBuf>,
    pub target_dir: PathBuf,
    /// Optional per-source verified identity preconditions (used by Undo/Redo Move so externally
    /// swapped or unrelated files/directories at the old path are NEVER moved).
    pub expected_source_ids: HashMap<PathBuf, FileIdentity>,
    _active_guard: TransferActiveGuard,
    /// Optional RAII guard dropped strictly after the worker thread finishes or cancels this job
    /// (e.g. holding a process-wide Cut clipboard claim across window close).
    _completion_guard: Option<Box<dyn std::any::Any + Send>>,
}

pub(crate) struct JobControl {
    cancelled: AtomicBool,
    paused: Mutex<bool>,
    pause_cv: Condvar,
    conflict_tx: Mutex<Option<Sender<ConflictDecision>>>,
}

impl JobControl {
    fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            paused: Mutex::new(false),
            pause_cv: Condvar::new(),
            conflict_tx: Mutex::new(None),
        }
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) fn is_paused(&self) -> bool {
        *self.paused.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        let mut guard = self.paused.lock().unwrap_or_else(|e| e.into_inner());
        *guard = paused;
        self.pause_cv.notify_all();
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        {
            let mut guard = self.paused.lock().unwrap_or_else(|e| e.into_inner());
            *guard = false;
            self.pause_cv.notify_all();
        }
        if let Some(tx) = self
            .conflict_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(ConflictDecision {
                action: ConflictAction::CancelAll,
                apply_to_all: true,
            });
        }
    }

    /// Block cooperatively while paused; returns `true` when the job has been cancelled.
    pub(crate) fn wait_if_paused_or_cancelled(&self) -> bool {
        if self.is_cancelled() {
            return true;
        }
        let mut guard = self.paused.lock().unwrap_or_else(|e| e.into_inner());
        while *guard && !self.is_cancelled() {
            guard = self.pause_cv.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        self.is_cancelled()
    }

    pub(crate) fn register_conflict_waiter(&self) -> Receiver<ConflictDecision> {
        let (tx, rx) = unbounded();
        let mut slot = self.conflict_tx.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_cancelled() {
            let _ = tx.send(ConflictDecision {
                action: ConflictAction::CancelAll,
                apply_to_all: true,
            });
        } else {
            *slot = Some(tx);
        }
        rx
    }

    pub(crate) fn resolve_conflict(&self, decision: ConflictDecision) {
        if decision.action == ConflictAction::CancelAll {
            self.cancel();
            return;
        }
        if let Some(tx) = self
            .conflict_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(decision);
        }
    }
}

/// Dedicated background file transfer engine completely decoupled from the UI and COM STA threads.
pub struct TransferManager {
    job_tx: Sender<TransferJob>,
    evt_rx: Receiver<TransferEvent>,
    controls: Arc<Mutex<HashMap<u64, Arc<JobControl>>>>,
    next_id: AtomicU64,
    shutdown: Arc<AtomicBool>,
}

impl TransferManager {
    #[must_use]
    pub fn spawn() -> Self {
        let (job_tx, job_rx) = unbounded::<TransferJob>();
        let (evt_tx, evt_rx) = unbounded::<TransferEvent>();
        let controls: Arc<Mutex<HashMap<u64, Arc<JobControl>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let worker_controls = Arc::clone(&controls);
        let worker_shut = Arc::clone(&shutdown);
        let _ = thread::Builder::new()
            .name("rs-explorer-transfer".to_string())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    if worker_shut.load(Ordering::Acquire) {
                        worker_controls
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&job.job_id);
                        drop(job);
                        continue;
                    }
                    let ctrl = worker_controls
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&job.job_id)
                        .cloned()
                        .unwrap_or_else(|| Arc::new(JobControl::new()));
                    runner::run_transfer_job(job, &ctrl, &evt_tx);
                    worker_controls
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .retain(|_, c| !Arc::ptr_eq(c, &ctrl));
                }
            });

        Self {
            job_tx,
            evt_rx,
            controls,
            next_id: AtomicU64::new(1),
            shutdown,
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<TransferEvent> {
        &self.evt_rx
    }

    pub fn enqueue(&self, kind: TransferKind, sources: Vec<PathBuf>, target_dir: PathBuf) -> u64 {
        self.enqueue_internal(kind, sources, target_dir, HashMap::new(), None)
    }

    /// Enqueue a transfer with an RAII completion guard dropped only once the worker thread
    /// finishes or terminates cancellation of this job.
    pub fn enqueue_with_guard(
        &self,
        kind: TransferKind,
        sources: Vec<PathBuf>,
        target_dir: PathBuf,
        completion_guard: Option<Box<dyn std::any::Any + Send>>,
    ) -> u64 {
        self.enqueue_internal(kind, sources, target_dir, HashMap::new(), completion_guard)
    }

    /// Enqueue a transfer with explicit per-source [`FileIdentity`] preconditions (used by Undo/Redo
    /// Move so replaced/unrelated files are rejected cleanly instead of being moved).
    pub fn enqueue_with_identities(
        &self,
        kind: TransferKind,
        sources: Vec<PathBuf>,
        target_dir: PathBuf,
        expected_source_ids: HashMap<PathBuf, FileIdentity>,
    ) -> u64 {
        self.enqueue_internal(kind, sources, target_dir, expected_source_ids, None)
    }

    fn enqueue_internal(
        &self,
        kind: TransferKind,
        sources: Vec<PathBuf>,
        target_dir: PathBuf,
        expected_source_ids: HashMap<PathBuf, FileIdentity>,
        completion_guard: Option<Box<dyn std::any::Any + Send>>,
    ) -> u64 {
        let job_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let ctrl = Arc::new(JobControl::new());
        self.controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job_id, ctrl);
        let _ = self.job_tx.send(TransferJob {
            job_id,
            kind,
            sources,
            target_dir,
            expected_source_ids,
            _active_guard: TransferActiveGuard::enter(),
            _completion_guard: completion_guard,
        });
        job_id
    }

    #[must_use]
    pub fn is_paused(&self, job_id: u64) -> bool {
        self.controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&job_id)
            .is_some_and(|ctrl| ctrl.is_paused())
    }

    pub fn set_paused(&self, job_id: u64, paused: bool) {
        if let Some(ctrl) = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&job_id)
            .cloned()
        {
            ctrl.set_paused(paused);
        }
    }

    pub fn cancel(&self, job_id: u64) {
        if let Some(ctrl) = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&job_id)
            .cloned()
        {
            ctrl.cancel();
        }
    }

    pub fn resolve_conflict(&self, job_id: u64, decision: ConflictDecision) {
        if let Some(ctrl) = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&job_id)
            .cloned()
        {
            ctrl.resolve_conflict(decision);
        }
    }
}

impl Drop for TransferManager {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let active: Vec<Arc<JobControl>> = self
            .controls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for ctrl in active {
            ctrl.cancel();
        }
    }
}
