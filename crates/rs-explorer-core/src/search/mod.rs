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
    worker: Option<JoinHandle<()>>,
}

impl SearchEngine {
    #[must_use]
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<SearchCommand>();
        let (evt_tx, evt_rx) = unbounded::<SearchEvent>();
        let tab_cancels = Arc::new(Mutex::new(HashMap::new()));

        let worker = thread::Builder::new()
            .name("rs-explorer-search".to_string())
            .spawn(move || engine::run_search_loop(cmd_rx, evt_tx))
            .ok();

        let _ = cmd_tx.send(SearchCommand::WarmSnapshots);

        Self {
            cmd_tx,
            evt_rx,
            tab_cancels,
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
        let _ = self.cmd_tx.send(SearchCommand::RebuildIndex { drives });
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
        for cancel in self.tab_cancels.lock().values() {
            cancel.store(true, Ordering::Relaxed);
        }
        let _ = self.cmd_tx.send(SearchCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
