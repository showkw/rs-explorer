mod engine;
pub mod everything;
mod index_io;
pub mod instant_index;
pub mod query;
mod query_match;
pub mod walker;
mod walker_scan;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;

use crate::entry::FileEntry;
use crate::loader::next_request_id;
pub use crate::search::everything::{MAX_EVERYTHING_COPYDATA_BYTES, is_valid_everything_copydata};
pub use crate::search::index_io::{
    cached_index_dir, index_snapshot_path, load_index_from_file, preferred_index_dir,
    save_index_to_file,
};
pub use crate::search::instant_index::InstantIndex;
pub use crate::search::query::{
    DateFilter, EntryTypeFilter, SearchEngineKind, SearchOptions, SearchQuery, SearchScope,
    SizeFilter,
};
pub use crate::search_mft::{MftNode, NtfsVolumeIndex};

/// Asynchronous results streamed by [`SearchEngine`] during instant-index / MFT / parallel searches.
#[derive(Debug)]
pub enum SearchEvent {
    Batch {
        tab_id: u64,
        generation: u64,
        entries: Vec<FileEntry>,
    },
    Finished {
        tab_id: u64,
        generation: u64,
        total_hits: usize,
        elapsed_ms: u64,
        used_mft: bool,
        engine: SearchEngineKind,
        indexed_entries: usize,
    },
    IndexStatus {
        drives_indexed: usize,
        total_entries: usize,
        indexing: bool,
        completed: bool,
    },
}

pub(crate) enum SearchCommand {
    Run {
        tab_id: u64,
        generation: u64,
        root: PathBuf,
        scope: SearchScope,
        query: Box<SearchQuery>,
        max_hits: usize,
        show_hidden: bool,
        show_super_hidden: bool,
        cancelled: Arc<AtomicBool>,
    },
    RebuildIndex {
        drives: Vec<char>,
        op_id: u64,
        cancelled: Arc<AtomicBool>,
    },
    WarmSnapshots,
    Shutdown,
}

/// Multi-engine non-blocking search coordinator (zero UAC & zero external dependencies required):
/// 1. Direct NTFS `$MFT` + USN Journal (when volume readable / elevated)
/// 2. Optional Everything Service IPC (zero UAC when Everything is running)
/// 3. Built-in pure-Rust Flat-Arena + 3-Gram [`InstantIndex`] (~8-14 MB RAM, ~4-7 MB disk!)
/// 4. 2-4 thread below-normal zero-alloc Priority BFS walker (0 ms hit #1 flush + auto-populates L3!)
pub struct SearchEngine {
    cmd_tx: Sender<SearchCommand>,
    evt_rx: Receiver<SearchEvent>,
    tab_cancels: Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>,
    rebuild_cancel: Arc<Mutex<Arc<AtomicBool>>>,
    latest_rebuild_op: Arc<std::sync::atomic::AtomicU64>,
    worker: Option<JoinHandle<()>>,
}

impl SearchEngine {
    #[must_use]
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<SearchCommand>();
        let (evt_tx, evt_rx) = unbounded::<SearchEvent>();
        let tab_cancels = Arc::new(Mutex::new(HashMap::new()));
        let rebuild_cancel = Arc::new(Mutex::new(Arc::new(AtomicBool::new(false))));
        let latest_rebuild_op = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let loop_latest_op = Arc::clone(&latest_rebuild_op);

        let worker = thread::Builder::new()
            .name("rs-explorer-search".to_string())
            .spawn(move || engine::run_search_loop(cmd_rx, evt_tx, loop_latest_op))
            .ok();

        let _ = cmd_tx.send(SearchCommand::WarmSnapshots);

