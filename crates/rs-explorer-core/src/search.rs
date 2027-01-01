use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::entry::FileEntry;
use crate::fs_win::stream_directory_entries;
use crate::loader::next_request_id;
pub use crate::search_mft::{MftNode, NtfsVolumeIndex};

/// Size comparison predicate parsed from `size:>10mb` / `size:>=10mb` / `size:<500kb` / `size:<=500kb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeFilter {
    Gt(u64),
    Ge(u64),
    Lt(u64),
    Le(u64),
}

/// Parsed Everything-style query supporting space-separated AND tokens, `ext:xxx` / `*.xxx`,
/// `kind:image|video|word|excel|ppt|pdf|audio|archive`, and `size:>10MB` / `size:<1MB`.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub terms: Vec<String>,
    pub extension_filter: Option<String>,
    pub kind_filter: Option<String>,
    pub size_filter: Option<SizeFilter>,
}

impl SearchQuery {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut terms = Vec::new();
        let mut extension_filter = None;
        let mut kind_filter = None;
        let mut size_filter = None;

        for token in raw.split_whitespace() {
            let low = token.to_lowercase();
            if let Some(ext) = low.strip_prefix("ext:").filter(|e| !e.is_empty()) {
                extension_filter = Some(ext.trim_start_matches('.').to_string());
            } else if let Some(ext) = low.strip_prefix("*.").filter(|e| !e.is_empty()) {
                extension_filter = Some(ext.to_string());
            } else if let Some(kind) = low.strip_prefix("kind:").filter(|k| !k.is_empty()) {
                kind_filter = Some(kind.to_string());
            } else if let Some(sz) = low.strip_prefix("size:").and_then(parse_size_filter) {
                size_filter = Some(sz);
            } else if !low.is_empty() {
                terms.push(low);
            }
        }

        Self {
            terms,
            extension_filter,
            kind_filter,
            size_filter,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.extension_filter.is_none()
            && self.kind_filter.is_none()
            && self.size_filter.is_none()
    }

    #[must_use]
    pub fn matches_parts(&self, name_lower: &str, pinyin_initials: &str, extension: &str) -> bool {
        if let Some(ref ext) = self.extension_filter
            && extension != ext
        {
            return false;
        }
        if let Some(ref kind) = self.kind_filter
            && !extension_matches_kind(extension, kind)
        {
            return false;
        }
        self.terms
            .iter()
            .all(|term| name_lower.contains(term) || pinyin_initials.contains(term))
    }

    #[must_use]
    pub fn matches_entry(&self, entry: &FileEntry) -> bool {
        if !self.matches_parts(&entry.name_lower, &entry.pinyin_initials, &entry.extension) {
            return false;
        }
        if let Some(sf) = self.size_filter {
            let Some(bytes) = entry.size else {
                return false;
            };
            let ok = match sf {
                SizeFilter::Gt(min) => bytes > min,
                SizeFilter::Ge(min) => bytes >= min,
                SizeFilter::Lt(max) => bytes < max,
                SizeFilter::Le(max) => bytes <= max,
            };
            if !ok {
                return false;
            }
        }
        true
    }
}

fn extension_matches_kind(ext: &str, kind: &str) -> bool {
    match kind {
        "word" => matches!(ext, "doc" | "docx" | "rtf" | "odt"),
        "excel" => matches!(ext, "xls" | "xlsx" | "xlsm" | "csv" | "ods"),
        "ppt" | "powerpoint" => matches!(ext, "ppt" | "pptx" | "odp"),
        "pdf" => ext == "pdf",
        "image" | "pic" | "picture" => matches!(
            ext,
            "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "gif"
                | "bmp"
                | "svg"
                | "ico"
                | "heic"
                | "tif"
                | "tiff"
        ),
        "video" => matches!(
            ext,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v"
        ),
        "audio" | "music" => matches!(ext, "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma"),
        "archive" | "zip" => matches!(
            ext,
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst"
        ),
        "doc" | "document" => matches!(
            ext,
            "txt" | "md" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "rtf"
        ),
        _ => true,
    }
}

