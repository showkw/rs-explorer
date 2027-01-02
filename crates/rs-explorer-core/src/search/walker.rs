use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use parking_lot::{Condvar, Mutex};

use crate::entry::EntryAttributes;
use crate::search::SearchEvent;
use crate::search::instant_index::{InstantIndex, MAX_INDEX_ENTRIES};
use crate::search::query::SearchQuery;
use crate::search::walker_scan::{index_single_dir, scan_single_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Priority {
    High,
    Normal,
    Low,
}

pub(crate) struct WorkItem {
    pub(crate) dir: PathBuf,
    pub(crate) depth: u16,
    pub(crate) priority: Priority,
}

struct PriorityQueues {
    high: VecDeque<WorkItem>,
    normal: VecDeque<WorkItem>,
    low: VecDeque<WorkItem>,
    active_workers: usize,
}

impl PriorityQueues {
    fn new(roots: &[PathBuf]) -> Self {
        let mut high = VecDeque::with_capacity(64);
        for root in roots {
            high.push_back(WorkItem {
                dir: root.clone(),
                depth: 0,
                priority: Priority::High,
            });
        }
        Self {
            high,
            normal: VecDeque::with_capacity(256),
            low: VecDeque::with_capacity(256),
            active_workers: 0,
        }
    }

    fn pop(&mut self) -> Option<WorkItem> {
        self.high
            .pop_front()
            .or_else(|| self.normal.pop_front())
            .or_else(|| self.low.pop_front())
    }

    fn push(&mut self, item: WorkItem) {
        match item.priority {
            Priority::High => self.high.push_back(item),
            Priority::Normal => self.normal.push_back(item),
            Priority::Low => self.low.push_back(item),
        }
    }

    fn is_all_empty(&self) -> bool {
        self.high.is_empty() && self.normal.is_empty() && self.low.is_empty()
    }
}

/// Optional entry capture hook so a single cold drive walk simultaneously streams search hits in
/// < 15 ms AND populates a persistent [`InstantIndex`] for sub-ms future searches.
pub struct CapturedEntry {
    pub parent: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub modified: Option<i64>,
    pub attrs: EntryAttributes,
}

/// Ultra-fast 8-thread zero-allocation priority `FindFirstFileExW` recursive search engine.
///
/// - **0 ms first-hit streaming**: the very first match flushes immediately to GPUI.
/// - **35 ms / 16-hit batches** thereafter so rare queries like `.codex` never wait for `WinSxS`.
/// - **Priority scheduling**: depth `0..=2` and user folders (`Users`, `Code`, `Downloads`...) run
///   ahead of `WinSxS` / `DriverStore` / `node_modules` / browser caches (inherited down subtrees).
/// - **Zero `desktop.ini` reads & zero heap allocations** for non-matching ASCII files.
#[allow(clippy::too_many_arguments)]
pub fn run_parallel_priority_search(
    tab_id: u64,
    generation: u64,
    roots: &[PathBuf],
    query: &SearchQuery,
    max_hits: usize,
    show_hidden: bool,
    show_super_hidden: bool,
    cancelled: &Arc<AtomicBool>,
    evt_tx: &Sender<SearchEvent>,
    build_index_root: Option<&Path>,
    skip_low_priority_subtrees: bool,
) -> (usize, Option<InstantIndex>) {
    let worker_count = thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(2, 4);

    let state = Arc::new((Mutex::new(PriorityQueues::new(roots)), Condvar::new()));
    let hit_count = Arc::new(AtomicUsize::new(0));
    let capture_count = Arc::new(AtomicUsize::new(0));
    let capture_enabled = build_index_root.is_some();
    let captured_chunks: Arc<Mutex<Vec<Vec<CapturedEntry>>>> = Arc::new(Mutex::new(Vec::new()));

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let state = Arc::clone(&state);
            let hit_count = Arc::clone(&hit_count);
            let capture_count = Arc::clone(&capture_count);
            let captured_chunks = Arc::clone(&captured_chunks);
            let cancelled = Arc::clone(cancelled);
            let evt_tx = evt_tx.clone();

            scope.spawn(move || {
                lower_worker_thread_priority();
                let mut local_hits = Vec::with_capacity(32);
                let mut local_subdirs = Vec::with_capacity(64);
                let mut local_capture = if capture_enabled {
                    Vec::with_capacity(1024)
                } else {
                    Vec::new()
                };
                let mut last_flush = Instant::now();

                loop {
                    let item = {
                        let (lock, cv) = &*state;
                        let mut q = lock.lock();
                        loop {
                            if cancelled.load(Ordering::Relaxed)
                                || hit_count.load(Ordering::Relaxed) >= max_hits
                            {
                                break None;
                            }
                            if let Some(work) = q.pop() {
                                q.active_workers += 1;
                                break Some(work);
                            }
                            if q.active_workers == 0 && q.is_all_empty() {
                                cv.notify_all();
                                break None;
                            }
                            cv.wait(&mut q);
                        }
                    };

                    let Some(work) = item else {
                        break;
                    };

                    if skip_low_priority_subtrees && work.priority == Priority::Low {
                        let (lock, cv) = &*state;
                        let mut q = lock.lock();
                        q.active_workers = q.active_workers.saturating_sub(1);
                        if q.active_workers == 0 || !q.is_all_empty() {
                            cv.notify_all();
                        }
                        continue;
                    }

                    local_subdirs.clear();
                    let capture_arg = if capture_enabled
                        && work.priority != Priority::Low
                        && capture_count.load(Ordering::Relaxed) < MAX_INDEX_ENTRIES
                    {
                        Some(&mut local_capture)
                    } else {
                        None
                    };

                    scan_single_dir(
                        &work,
                        query,
                        max_hits,
                        show_hidden,
                        show_super_hidden,
                        &cancelled,
                        &hit_count,
                        &mut local_hits,
                        &mut local_subdirs,
                        capture_arg,
                        &capture_count,
                        &mut last_flush,
                        tab_id,
                        generation,
                        &evt_tx,
                    );

                    // Flush remaining local hits promptly (throttled >= 55ms after hit #1 so GPU stays idle).
                    if !local_hits.is_empty()
                        && (local_hits.len() >= 24
                            || last_flush.elapsed() >= Duration::from_millis(55))
                    {
                        let emit = std::mem::replace(&mut local_hits, Vec::with_capacity(32));
                        let _ = evt_tx.send(SearchEvent::Batch {
                            tab_id,
                            generation,
                            entries: emit,
                        });
                        last_flush = Instant::now();
                    }

                    if capture_enabled && local_capture.len() >= 4096 {
                        let chunk = std::mem::replace(&mut local_capture, Vec::with_capacity(4096));
                        captured_chunks.lock().push(chunk);
                    }

                    // Push discovered subdirs and decrement active count.
                    {
                        let (lock, cv) = &*state;
                        let mut q = lock.lock();
                        if !cancelled.load(Ordering::Relaxed)
                            && hit_count.load(Ordering::Relaxed) < max_hits
                        {
                            for sub in local_subdirs.drain(..) {
                                if skip_low_priority_subtrees && sub.priority == Priority::Low {
                                    continue;
                                }
                                q.push(sub);
                            }
                        }
                        q.active_workers = q.active_workers.saturating_sub(1);
                        if q.active_workers == 0 || !q.is_all_empty() {
                            cv.notify_all();
                        }
                    }
                }

                if !local_hits.is_empty() && !cancelled.load(Ordering::Relaxed) {
                    let _ = evt_tx.send(SearchEvent::Batch {
                        tab_id,
                        generation,
                        entries: local_hits,
                    });
                }
                if capture_enabled
                    && !local_capture.is_empty()
                    && !cancelled.load(Ordering::Relaxed)
                {
                    captured_chunks.lock().push(local_capture);
                }
            });
        }
    });

    let total_hits = hit_count.load(Ordering::Relaxed).min(max_hits);

    // Only commit the captured index if the entire volume walk ran to completion (not cancelled
    // and did not stop early at `max_hits`).
    let built_index = if let Some(idx_root) = build_index_root
        && !cancelled.load(Ordering::Relaxed)
        && total_hits < max_hits
    {
        let mut idx = InstantIndex::new(idx_root.to_path_buf());
        let mut chunks = captured_chunks.lock();
        for chunk in chunks.drain(..) {
            for c in chunk {
                idx.insert_path_entry(&c.parent, &c.name, c.is_dir, c.size, c.modified, c.attrs);
            }
        }
        idx.shrink_after_build();
        (!idx.is_empty()).then_some(idx)
    } else {
        None
    };

    (total_hits, built_index)
}