        Self {
            cmd_tx,
            evt_rx,
            tab_cancels,
            rebuild_cancel,
            latest_rebuild_op,
            worker,
        }
    }

    /// Start a recursive search under `root` for `tab_id` using default visibility & scope.
    #[must_use]
    pub fn start_search(
        &self,
        tab_id: u64,
        root: PathBuf,
        raw_query: &str,
        max_hits: usize,
    ) -> u64 {
        self.start_search_with_visibility(tab_id, root, raw_query, max_hits, true, false)
    }

    /// Start a search respecting Explorer's `show_hidden` and `show_super_hidden` rules.
    #[must_use]
    pub fn start_search_with_visibility(
        &self,
        tab_id: u64,
        root: PathBuf,
        raw_query: &str,
        max_hits: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> u64 {
        self.start_advanced_search(
            tab_id,
            root,
            SearchScope::CurrentDir,
            raw_query,
            SearchOptions::default(),
            max_hits,
            show_hidden,
            show_super_hidden,
        )
    }

    /// Start an Everything + Flow Launcher search with full scope & option controls.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn start_advanced_search(
        &self,
        tab_id: u64,
        root: PathBuf,
        scope: SearchScope,
        raw_query: &str,
        options: SearchOptions,
        max_hits: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> u64 {
        let gen_id = next_request_id();
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut map = self.tab_cancels.lock();
            if let Some(prev) = map.insert(tab_id, Arc::clone(&cancel)) {
                prev.store(true, Ordering::Relaxed);
            }
        }
        let query = SearchQuery::parse_with_options(raw_query, options);
        if !query.is_empty() {
            let _ = self.cmd_tx.send(SearchCommand::Run {
                tab_id,
                generation: gen_id,
                root,
                scope,
                query: Box::new(query),
                max_hits,
                show_hidden,
                show_super_hidden,
                cancelled: cancel,
            });
        }
        gen_id
    }

    /// Rebuild persisted 3-gram indexes for the given drive letters (or active drives when empty).
    pub fn rebuild_index_for_drives(&self, drives: Vec<char>) {
        let op_id = self
            .latest_rebuild_op
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let next_cancel = Arc::new(AtomicBool::new(false));
        {
            let mut slot = self.rebuild_cancel.lock();
            slot.store(true, Ordering::Relaxed);
            *slot = Arc::clone(&next_cancel);
        }
        let _ = self.cmd_tx.send(SearchCommand::RebuildIndex {
            drives,
            op_id,
            cancelled: next_cancel,
        });
    }

    /// Cancel any in-flight manual `RebuildIndex` run cleanly.
    pub fn cancel_rebuild(&self) {
        self.rebuild_cancel.lock().store(true, Ordering::Relaxed);
    }

    /// Cancel any in-flight search belonging to `tab_id` within < 1 ms across all worker threads.
    pub fn cancel_tab(&self, tab_id: u64) {
        let mut map = self.tab_cancels.lock();
        if let Some(prev) = map.remove(&tab_id) {
            prev.store(true, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<SearchEvent> {
        &self.evt_rx
    }
}

impl Drop for SearchEngine {
    fn drop(&mut self) {
        self.rebuild_cancel.lock().store(true, Ordering::Relaxed);
        for cancel in self.tab_cancels.lock().values() {
            cancel.store(true, Ordering::Relaxed);
        }
        let _ = self.cmd_tx.send(SearchCommand::Shutdown);
        // Never synchronously `join()` on the GPUI UI thread: closing one window must NEVER
        // stall sibling windows in this process while a background MFT/snapshot syscall finishes.
        let _ = self.worker.take();
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_instant_hits(
    evt_tx: &Sender<SearchEvent>,
    cancelled: &AtomicBool,
    tab_id: u64,
    generation: u64,
    hits: Vec<FileEntry>,
    elapsed_ms: u64,
    engine: SearchEngineKind,
    indexed_entries: usize,
) {
    if cancelled.load(Ordering::Relaxed) {
        return;
    }
    let total_hits = hits.len();
    if !hits.is_empty() {
        let _ = evt_tx.send(SearchEvent::Batch {
            tab_id,
            generation,
            entries: hits,
        });
    }
    let _ = evt_tx.send(SearchEvent::Finished {
        tab_id,
        generation,
        total_hits,
        elapsed_ms,
        used_mft: engine.is_indexed(),
        engine,
        indexed_entries,
    });
}

pub(crate) fn extract_drive_letter(path: &std::path::Path) -> Option<char> {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        Some((b[0] as char).to_ascii_uppercase())
    } else {
        None
    }
}

pub(crate) fn is_drive_root(path: &std::path::Path) -> bool {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

pub(crate) const MAX_RESIDENT_INDEX_DRIVES: usize = 8;
pub(crate) const MAX_RESIDENT_TOTAL_ENTRIES: usize = 600_000;

#[cfg(windows)]
#[derive(Default)]
pub(crate) struct MftDriveSlot {
    pub(crate) index: Option<NtfsVolumeIndex>,
    pub(crate) denied: bool,
}

pub(crate) struct EngineState {
    #[cfg(windows)]
    pub(crate) mft_slots: HashMap<char, Arc<std::sync::Mutex<MftDriveSlot>>>,
    pub(crate) instant_cache: HashMap<char, InstantIndex>,
    pub(crate) instant_lru: Vec<char>,
}

impl EngineState {
    fn new() -> Self {
        Self {
            #[cfg(windows)]
            mft_slots: HashMap::new(),
            instant_cache: HashMap::new(),
            instant_lru: Vec::new(),
        }
    }

    #[cfg(windows)]
    pub(crate) fn mft_slot(&mut self, drive: char) -> Arc<std::sync::Mutex<MftDriveSlot>> {
        Arc::clone(
            self.mft_slots
                .entry(drive)
                .or_insert_with(|| Arc::new(std::sync::Mutex::new(MftDriveSlot::default()))),
        )
    }

    pub(crate) fn insert_instant(&mut self, drive: char, idx: InstantIndex) {
        self.instant_cache.insert(drive, idx);
        self.touch_instant(drive);
        while self.instant_lru.len() > MAX_RESIDENT_INDEX_DRIVES
            || (self.instant_lru.len() > 1
                && self.total_instant_entries() > MAX_RESIDENT_TOTAL_ENTRIES)
        {
            let evict = self.instant_lru.remove(0);
            self.instant_cache.remove(&evict);
        }
    }

    pub(crate) fn total_instant_entries(&self) -> usize {
        self.instant_cache.values().map(InstantIndex::len).sum()
    }

    pub(crate) fn touch_instant(&mut self, drive: char) {
        self.instant_lru.retain(|&d| d != drive);
        self.instant_lru.push(drive);
    }

    pub(crate) fn total_indexed(&self) -> usize {
        let instant: usize = self.instant_cache.values().map(InstantIndex::len).sum();
        #[cfg(windows)]
        {
            let mft: usize = self
                .mft_slots
                .values()
                .filter_map(|v| {
                    v.try_lock()
                        .ok()
                        .and_then(|g| g.index.as_ref().map(NtfsVolumeIndex::len))
                })
                .sum();
            instant.max(mft)
        }
        #[cfg(not(windows))]
        {
            instant
        }
    }

    pub(crate) fn emit_status(
        &self,
        evt_tx: &Sender<SearchEvent>,
        indexing: bool,
        completed: bool,
    ) {
        let _ = evt_tx.send(SearchEvent::IndexStatus {
            drives_indexed: self.instant_cache.len(),
            total_entries: self.total_indexed(),
            indexing,
            completed,
        });
    }
}

/// Process-wide shared resident index state so multiple windows inside one `rs-explorer.exe`
/// process share warm RAM 3-Gram / `$MFT` indexes with zero duplicate memory.
/// Locked ONLY for fast in-memory queries/inserts — NEVER held across disk I/O or volume crawls.
pub(crate) fn shared_engine_state() -> &'static std::sync::Mutex<EngineState> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<EngineState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(EngineState::new()))
}

pub(crate) fn fixed_drive_letters() -> Vec<char> {
    crate::fs_win::list_drives()
        .into_iter()
        .filter(|d| d.drive_kind == crate::entry::DriveKind::Fixed)
        .filter_map(|d| d.letter.chars().next().map(|c| c.to_ascii_uppercase()))
        .collect()
}