fn parse_size_filter(spec: &str) -> Option<SizeFilter> {
    #[derive(Clone, Copy)]
    enum Op {
        Ge,
        Gt,
        Le,
        Lt,
    }
    let (op, rest) = if let Some(r) = spec.strip_prefix(">=") {
        (Op::Ge, r)
    } else if let Some(r) = spec.strip_prefix('>') {
        (Op::Gt, r)
    } else if let Some(r) = spec.strip_prefix("<=") {
        (Op::Le, r)
    } else {
        let r = spec.strip_prefix('<')?;
        (Op::Lt, r)
    };
    let (num_str, mult) =
        if let Some(n) = rest.strip_suffix("gb").or_else(|| rest.strip_suffix('g')) {
            (n, 1024u64 * 1024 * 1024)
        } else if let Some(n) = rest.strip_suffix("mb").or_else(|| rest.strip_suffix('m')) {
            (n, 1024u64 * 1024)
        } else if let Some(n) = rest.strip_suffix("kb").or_else(|| rest.strip_suffix('k')) {
            (n, 1024u64)
        } else {
            (rest.trim_end_matches('b'), 1u64)
        };
    let val: u64 = num_str.trim().parse().ok()?;
    let bytes = val.saturating_mul(mult);
    Some(match op {
        Op::Ge => SizeFilter::Ge(bytes),
        Op::Gt => SizeFilter::Gt(bytes),
        Op::Le => SizeFilter::Le(bytes),
        Op::Lt => SizeFilter::Lt(bytes),
    })
}

/// Asynchronous results streamed by [`SearchEngine`] during recursive / NTFS searches.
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
    },
}

enum SearchCommand {
    RunSubtree {
        tab_id: u64,
        generation: u64,
        root: PathBuf,
        query: SearchQuery,
        max_hits: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    },
    Shutdown,
}

/// Non-blocking recursive & NTFS MFT search worker using process-unique per-tab request IDs.
pub struct SearchEngine {
    cmd_tx: Sender<SearchCommand>,
    evt_rx: Receiver<SearchEvent>,
    tab_generations: Arc<Mutex<HashMap<u64, u64>>>,
    worker: Option<JoinHandle<()>>,
}

impl SearchEngine {
    #[must_use]
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<SearchCommand>();
        let (evt_tx, evt_rx) = unbounded::<SearchEvent>();
        let tab_generations = Arc::new(Mutex::new(HashMap::new()));
        let worker_gens = Arc::clone(&tab_generations);

        let worker = thread::Builder::new()
            .name("rs-explorer-search".to_string())
            .spawn(move || run_search_loop(cmd_rx, evt_tx, worker_gens))
            .ok();

        Self {
            cmd_tx,
            evt_rx,
            tab_generations,
            worker,
        }
    }

    /// Start a recursive search under `root` for `tab_id` using a process-unique request ID.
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

    /// Start a search respecting Explorer's `show_hidden` and `show_super_hidden` visibility rules.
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
        let gen_id = next_request_id();
        self.tab_generations.lock().insert(tab_id, gen_id);
        let query = SearchQuery::parse(raw_query);
        if !query.is_empty() {
            let _ = self.cmd_tx.send(SearchCommand::RunSubtree {
                tab_id,
                generation: gen_id,
                root,
                query,
                max_hits,
                show_hidden,
                show_super_hidden,
            });
        }
        gen_id
    }

    /// Cancel any in-flight search belonging to `tab_id`.
    pub fn cancel_tab(&self, tab_id: u64) {
        self.tab_generations
            .lock()
            .insert(tab_id, next_request_id());
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<SearchEvent> {
        &self.evt_rx
    }
}