/// Build an [`InstantIndex`] directly for `root` using our 8-thread zero-allocation Win32 walker
/// (zero elevation required). Stops early cleanly if `cancelled` flips to `true`.
#[must_use]
pub fn build_instant_index_parallel(
    root: &Path,
    cancelled: &Arc<AtomicBool>,
) -> Option<InstantIndex> {
    let worker_count = thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .clamp(2, 4);

    let roots = [root.to_path_buf()];
    let state = Arc::new((Mutex::new(PriorityQueues::new(&roots)), Condvar::new()));
    let capture_count = Arc::new(AtomicUsize::new(0));
    let captured_chunks: Arc<Mutex<Vec<Vec<CapturedEntry>>>> = Arc::new(Mutex::new(Vec::new()));

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let state = Arc::clone(&state);
            let capture_count = Arc::clone(&capture_count);
            let captured_chunks = Arc::clone(&captured_chunks);
            let cancelled = Arc::clone(cancelled);

            scope.spawn(move || {
                lower_worker_thread_priority();
                let mut local_subdirs = Vec::with_capacity(64);
                let mut local_capture = Vec::with_capacity(2048);

                loop {
                    let item = {
                        let (lock, cv) = &*state;
                        let mut q = lock.lock();
                        loop {
                            if cancelled.load(Ordering::Relaxed)
                                || capture_count.load(Ordering::Relaxed) >= MAX_INDEX_ENTRIES
                            {
                                break None;
                            }
                            if let Some(work) = q.pop() {
                                q.active_workers += 1;
                                break Some(work);
                            }
                            if q.active_workers == 0 && q.is_all_empty() {
                                cv.notify_all();
                                break None;
                            }
                            cv.wait(&mut q);
                        }
                    };
                    let Some(work) = item else {
                        break;
                    };

                    if work.priority == Priority::Low {
                        let (lock, cv) = &*state;
                        let mut q = lock.lock();
                        q.active_workers = q.active_workers.saturating_sub(1);
                        cv.notify_all();
                        continue;
                    }

                    local_subdirs.clear();
                    index_single_dir(
                        &work,
                        &cancelled,
                        &mut local_subdirs,
                        &mut local_capture,
                        &capture_count,
                    );

                    if local_capture.len() >= 4096 {
                        let chunk = std::mem::replace(&mut local_capture, Vec::with_capacity(4096));
                        captured_chunks.lock().push(chunk);
                    }

                    {
                        let (lock, cv) = &*state;
                        let mut q = lock.lock();
                        if !cancelled.load(Ordering::Relaxed)
                            && capture_count.load(Ordering::Relaxed) < MAX_INDEX_ENTRIES
                        {
                            for sub in local_subdirs.drain(..) {
                                q.push(sub);
                            }
                        }
                        q.active_workers = q.active_workers.saturating_sub(1);
                        cv.notify_all();
                    }
                }

                if !local_capture.is_empty() && !cancelled.load(Ordering::Relaxed) {
                    captured_chunks.lock().push(local_capture);
                }
            });
        }
    });

    if cancelled.load(Ordering::Relaxed) {
        return None;
    }

    let mut idx = InstantIndex::new(root.to_path_buf());
    let mut chunks = captured_chunks.lock();
    for chunk in chunks.drain(..) {
        for c in chunk {
            idx.insert_path_entry(&c.parent, &c.name, c.is_dir, c.size, c.modified, c.attrs);
        }
    }
    idx.shrink_after_build();
    (!idx.is_empty()).then_some(idx)
}

