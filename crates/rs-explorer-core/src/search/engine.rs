use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};

use crate::entry::{DriveKind, FileEntry};
use crate::fs_win::list_drives;
use crate::search::everything;
use crate::search::index_io::index_snapshot_path;
use crate::search::instant_index::InstantIndex;
use crate::search::query::{SearchEngineKind, SearchQuery, SearchScope};
use crate::search::walker;
use crate::search::{SearchCommand, SearchEvent};
#[cfg(windows)]
use crate::search_mft::NtfsVolumeIndex;

/// Keep resident index RAM strictly bounded: retain at most 2 active drives in RAM (LRU).
const MAX_RESIDENT_INDEX_DRIVES: usize = 2;

struct EngineState {
    #[cfg(windows)]
    mft_cache: HashMap<char, NtfsVolumeIndex>,
    #[cfg(windows)]
    mft_denied: HashSet<char>,
    instant_cache: HashMap<char, InstantIndex>,
    instant_lru: Vec<char>,
}

impl EngineState {
    fn new() -> Self {
        Self {
            #[cfg(windows)]
            mft_cache: HashMap::new(),
            #[cfg(windows)]
            mft_denied: HashSet::new(),
            instant_cache: HashMap::new(),
            instant_lru: Vec::new(),
        }
    }

    fn insert_instant(&mut self, drive: char, idx: InstantIndex) {
        self.instant_cache.insert(drive, idx);
        self.touch_instant(drive);
        while self.instant_lru.len() > MAX_RESIDENT_INDEX_DRIVES {
            let evict = self.instant_lru.remove(0);
            self.instant_cache.remove(&evict);
        }
    }

    fn touch_instant(&mut self, drive: char) {
        self.instant_lru.retain(|&d| d != drive);
        self.instant_lru.push(drive);
    }

    fn total_indexed(&self) -> usize {
        let instant: usize = self.instant_cache.values().map(InstantIndex::len).sum();
        #[cfg(windows)]
        {
            let mft: usize = self.mft_cache.values().map(NtfsVolumeIndex::len).sum();
            instant.max(mft)
        }
        #[cfg(not(windows))]
        {
            instant
        }
    }

    fn emit_status(&self, evt_tx: &Sender<SearchEvent>, indexing: bool) {
        let _ = evt_tx.send(SearchEvent::IndexStatus {
            drives_indexed: self.instant_cache.len(),
            total_entries: self.total_indexed(),
            indexing,
        });
    }
}

pub(crate) fn run_search_loop(cmd_rx: Receiver<SearchCommand>, evt_tx: Sender<SearchEvent>) {
    let mut state = EngineState::new();

    while let Ok(mut cmd) = cmd_rx.recv() {
        // Coalesce bursty keystrokes: skip superseded cancelled commands immediately.
        while let Ok(next) = cmd_rx.try_recv() {
            match (&cmd, &next) {
                (SearchCommand::Run { cancelled, .. }, _) if cancelled.load(Ordering::Relaxed) => {
                    cmd = next;
                }
                (_, SearchCommand::Shutdown) => {
                    cmd = next;
                    break;
                }
                _ => {
                    handle_command(cmd, &mut state, &evt_tx);
                    cmd = next;
                }
            }
        }
        if matches!(cmd, SearchCommand::Shutdown) {
            break;
        }
        handle_command(cmd, &mut state, &evt_tx);
    }
}