impl Drop for SearchEngine {
    fn drop(&mut self) {
        self.tab_generations.lock().clear();
        let _ = self.cmd_tx.send(SearchCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn is_search_current(gens: &Mutex<HashMap<u64, u64>>, tab_id: u64, generation: u64) -> bool {
    gens.lock().get(&tab_id).copied() == Some(generation)
}

fn run_search_loop(
    cmd_rx: Receiver<SearchCommand>,
    evt_tx: Sender<SearchEvent>,
    tab_gens: Arc<Mutex<HashMap<u64, u64>>>,
) {
    #[cfg(windows)]
    let mut mft_cache: HashMap<char, NtfsVolumeIndex> = HashMap::new();

    while let Ok(cmd) = cmd_rx.recv() {
        let SearchCommand::RunSubtree {
            tab_id,
            generation,
            root,
            query,
            max_hits,
            show_hidden,
            show_super_hidden,
        } = cmd
        else {
            break;
        };

        if !is_search_current(&tab_gens, tab_id, generation) {
            continue;
        }
        let start = Instant::now();

        // USN `$MFT` records do not carry byte sizes, so route `size:` queries through the
        // streaming `FindFirstFileExW` engine where exact file sizes are available.
        #[cfg(windows)]
        if query.size_filter.is_none()
            && is_drive_root(&root)
            && let Some(drive) = root.to_string_lossy().chars().next()
        {
            let upper = drive.to_ascii_uppercase();
            let fresh_index = match mft_cache.get_mut(&upper) {
                Some(existing) => {
                    if existing.sync_incremental(upper).is_err() {
                        match NtfsVolumeIndex::build_from_ntfs_volume(upper) {
                            Ok(rebuilt) => {
                                *existing = rebuilt;
                                true
                            }
                            Err(_) => {
                                mft_cache.remove(&upper);
                                false
                            }
                        }
                    } else {
                        true
                    }
                }
                None => match NtfsVolumeIndex::build_from_ntfs_volume(upper) {
                    Ok(built) => {
                        mft_cache.insert(upper, built);
                        true
                    }
                    Err(_) => false,
                },
            };

            if fresh_index && let Some(index) = mft_cache.get(&upper) {
                let hits = index.query_filtered(&query, max_hits, show_hidden, show_super_hidden);
                let total_hits = hits.len();
                if is_search_current(&tab_gens, tab_id, generation) {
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
                        elapsed_ms: start.elapsed().as_millis() as u64,
                        used_mft: true,
                    });
                }
                continue;
            }
        }

        // Zero-elevation BFS streaming fallback using FindFirstFileExW(LARGE_FETCH).
        let mut queue = VecDeque::new();
        queue.push_back(root);
        let mut total_hits = 0usize;
        let mut pending = Vec::with_capacity(64);

        'bfs: while let Some(dir) = queue.pop_front() {
            if !is_search_current(&tab_gens, tab_id, generation) || total_hits >= max_hits {
                break;
            }
            let _ = stream_directory_entries(&dir, |batch| {
                if !is_search_current(&tab_gens, tab_id, generation) {
                    return false;
                }
                for item in batch {
                    let visible = (show_hidden || !item.attributes.hidden)
                        && (show_super_hidden
                            || !(item.attributes.hidden && item.attributes.system));
                    if !visible {
                        continue;
                    }
                    if item.is_dir() && !item.attributes.reparse_point {
                        queue.push_back(item.path.clone());
                    }
                    if query.matches_entry(&item) {
                        pending.push(item);
                        total_hits += 1;
                        if pending.len() >= 64 {
                            let emit = std::mem::replace(&mut pending, Vec::with_capacity(64));
                            let _ = evt_tx.send(SearchEvent::Batch {
                                tab_id,
                                generation,
                                entries: emit,
                            });
                        }
                        if total_hits >= max_hits {
                            return false;
                        }
                    }
                }
                true
            });
            if total_hits >= max_hits {
                break 'bfs;
            }
        }

        if is_search_current(&tab_gens, tab_id, generation) {
            if !pending.is_empty() {
                let _ = evt_tx.send(SearchEvent::Batch {
                    tab_id,
                    generation,
                    entries: pending,
                });
            }
            let _ = evt_tx.send(SearchEvent::Finished {
                tab_id,
                generation,
                total_hits,
                elapsed_ms: start.elapsed().as_millis() as u64,
                used_mft: false,
            });
        }
    }
}