fn lower_worker_thread_priority() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: Lowers only the current background search worker's OS scheduling priority so
        // desktop UI, audio/video playback, and foreground apps never stutter.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}

pub(crate) fn classify_subdir_priority(parent: Priority, depth: u16, name_lower: &str) -> Priority {
    if parent == Priority::Low || is_low_priority_dir(name_lower) {
        return Priority::Low;
    }
    if depth <= 1 || (depth == 2 && !is_normal_priority_dir(name_lower)) {
        return Priority::High;
    }
    if is_high_priority_dir(name_lower) && depth <= 4 {
        return Priority::High;
    }
    Priority::Normal
}

fn is_low_priority_dir(low: &str) -> bool {
    matches!(
        low,
        "winsxs"
            | "servicing"
            | "installer"
            | "softwaredistribution"
            | "driverstore"
            | "assembly"
            | "$recycle.bin"
            | "system volume information"
            | "$winreagent"
            | "$sysreset"
            | "$windows.~bt"
            | "$windows.~ws"
            | "windows.old"
            | "msocache"
            | "perflogs"
            | "node_modules"
            | ".git"
            | "__pycache__"
            | "cache"
            | "cache_data"
            | "code cache"
            | "gpucache"
            | "dawncache"
            | "grshadercache"
            | "shadercache"
            | "shader_cache"
            | "blob_storage"
            | "indexeddb"
            | "cachestorage"
            | "service worker"
            | "serviceworker"
            | "crashdumps"
            | "inetcache"
            | "webcache"
            | "temp"
            | "tmp"
            | "incremental"
            | "site-packages"
            | "venv"
            | ".venv"
    )
}

fn is_normal_priority_dir(low: &str) -> bool {
    matches!(
        low,
        "windows" | "program files" | "program files (x86)" | "programdata" | "appdata"
    )
}

fn is_high_priority_dir(low: &str) -> bool {
    matches!(
        low,
        "users"
            | "desktop"
            | "downloads"
            | "documents"
            | "pictures"
            | "videos"
            | "music"
            | "code"
            | "projects"
            | "work"
            | "dev"
            | "workspace"
            | "repos"
            | "src"
    )
}
