use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};

use crate::entry::FileEntry;
#[cfg(windows)]
use crate::search::MftDriveSlot;
use crate::search::everything;
use crate::search::index_io::index_snapshot_path;
use crate::search::instant_index::InstantIndex;
use crate::search::query::{SearchEngineKind, SearchQuery, SearchScope};
use crate::search::walker;
use crate::search::{
    MAX_RESIDENT_INDEX_DRIVES, MAX_RESIDENT_TOTAL_ENTRIES, SearchCommand, SearchEvent,
    emit_instant_hits, extract_drive_letter, fixed_drive_letters, is_drive_root,
    shared_engine_state,
};
#[cfg(windows)]
use crate::search_mft::NtfsVolumeIndex;

pub(crate) fn run_search_loop(
    cmd_rx: Receiver<SearchCommand>,
    evt_tx: Sender<SearchEvent>,
    latest_rebuild_op: Arc<AtomicU64>,
) {
    while let Ok(mut cmd) = cmd_rx.recv() {
        // Coalesce bursty keystrokes: skip superseded cancelled commands immediately.
        while let Ok(next) = cmd_rx.try_recv() {
            match (&cmd, &next) {
                (SearchCommand::Run { cancelled, .. }, _) if cancelled.load(Ordering::Relaxed) => {
                    cmd = next;
                }
                (SearchCommand::WarmSnapshots, SearchCommand::Run { .. }) => {
                    // Prioritize live user searches ahead of background snapshot warming.
                    handle_command(next, &cmd_rx, &evt_tx, &latest_rebuild_op);
                }
                (_, SearchCommand::Shutdown) => {
                    cmd = next;
                    break;
                }
                _ => {
                    handle_command(cmd, &cmd_rx, &evt_tx, &latest_rebuild_op);
                    cmd = next;
                }
            }
        }
        if matches!(cmd, SearchCommand::Shutdown) {
            break;
        }
        handle_command(cmd, &cmd_rx, &evt_tx, &latest_rebuild_op);
    }
}