#[cfg(windows)]
fn is_drive_root(path: &std::path::Path) -> bool {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_recursive_search_finds_nested_files_without_elevation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let nested = dir.path().join("子目录").join("深层");
        std::fs::create_dir_all(&nested).expect("mkdir");
        std::fs::write(nested.join("核心架构.rs"), b"pub fn ok() {}").expect("write");
        std::fs::write(nested.join("readme.md"), b"# hi").expect("write");

        let engine = SearchEngine::spawn();
        let gen_id = engine.start_search(1, dir.path().to_path_buf(), "hxjg *.rs", 100);

        let mut hits = Vec::new();
        let mut finished = false;
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while Instant::now() < deadline && !finished {
            if let Ok(evt) = engine
                .receiver()
                .recv_timeout(std::time::Duration::from_millis(200))
            {
                match evt {
                    SearchEvent::Batch {
                        generation,
                        entries,
                        ..
                    } if generation == gen_id => hits.extend(entries),
                    SearchEvent::Finished { generation, .. } if generation == gen_id => {
                        finished = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(finished);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "核心架构.rs");
    }

    #[test]
    fn size_filter_distinguishes_strict_and_inclusive_bounds() {
        use crate::entry::{EntryAttributes, FileKind};
        let zero = FileEntry::new(
            "empty.txt".into(),
            PathBuf::from("empty.txt"),
            FileKind::File,
            Some(0),
            None,
            EntryAttributes::default(),
        );
        let one_kb = FileEntry::new(
            "exact.txt".into(),
            PathBuf::from("exact.txt"),
            FileKind::File,
            Some(1024),
            None,
            EntryAttributes::default(),
        );
        assert!(!SearchQuery::parse("size:>0").matches_entry(&zero));
        assert!(SearchQuery::parse("size:>=0").matches_entry(&zero));
        assert!(!SearchQuery::parse("size:<1kb").matches_entry(&one_kb));
        assert!(SearchQuery::parse("size:<=1kb").matches_entry(&one_kb));
    }

    #[test]
    fn mft_query_filtered_honors_hidden_and_super_hidden_attributes() {
        use crate::entry::EntryAttributes;
        let mut idx = NtfsVolumeIndex::new(PathBuf::from(r"C:\"));
        idx.upsert_with_attrs(1, 1, "normal.txt".into(), false, EntryAttributes::default());
        idx.upsert_with_attrs(
            2,
            1,
            "secret.txt".into(),
            false,
            EntryAttributes {
                hidden: true,
                ..EntryAttributes::default()
            },
        );
        idx.upsert_with_attrs(
            3,
            1,
            "os.txt".into(),
            false,
            EntryAttributes {
                hidden: true,
                system: true,
                ..EntryAttributes::default()
            },
        );
        idx.upsert_with_attrs(
            4,
            4,
            ".hidden_dir".into(),
            true,
            EntryAttributes {
                hidden: true,
                ..EntryAttributes::default()
            },
        );
        idx.upsert_with_attrs(
            5,
            4,
            "inside_hidden.txt".into(),
            false,
            EntryAttributes::default(),
        );
        let q = SearchQuery::parse("ext:txt");
        assert_eq!(idx.query_filtered(&q, 10, false, false).len(), 1);
        assert_eq!(idx.query_filtered(&q, 10, true, false).len(), 3);
        assert_eq!(idx.query_filtered(&q, 10, true, true).len(), 4);
    }
}