fn handle_command(cmd: SearchCommand, state: &mut EngineState, evt_tx: &Sender<SearchEvent>) {
    match cmd {
        SearchCommand::Shutdown => {}
        SearchCommand::WarmSnapshots => {
            // Load up to 2 compact previously persisted drive snapshots (~15–40 ms, 0 disk crawl).
            for drive in fixed_drive_letters() {
                if state.instant_cache.len() >= MAX_RESIDENT_INDEX_DRIVES {
                    break;
                }
                if let Some(snap) = index_snapshot_path(drive)
                    && snap.is_file()
                    && let Ok(idx) = InstantIndex::load_from_file(&snap)
                {
                    state.insert_instant(drive, idx);
                }
            }
            if !state.instant_cache.is_empty() {
                state.emit_status(evt_tx, false);
            }
        }
        SearchCommand::RebuildIndex { drives } => {
            let targets = if drives.is_empty() {
                fixed_drive_letters()
            } else {
                drives
            };
            state.emit_status(evt_tx, true);
            let never_cancel = Arc::new(AtomicBool::new(false));
            for d in targets {
                let up = d.to_ascii_uppercase();
                let root = PathBuf::from(format!(r"{up}:\"));
                if let Some(idx) = walker::build_instant_index_parallel(&root, &never_cancel) {
                    if let Some(snap) = index_snapshot_path(up) {
                        let _ = idx.save_to_file(&snap);
                    }
                    state.insert_instant(up, idx);
                    state.emit_status(evt_tx, true);
                }
            }
            state.emit_status(evt_tx, false);
        }
        SearchCommand::Run {
            tab_id,
            generation,
            root,
            scope,
            query,
            max_hits,
            show_hidden,
            show_super_hidden,
            cancelled,
        } => {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            execute_search(
                state,
                tab_id,
                generation,
                &root,
                scope,
                &query,
                max_hits,
                show_hidden,
                show_super_hidden,
                &cancelled,
                evt_tx,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_search(
    state: &mut EngineState,
    tab_id: u64,
    generation: u64,
    root: &Path,
    scope: SearchScope,
    query: &SearchQuery,
    max_hits: usize,
    show_hidden: bool,
    show_super_hidden: bool,
    cancelled: &Arc<AtomicBool>,
    evt_tx: &Sender<SearchEvent>,
) {
    let start = Instant::now();
    let (search_roots, scope_filter_path): (Vec<PathBuf>, Option<&Path>) = match scope {
        SearchScope::CurrentDir => (vec![root.to_path_buf()], Some(root)),
        SearchScope::CurrentDrive => {
            if let Some(d) = extract_drive_letter(root) {
                (vec![PathBuf::from(format!(r"{d}:\"))], None)
            } else {
                (vec![root.to_path_buf()], Some(root))
            }
        }
        SearchScope::AllDrives => {
            let roots: Vec<PathBuf> = fixed_drive_letters()
                .into_iter()
                .map(|d| PathBuf::from(format!(r"{d}:\")))
                .collect();
            if roots.is_empty() {
                (vec![root.to_path_buf()], Some(root))
            } else {
                (roots, None)
            }
        }
    };

    let is_whole_volume_scope = match scope {
        SearchScope::CurrentDrive | SearchScope::AllDrives => true,
        SearchScope::CurrentDir => is_drive_root(root),
    };

    // Tier 1: Direct NTFS `$MFT` + USN Journal (instant when volume handle is readable).
    // For specific subfolders, reuse an already-warm cached volume index (USN sync < 2 ms),
    // but NEVER block a tiny subfolder search on a cold full-volume `$MFT` build.
    #[cfg(windows)]
    if query.size_filter.is_none()
        && query.date_filter.is_none()
        && search_roots.len() == 1
        && let Some(drive) = extract_drive_letter(&search_roots[0])
        && !state.mft_denied.contains(&drive)
        && (is_whole_volume_scope || state.mft_cache.contains_key(&drive))
    {
        let ready = ensure_mft_volume(state, drive);
        if ready && let Some(index) = state.mft_cache.get(&drive) {
            let scope_arg = if is_drive_root(&search_roots[0]) {
                None
            } else {
                scope_filter_path
            };
            let hits = index.query_filtered_under(
                query,
                scope_arg,
                max_hits,
                show_hidden,
                show_super_hidden,
            );
            emit_instant_hits(
                evt_tx,
                cancelled,
                tab_id,
                generation,
                hits,
                start.elapsed().as_millis() as u64,
                SearchEngineKind::NtfsMft,
                index.len(),
            );
            return;
        }
    }

    // Tier 2: Optional zero-privilege Everything IPC (~0.01 ms no-op when not installed).
    if let Some(hits) = everything::try_query_everything(
        &search_roots,
        query,
        max_hits,
        show_hidden,
        show_super_hidden,
    ) {
        let len = hits.len();
        emit_instant_hits(
            evt_tx,
            cancelled,
            tab_id,
            generation,
            hits,
            start.elapsed().as_millis() as u64,
            SearchEngineKind::EverythingIpc,
            len,
        );
        return;
    }

    // Tier 3: Built-in pure-Rust Flat-Arena + 3-Gram `InstantIndex` (zero UAC, zero deps!).
    // Restrict disk-snapshot lookups to whole-volume scopes (`C:\`, `CurrentDrive`, `AllDrives`)
    // so searches inside a specific subfolder always see freshly created files & `Temp`/cache dirs live!
    let target_drives: Vec<char> = if is_whole_volume_scope {
        search_roots
            .iter()
            .filter_map(|p| extract_drive_letter(p))
            .collect()
    } else {
        Vec::new()
    };
    for &d in &target_drives {
        if !state.instant_cache.contains_key(&d)
            && let Some(snap) = index_snapshot_path(d)
            && snap.is_file()
            && let Ok(idx) = InstantIndex::load_from_file(&snap)
        {
            state.insert_instant(d, idx);
        }
    }
    if !target_drives.is_empty()
        && target_drives.len() == search_roots.len()
        && target_drives
            .iter()
            .all(|d| state.instant_cache.contains_key(d))
    {
        for &d in &target_drives {
            state.touch_instant(d);
        }
        let mut merged: Vec<(u32, FileEntry)> = Vec::new();
        let mut total_idx_entries = 0usize;
        for &d in &target_drives {
            if let Some(idx) = state.instant_cache.get(&d) {
                total_idx_entries += idx.len();
                let sub_scope = if scope == SearchScope::CurrentDir && !is_drive_root(root) {
                    Some(root)
                } else {
                    None
                };
                merged.extend(idx.query_ranked(
                    query,
                    sub_scope,
                    max_hits,
                    show_hidden,
                    show_super_hidden,
                ));
            }
        }
        merged.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name_lower.cmp(&b.1.name_lower))
        });
        merged.truncate(max_hits);
        let hits: Vec<FileEntry> = merged.into_iter().map(|(_, e)| e).collect();
        emit_instant_hits(
            evt_tx,
            cancelled,
            tab_id,
            generation,
            hits,
            start.elapsed().as_millis() as u64,
            SearchEngineKind::InstantIndex,
            total_idx_entries,
        );
        return;
    }

    // Tier 4: 4-Thread Below-Normal Zero-Alloc Priority BFS Walker.
    // Streams hit #1 in < 15 ms AND builds + persists `InstantIndex` on clean drive-root walks.
    let capture_drive = if search_roots.len() == 1 && is_drive_root(&search_roots[0]) {
        extract_drive_letter(&search_roots[0])
    } else {
        None
    };
    let capture_root = capture_drive.map(|d| PathBuf::from(format!(r"{d}:\")));
    if capture_drive.is_some() {
        state.emit_status(evt_tx, true);
    }

    let (total_hits, built_index) = walker::run_parallel_priority_search(
        tab_id,
        generation,
        &search_roots,
        query,
        max_hits,
        show_hidden,
        show_super_hidden,
        cancelled,
        evt_tx,
        capture_root.as_deref(),
    );

    if let (Some(drive), Some(idx)) = (capture_drive, built_index) {
        if let Some(snap) = index_snapshot_path(drive) {
            let _ = idx.save_to_file(&snap);
        }
        state.insert_instant(drive, idx);
        state.emit_status(evt_tx, false);
    } else if capture_drive.is_some() {
        state.emit_status(evt_tx, false);
    }

    if !cancelled.load(Ordering::Relaxed) {
        let _ = evt_tx.send(SearchEvent::Finished {
            tab_id,
            generation,
            total_hits,
            elapsed_ms: start.elapsed().as_millis() as u64,
            used_mft: false,
            engine: SearchEngineKind::ParallelStream,
            indexed_entries: state.total_indexed(),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_instant_hits(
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

#[cfg(windows)]
fn ensure_mft_volume(state: &mut EngineState, drive: char) -> bool {
    match state.mft_cache.get_mut(&drive) {
        Some(existing) => {
            if existing.sync_incremental(drive).is_ok() {
                return true;
            }
            match NtfsVolumeIndex::build_from_ntfs_volume(drive) {
                Ok(rebuilt) => {
                    *existing = rebuilt;
                    true
                }
                Err(err) => {
                    if err.is_access_denied() {
                        state.mft_denied.insert(drive);
                    }
                    state.mft_cache.remove(&drive);
                    false
                }
            }
        }
        None => match NtfsVolumeIndex::build_from_ntfs_volume(drive) {
            Ok(built) => {
                state.mft_cache.insert(drive, built);
                true
            }
            Err(err) => {
                if err.is_access_denied() {
                    state.mft_denied.insert(drive);
                }
                false
            }
        },
    }
}

fn extract_drive_letter(path: &Path) -> Option<char> {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        Some((b[0] as char).to_ascii_uppercase())
    } else {
        None
    }
}

fn is_drive_root(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn fixed_drive_letters() -> Vec<char> {
    list_drives()
        .into_iter()
        .filter(|d| d.drive_kind == DriveKind::Fixed)
        .filter_map(|d| d.letter.chars().next().map(|c| c.to_ascii_uppercase()))
        .collect()
}
