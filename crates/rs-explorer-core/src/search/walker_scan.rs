use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;

use crate::entry::{EntryAttributes, FileEntry, FileKind};
use crate::search::SearchEvent;
use crate::search::instant_index::MAX_INDEX_ENTRIES;
use crate::search::query::SearchQuery;
use crate::search::walker::{CapturedEntry, WorkItem, classify_subdir_priority};

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn scan_single_dir(
    work: &WorkItem,
    query: &SearchQuery,
    max_hits: usize,
    show_hidden: bool,
    show_super_hidden: bool,
    cancelled: &AtomicBool,
    hit_count: &AtomicUsize,
    local_hits: &mut Vec<FileEntry>,
    local_subdirs: &mut Vec<WorkItem>,
    mut capture: Option<&mut Vec<CapturedEntry>>,
    capture_count: &AtomicUsize,
    last_flush: &mut Instant,
    tab_id: u64,
    generation: u64,
    evt_tx: &Sender<SearchEvent>,
) {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH, FindClose,
        FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
    };
    use windows::core::PCWSTR;

    use crate::fs_win::{build_win32_wildcard, filetime_to_unix_secs};

    struct FindGuard(HANDLE);
    impl Drop for FindGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Valid search handle closed once on drop.
                let _ = unsafe { FindClose(self.0) };
            }
        }
    }

    let pattern = build_win32_wildcard(&work.dir);
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated UTF-16 and `find_data` is writable stack storage.
    let Ok(handle) = (unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&mut find_data as *mut WIN32_FIND_DATAW).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }) else {
        return;
    };
    let _guard = FindGuard(handle);

    let needs_path = query.needs_full_path();
    let dir_prefix = needs_path.then(|| {
        let mut s = work.dir.to_string_lossy().into_owned();
        if !s.ends_with('\\') {
            s.push('\\');
        }
        s
    });
    let dir_prefix_low = dir_prefix.as_ref().map(|s| s.to_lowercase());
    let mut ascii_orig = [0u8; 260];
    let mut ascii_low = [0u8; 260];

    loop {
        if cancelled.load(Ordering::Relaxed) || hit_count.load(Ordering::Relaxed) >= max_hits {
            return;
        }

        let raw_name = &find_data.cFileName;
        let name_len = raw_name
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(raw_name.len());
        let is_dot = name_len == 0
            || (name_len == 1 && raw_name[0] == u16::from(b'.'))
            || (name_len == 2 && raw_name[0] == u16::from(b'.') && raw_name[1] == u16::from(b'.'));

        if !is_dot {
            let raw_attr = find_data.dwFileAttributes;
            let is_dir = (raw_attr & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
            let is_hidden = (raw_attr & FILE_ATTRIBUTE_HIDDEN.0) != 0;
            let is_system = (raw_attr & FILE_ATTRIBUTE_SYSTEM.0) != 0;
            let is_readonly = (raw_attr & FILE_ATTRIBUTE_READONLY.0) != 0;
            let is_reparse = (raw_attr & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;

            let visible =
                (show_hidden || !is_hidden) && (show_super_hidden || !(is_hidden && is_system));
            let want_capture = capture.is_some();

            if visible || want_capture {
                let slice_u16 = &raw_name[..name_len];
                let all_ascii = name_len <= ascii_orig.len() && slice_u16.iter().all(|&c| c < 0x80);
                let (owned_orig, owned_low);
                let (name_orig_str, name_low_str): (&str, &str) = if all_ascii {
                    for (i, &c) in slice_u16.iter().enumerate() {
                        let b = c as u8;
                        ascii_orig[i] = b;
                        ascii_low[i] = b.to_ascii_lowercase();
                    }
                    // SAFETY: Verified every byte is strictly `< 0x80` (valid ASCII & UTF-8).
                    unsafe {
                        (
                            std::str::from_utf8_unchecked(&ascii_orig[..name_len]),
                            std::str::from_utf8_unchecked(&ascii_low[..name_len]),
                        )
                    }
                } else {
                    owned_orig = String::from_utf16_lossy(slice_u16);
                    owned_low = owned_orig.to_lowercase();
                    (owned_orig.as_str(), owned_low.as_str())
                };

                let size = if is_dir {
                    None
                } else {
                    Some(
                        (u64::from(find_data.nFileSizeHigh) << 32)
                            | u64::from(find_data.nFileSizeLow),
                    )
                };
                let modified = filetime_to_unix_secs(
                    find_data.ftLastWriteTime.dwHighDateTime,
                    find_data.ftLastWriteTime.dwLowDateTime,
                );
                let created = filetime_to_unix_secs(
                    find_data.ftCreationTime.dwHighDateTime,
                    find_data.ftCreationTime.dwLowDateTime,
                );
                let attrs = EntryAttributes {
                    hidden: is_hidden,
                    system: is_system,
                    readonly: is_readonly,
                    reparse_point: is_reparse,
                    cloud_state: crate::entry::parse_cloud_sync_state(find_data.dwFileAttributes),
                };

                if let Some(ref mut cap) = capture
                    && capture_count.fetch_add(1, Ordering::Relaxed) < MAX_INDEX_ENTRIES
                {
                    cap.push(CapturedEntry {
                        parent: work.dir.clone(),
                        name: name_orig_str.to_string(),
                        is_dir,
                        size,
                        modified,
                        attrs,
                    });
                }

                if visible && is_dir && !is_reparse {
                    let prio = classify_subdir_priority(
                        work.priority,
                        work.depth.saturating_add(1),
                        name_low_str,
                    );
                    local_subdirs.push(WorkItem {
                        dir: work.dir.join(name_orig_str),
                        depth: work.depth.saturating_add(1),
                        priority: prio,
                    });
                }

                if visible {
                    let full_orig = dir_prefix.as_ref().map(|p| format!("{p}{name_orig_str}"));
                    let full_low = dir_prefix_low
                        .as_ref()
                        .map(|p| format!("{p}{name_low_str}"));
                    if query
                        .score_candidate(
                            name_orig_str,
                            name_low_str,
                            None,
                            full_orig.as_deref(),
                            full_low.as_deref(),
                            is_dir,
                            size,
                            modified,
                        )
                        .is_some()
                    {
                        let prev = hit_count.fetch_add(1, Ordering::Relaxed);
                        if prev >= max_hits {
                            return;
                        }
                        let kind = match (is_dir, is_reparse) {
                            (true, true) => FileKind::SymlinkDir,
                            (true, false) => FileKind::Directory,
                            (false, true) => FileKind::SymlinkFile,
                            (false, false) => FileKind::File,
                        };
                        local_hits.push(
                            FileEntry::new(
                                name_orig_str.to_string(),
                                work.dir.join(name_orig_str),
                                kind,
                                size,
                                modified,
                                attrs,
                            )
                            .with_created(created),
                        );
                        // 0 ms first-hit flush! Throttled >= 55 ms thereafter so GPU stays idle.
                        if prev == 0
                            || local_hits.len() >= 24
                            || last_flush.elapsed() >= Duration::from_millis(55)
                        {
                            let emit = std::mem::replace(local_hits, Vec::with_capacity(32));
                            let _ = evt_tx.send(SearchEvent::Batch {
                                tab_id,
                                generation,
                                entries: emit,
                            });
                            *last_flush = Instant::now();
                        }
                    }
                }
            }
        }

        // SAFETY: `handle` is live under `_guard` and `find_data` is valid mutable storage.
        if unsafe { FindNextFileW(handle, &mut find_data) }.is_err() {
            break;
        }
    }
}

#[cfg(windows)]
pub(crate) fn index_single_dir(
    work: &WorkItem,
    cancelled: &AtomicBool,
    local_subdirs: &mut Vec<WorkItem>,
    local_capture: &mut Vec<CapturedEntry>,
    capture_count: &AtomicUsize,
) {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH, FindClose,
        FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
    };
    use windows::core::PCWSTR;

    use crate::fs_win::{build_win32_wildcard, filetime_to_unix_secs, utf16_nul_to_string};

    struct FindGuard(HANDLE);
    impl Drop for FindGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Valid search handle closed once on drop.
                let _ = unsafe { FindClose(self.0) };
            }
        }
    }

    let pattern = build_win32_wildcard(&work.dir);
    let mut find_data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated UTF-16 and `find_data` is writable stack storage.
    let Ok(handle) = (unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&mut find_data as *mut WIN32_FIND_DATAW).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }) else {
        return;
    };
    let _guard = FindGuard(handle);

    loop {
        if cancelled.load(Ordering::Relaxed)
            || capture_count.load(Ordering::Relaxed) >= MAX_INDEX_ENTRIES
        {
            return;
        }
        let name = utf16_nul_to_string(&find_data.cFileName);
        if name != "." && name != ".." && !name.is_empty() {
            let raw_attr = find_data.dwFileAttributes;
            let is_dir = (raw_attr & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
            let is_reparse = (raw_attr & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            let attrs = EntryAttributes {
                hidden: (raw_attr & FILE_ATTRIBUTE_HIDDEN.0) != 0,
                system: (raw_attr & FILE_ATTRIBUTE_SYSTEM.0) != 0,
                readonly: (raw_attr & FILE_ATTRIBUTE_READONLY.0) != 0,
                reparse_point: is_reparse,
                cloud_state: crate::entry::parse_cloud_sync_state(raw_attr),
            };
            let size = if is_dir {
                None
            } else {
                Some((u64::from(find_data.nFileSizeHigh) << 32) | u64::from(find_data.nFileSizeLow))
            };
            let modified = filetime_to_unix_secs(
                find_data.ftLastWriteTime.dwHighDateTime,
                find_data.ftLastWriteTime.dwLowDateTime,
            );
            if is_dir && !is_reparse {
                let low = name.to_lowercase();
                let prio =
                    classify_subdir_priority(work.priority, work.depth.saturating_add(1), &low);
                local_subdirs.push(WorkItem {
                    dir: work.dir.join(&name),
                    depth: work.depth.saturating_add(1),
                    priority: prio,
                });
            }
            if capture_count.fetch_add(1, Ordering::Relaxed) < MAX_INDEX_ENTRIES {
                local_capture.push(CapturedEntry {
                    parent: work.dir.clone(),
                    name,
                    is_dir,
                    size,
                    modified,
                    attrs,
                });
            }
        }
        // SAFETY: `handle` is live under `_guard` and `find_data` is valid mutable storage.
        if unsafe { FindNextFileW(handle, &mut find_data) }.is_err() {
            break;
        }
    }
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn scan_single_dir(
    work: &WorkItem,
    query: &SearchQuery,
    max_hits: usize,
    show_hidden: bool,
    show_super_hidden: bool,
    cancelled: &AtomicBool,
    hit_count: &AtomicUsize,
    local_hits: &mut Vec<FileEntry>,
    local_subdirs: &mut Vec<WorkItem>,
    mut capture: Option<&mut Vec<CapturedEntry>>,
    capture_count: &AtomicUsize,
    last_flush: &mut Instant,
    tab_id: u64,
    generation: u64,
    evt_tx: &Sender<SearchEvent>,
) {
    let Ok(rd) = std::fs::read_dir(&work.dir) else {
        return;
    };
    for entry in rd.flatten() {
        if cancelled.load(Ordering::Relaxed) || hit_count.load(Ordering::Relaxed) >= max_hits {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let hidden = name.starts_with('.');
        if !show_hidden && hidden {
            continue;
        }
        let _ = show_super_hidden;
        let size = if is_dir {
            None
        } else {
            Some(meta.as_ref().map_or(0, std::fs::Metadata::len))
        };
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        let attrs = EntryAttributes {
            hidden,
            ..Default::default()
        };
        let low = name.to_lowercase();
        if let Some(ref mut cap) = capture
            && capture_count.fetch_add(1, Ordering::Relaxed) < MAX_INDEX_ENTRIES
        {
            cap.push(CapturedEntry {
                parent: work.dir.clone(),
                name: name.clone(),
                is_dir,
                size,
                modified,
                attrs,
            });
        }
        if is_dir {
            local_subdirs.push(WorkItem {
                dir: entry.path(),
                depth: work.depth.saturating_add(1),
                priority: classify_subdir_priority(work.priority, work.depth + 1, &low),
            });
        }
        let path_str = entry.path().to_string_lossy().into_owned();
        let path_low = path_str.to_lowercase();
        if query
            .score_candidate(
                &name,
                &low,
                None,
                Some(&path_str),
                Some(&path_low),
                is_dir,
                size,
                modified,
            )
            .is_some()
        {
            let prev = hit_count.fetch_add(1, Ordering::Relaxed);
            if prev >= max_hits {
                return;
            }
            local_hits.push(FileEntry::new(
                name,
                entry.path(),
                if is_dir {
                    FileKind::Directory
                } else {
                    FileKind::File
                },
                size,
                modified,
                attrs,
            ));
            if prev == 0
                || local_hits.len() >= 24
                || last_flush.elapsed() >= Duration::from_millis(55)
            {
                let emit = std::mem::replace(local_hits, Vec::with_capacity(32));
                let _ = evt_tx.send(SearchEvent::Batch {
                    tab_id,
                    generation,
                    entries: emit,
                });
                *last_flush = Instant::now();
            }
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn index_single_dir(
    work: &WorkItem,
    cancelled: &AtomicBool,
    local_subdirs: &mut Vec<WorkItem>,
    local_capture: &mut Vec<CapturedEntry>,
    capture_count: &AtomicUsize,
) {
    let Ok(rd) = std::fs::read_dir(&work.dir) else {
        return;
    };
    for entry in rd.flatten() {
        if cancelled.load(Ordering::Relaxed)
            || capture_count.load(Ordering::Relaxed) >= MAX_INDEX_ENTRIES
        {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let low = name.to_lowercase();
        if is_dir {
            local_subdirs.push(WorkItem {
                dir: entry.path(),
                depth: work.depth.saturating_add(1),
                priority: classify_subdir_priority(work.priority, work.depth + 1, &low),
            });
        }
        if capture_count.fetch_add(1, Ordering::Relaxed) < MAX_INDEX_ENTRIES {
            local_capture.push(CapturedEntry {
                parent: work.dir.clone(),
                name,
                is_dir,
                size: if is_dir {
                    None
                } else {
                    Some(meta.as_ref().map_or(0, std::fs::Metadata::len))
                },
                modified: None,
                attrs: EntryAttributes::default(),
            });
        }
    }
}