fn handle_command(
    cmd: SearchCommand,
    cmd_rx: &Receiver<SearchCommand>,
    evt_tx: &Sender<SearchEvent>,
    latest_rebuild_op: &AtomicU64,
) {
    match cmd {
        SearchCommand::Shutdown => {}
        SearchCommand::WarmSnapshots => {
            // Load compact previously persisted drive snapshots (~15–40 ms/drive, 0 disk crawl)
            // outside the shared lock so secondary windows reuse already-warm RAM indexes in 0 ms!
            // Yield immediately if a live search or shutdown command arrives on `cmd_rx`.
            let to_load: Vec<char> = {
                let st = shared_engine_state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let mut missing = Vec::new();
                for drive in fixed_drive_letters() {
                    if st.instant_cache.len() + missing.len() >= MAX_RESIDENT_INDEX_DRIVES
                        || st.total_instant_entries() >= MAX_RESIDENT_TOTAL_ENTRIES
                    {
                        break;
                    }
                    if !st.instant_cache.contains_key(&drive) {
                        missing.push(drive);
                    }
                }
                missing
            };
            for drive in to_load {
                if !cmd_rx.is_empty() {
                    break;
                }
                if let Some(snap) = index_snapshot_path(drive)
                    && snap.is_file()
                    && let Ok(idx) = InstantIndex::load_from_file(&snap)
                {
                    let mut st = shared_engine_state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if st.total_instant_entries() < MAX_RESIDENT_TOTAL_ENTRIES
                        || st.instant_cache.is_empty()
                    {
                        st.insert_instant(drive, idx);
                    }
                }
            }
            let st = shared_engine_state()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if !st.instant_cache.is_empty() {
                st.emit_status(evt_tx, false, false);
            }
        }
        SearchCommand::RebuildIndex {
            drives,
            op_id,
            cancelled,
        } => {
            // If cancelled BEFORE dequeueing, still clear `indexing_in_progress` when no newer
            // rebuild superseded us so the UI never sticks in `indexing_in_progress = true`.
            if cancelled.load(Ordering::Relaxed) {
                if latest_rebuild_op.load(Ordering::Acquire) == op_id {
                    shared_engine_state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .emit_status(evt_tx, false, false);
                }
                return;
            }
            let targets = if drives.is_empty() {
                fixed_drive_letters()
            } else {
                drives
            };
            shared_engine_state()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .emit_status(evt_tx, true, false);
            for d in targets {
                if cancelled.load(Ordering::Relaxed) {
                    break;
                }
                let up = d.to_ascii_uppercase();
                let root = PathBuf::from(format!(r"{up}:\"));
                if let Some(idx) = walker::build_instant_index_parallel(&root, &cancelled) {
                    if let Some(snap) = index_snapshot_path(up) {
                        let _ = idx.save_to_file(&snap);
                    }
                    let mut st = shared_engine_state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    st.insert_instant(up, idx);
                    if !cancelled.load(Ordering::Relaxed) {
                        st.emit_status(evt_tx, true, false);
                    }
                }
            }
            // Only emit final status if we were NOT superseded by a newer queued `RebuildIndex`.
            if latest_rebuild_op.load(Ordering::Acquire) == op_id {
                let completed = !cancelled.load(Ordering::Relaxed);
                shared_engine_state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .emit_status(evt_tx, false, completed);
            }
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
    // Bypass when `query.needs_full_path()` is true (`match_path`, `path:`, `in:`, negated path)
    // because MFT fast-path matches filenames only.
    #[cfg(windows)]
    if query.size_filter.is_none()
        && query.date_filter.is_none()
        && !query.needs_full_path()
        && search_roots.len() == 1
        && let Some(drive) = extract_drive_letter(&search_roots[0])
        && let Some(slot_lock) = acquire_mft_slot_unlocked(drive, is_whole_volume_scope, cancelled)
    {
        if cancelled.load(Ordering::Relaxed) {
            return;
        }
        let scope_arg = if is_drive_root(&search_roots[0]) {
            None
        } else {
            scope_filter_path
        };
        let result = {
            let slot = slot_lock.lock().unwrap_or_else(|e| e.into_inner());
            slot.index.as_ref().map(|index| {
                (
                    index.query_filtered_under(
                        query,
                        scope_arg,
                        max_hits,
                        show_hidden,
                        show_super_hidden,
                    ),
                    index.len(),
                )
            })
        };
        if let Some((hits, idx_len)) = result {
            emit_instant_hits(
                evt_tx,
                cancelled,
                tab_id,
                generation,
                hits,
                start.elapsed().as_millis() as u64,
                SearchEngineKind::NtfsMft,
                idx_len,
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

    // Tier 3 + Tier 4 Per-Drive Hybrid Execution for whole-volume scopes (`CurrentDrive`, `AllDrives`):
    // - When `!query.needs_full_path()`, serve warm RAM/disk drives via lean 3-Gram `InstantIndex`
    //   (< 5-25 ms) and only walk cold drives (skipping junk caches & persisting `drive_<X>_v2.bin`).
    // - When `query.needs_full_path()` is true (`match_path`, `path:`, `in:`, negated path), bypass
    //   the lean snapshot and run live Tier 4 full-tree walking so deep subtrees are never missed.
    if is_whole_volume_scope && !query.needs_full_path() {
        let target_drives: Vec<char> = search_roots
            .iter()
            .filter_map(|p| extract_drive_letter(p))
            .collect();
        if !target_drives.is_empty() && target_drives.len() == search_roots.len() {
            let mut indexed_merged: Vec<(u32, FileEntry)> = Vec::new();
            let mut total_idx_entries = 0usize;
            let mut uncached_drives: Vec<char> = Vec::new();
            let mut cold_drives: Vec<char> = Vec::new();

            // Phase A: Query all drives already resident in shared RAM (< 5 ms total).
            {
                let mut st = shared_engine_state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                for &d in &target_drives {
                    if cancelled.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Some(idx) = st.instant_cache.get(&d) {
                        total_idx_entries += idx.len();
                        indexed_merged.extend(idx.query_ranked(
                            query,
                            None,
                            max_hits,
                            show_hidden,
                            show_super_hidden,
                        ));
                        st.touch_instant(d);
                    } else {
                        uncached_drives.push(d);
                    }
                }
            }

            // Phase B: Load any persisted disk snapshots OUTSIDE the shared lock.
            for d in uncached_drives {
                if cancelled.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(snap) = index_snapshot_path(d)
                    && snap.is_file()
                    && let Ok(idx) = InstantIndex::load_from_file(&snap)
                {
                    total_idx_entries += idx.len();
                    indexed_merged.extend(idx.query_ranked(
                        query,
                        None,
                        max_hits,
                        show_hidden,
                        show_super_hidden,
                    ));
                    shared_engine_state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert_instant(d, idx);
                } else {
                    cold_drives.push(d);
                }
            }

            indexed_merged.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.name_lower.cmp(&b.1.name_lower))
            });
            indexed_merged.truncate(max_hits);
            let instant_hits: Vec<FileEntry> = indexed_merged.into_iter().map(|(_, e)| e).collect();

            if cold_drives.is_empty() {
                emit_instant_hits(
                    evt_tx,
                    cancelled,
                    tab_id,
                    generation,
                    instant_hits,
                    start.elapsed().as_millis() as u64,
                    SearchEngineKind::InstantIndex,
                    total_idx_entries,
                );
                return;
            }

            // Hybrid path: flush warm-drive hits immediately (< 20 ms), then stream + index cold drives.
            let mut total_hits = instant_hits.len();
            if !instant_hits.is_empty() && !cancelled.load(Ordering::Relaxed) {
                let _ = evt_tx.send(SearchEvent::Batch {
                    tab_id,
                    generation,
                    entries: instant_hits,
                });
            }

            if !cancelled.load(Ordering::Relaxed) {
                shared_engine_state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .emit_status(evt_tx, true, false);
            }
            for drive in cold_drives {
                if cancelled.load(Ordering::Relaxed) || total_hits >= max_hits {
                    break;
                }
                let drive_root = PathBuf::from(format!(r"{drive}:\"));
                let remaining = max_hits.saturating_sub(total_hits);
                let (drive_hits, built_index) = walker::run_parallel_priority_search(
                    tab_id,
                    generation,
                    std::slice::from_ref(&drive_root),
                    query,
                    remaining,
                    show_hidden,
                    show_super_hidden,
                    cancelled,
                    evt_tx,
                    Some(drive_root.as_path()),
                    true,
                );
                total_hits = total_hits.saturating_add(drive_hits).min(max_hits);
                if let Some(idx) = built_index {
                    if let Some(snap) = index_snapshot_path(drive) {
                        let _ = idx.save_to_file(&snap);
                    }
                    let mut st = shared_engine_state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    st.insert_instant(drive, idx);
                    if !cancelled.load(Ordering::Relaxed) {
                        st.emit_status(evt_tx, true, false);
                    }
                }
            }
            let total_indexed = {
                let st = shared_engine_state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let completed = !cancelled.load(Ordering::Relaxed);
                st.emit_status(evt_tx, false, completed);
                st.total_indexed()
            };

            if !cancelled.load(Ordering::Relaxed) {
                let _ = evt_tx.send(SearchEvent::Finished {
                    tab_id,
                    generation,
                    total_hits,
                    elapsed_ms: start.elapsed().as_millis() as u64,
                    used_mft: false,
                    engine: SearchEngineKind::ParallelStream,
                    indexed_entries: total_indexed,
                });
            }
            return;
        }
    }

    // Tier 4 (Subfolder `CurrentDir` scope): Live parallel walk without skipping subfolders so
    // searching inside `Temp` or `node_modules` directly sees 100% of files live.
    let (total_hits, _) = walker::run_parallel_priority_search(
        tab_id,
        generation,
        &search_roots,
        query,
        max_hits,
        show_hidden,
        show_super_hidden,
        cancelled,
        evt_tx,
        None,
        false,
    );

    if !cancelled.load(Ordering::Relaxed) {
        let total_indexed = shared_engine_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .total_indexed();
        let _ = evt_tx.send(SearchEvent::Finished {
            tab_id,
            generation,
            total_hits,
            elapsed_ms: start.elapsed().as_millis() as u64,
            used_mft: false,
            engine: SearchEngineKind::ParallelStream,
            indexed_entries: total_indexed,
        });
    }
}

/// Acquire or build a per-drive NTFS `$MFT` slot STRICTLY OUTSIDE `shared_engine_state()`:
/// - Different drives never block each other.
/// - Two windows cold-building the SAME drive share ONE per-drive `MftDriveSlot` mutex so cold
///   MFT builds are coalesced instead of duplicating RAM/I/O.
#[cfg(windows)]
fn acquire_mft_slot_unlocked(
    drive: char,
    allow_cold_build: bool,
    cancelled: &AtomicBool,
) -> Option<Arc<Mutex<MftDriveSlot>>> {
    let slot_arc = shared_engine_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mft_slot(drive);

    if cancelled.load(Ordering::Relaxed) {
        return None;
    }

    let mut slot = slot_arc.lock().unwrap_or_else(|e| e.into_inner());
    if slot.denied || cancelled.load(Ordering::Relaxed) {
        return None;
    }
    if let Some(ref mut existing) = slot.index {
        if existing.sync_incremental(drive).is_ok() {
            drop(slot);
            return Some(slot_arc);
        }
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        match NtfsVolumeIndex::build_from_ntfs_volume(drive) {
            Ok(rebuilt) => {
                *existing = rebuilt;
                drop(slot);
                return Some(slot_arc);
            }
            Err(err) => {
                if err.is_access_denied() {
                    slot.denied = true;
                }
                slot.index = None;
                return None;
            }
        }
    }
    if !allow_cold_build {
        return None;
    }
    match NtfsVolumeIndex::build_from_ntfs_volume(drive) {
        Ok(built) => {
            slot.index = Some(built);
            drop(slot);
            Some(slot_arc)
        }
        Err(err) => {
            if err.is_access_denied() {
                slot.denied = true;
            }
            None
        }
    }
}
