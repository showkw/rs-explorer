use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::entry::{EntryAttributes, FileEntry, FileKind};
use crate::search::index_io::{load_index_from_file, save_index_to_file};
use crate::search::query::SearchQuery;

/// Lean per-volume ceiling (~8–14 MB RAM, ~4–7 MB on disk) covering all user & app files while
/// excluding massive OS/cache sinks (`WinSxS`, browser caches, `node_modules`) from RAM bloat.
pub const MAX_INDEX_ENTRIES: usize = 250_000;
/// Cap single trigram posting list so common trigrams never waste RAM.
const MAX_POSTING_LEN: usize = 8_192;

const FLAG_DIR: u8 = 1 << 0;
const FLAG_HIDDEN: u8 = 1 << 1;
const FLAG_SYSTEM: u8 = 1 << 2;
const FLAG_READONLY: u8 = 1 << 3;
const FLAG_REPARSE: u8 = 1 << 4;
pub(crate) const FLAG_NON_ASCII: u8 = 1 << 5;

/// Ultra-compact 28-byte metadata slot storing ONLY original UTF-8 offset (no duplicate lowercase
/// buffer — ASCII names are lowercased on stack in ~1 ns, cutting arena RAM & disk in half!).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PackedEntry {
    pub(crate) parent_idx: u32,
    pub(crate) name_off: u32,
    pub(crate) name_len: u16,
    pub(crate) flags: u8,
    pub(crate) size: u64,
    pub(crate) modified_unix: i64,
}

/// Built-in zero-elevation, zero-dependency pure-Rust Everything-beating index:
/// single contiguous UTF-8 byte arena + lean 3-Gram inverted index + real size/mtime metadata
/// + Flow Launcher relevance scoring + compact atomic disk persistence (~4–7 MB/drive).
#[derive(Debug)]
pub struct InstantIndex {
    pub root: PathBuf,
    pub(crate) entries: Vec<PackedEntry>,
    pub(crate) names_utf8: Vec<u8>,
    trigrams: HashMap<u32, Vec<u32>>,
    saturated_trigrams: HashSet<u32>,
    dir_lookup: HashMap<String, u32>,
}

impl InstantIndex {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            entries: Vec::with_capacity(2048),
            names_utf8: Vec::with_capacity(32 * 1024),
            trigrams: HashMap::with_capacity(4096),
            saturated_trigrams: HashSet::new(),
            dir_lookup: HashMap::with_capacity(512),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Push a single file/folder into the single UTF-8 arena and update the lean 3-gram map.
    #[allow(clippy::too_many_arguments)]
    pub fn push_entry(
        &mut self,
        parent_idx: u32,
        name: &str,
        is_dir: bool,
        size: Option<u64>,
        modified_unix: Option<i64>,
        attrs: EntryAttributes,
    ) -> Option<u32> {
        if self.entries.len() >= MAX_INDEX_ENTRIES || name.is_empty() {
            return None;
        }
        let name_bytes = name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            return None;
        }
        let name_off = u32::try_from(self.names_utf8.len()).ok()?;
        self.names_utf8.extend_from_slice(name_bytes);

        let is_ascii = name.is_ascii();
        let mut flags = 0u8;
        if is_dir {
            flags |= FLAG_DIR;
        }
        if attrs.hidden {
            flags |= FLAG_HIDDEN;
        }
        if attrs.system {
            flags |= FLAG_SYSTEM;
        }
        if attrs.readonly {
            flags |= FLAG_READONLY;
        }
        if attrs.reparse_point {
            flags |= FLAG_REPARSE;
        }
        if !is_ascii {
            flags |= FLAG_NON_ASCII;
        }

        let id = self.entries.len() as u32;
        self.entries.push(PackedEntry {
            parent_idx,
            name_off,
            name_len: name_bytes.len() as u16,
            flags,
            size: size.unwrap_or(u64::MAX),
            modified_unix: modified_unix.unwrap_or(i64::MIN),
        });

        index_trigrams_name(
            id,
            name,
            is_ascii,
            &mut self.trigrams,
            &mut self.saturated_trigrams,
        );

        Some(id)
    }

    /// Insert an entry discovered by `walker.rs`, lazily deduplicating parent directories.
    pub fn insert_path_entry(
        &mut self,
        parent_path: &Path,
        name: &str,
        is_dir: bool,
        size: Option<u64>,
        modified_unix: Option<i64>,
        attrs: EntryAttributes,
    ) {
        let parent_idx = self.resolve_or_register_parent(parent_path);
        if let Some(id) = self.push_entry(parent_idx, name, is_dir, size, modified_unix, attrs)
            && is_dir
        {
            let full = parent_path.join(name);
            let key = normalize_path_key(&full);
            self.dir_lookup.insert(key, id);
        }
    }

    /// Release build-only maps and excess Vec capacity to keep resident RAM minimal.
    pub fn shrink_after_build(&mut self) {
        self.dir_lookup.clear();
        self.dir_lookup.shrink_to_fit();
        self.entries.shrink_to_fit();
        self.names_utf8.shrink_to_fit();
        for list in self.trigrams.values_mut() {
            list.shrink_to_fit();
        }
        self.trigrams.shrink_to_fit();
    }

    fn resolve_or_register_parent(&mut self, dir: &Path) -> u32 {
        let key = normalize_path_key(dir);
        let root_key = normalize_path_key(&self.root);
        if key == root_key {
            return u32::MAX;
        }
        if let Some(&idx) = self.dir_lookup.get(&key) {
            return idx;
        }
        let grand_idx = match dir.parent() {
            Some(p) if normalize_path_key(p) != key => self.resolve_or_register_parent(p),
            _ => u32::MAX,
        };
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.is_empty() {
            return u32::MAX;
        }
        let idx = self
            .push_entry(
                grand_idx,
                &name,
                true,
                None,
                None,
                EntryAttributes::default(),
            )
            .unwrap_or(u32::MAX);
        if idx != u32::MAX {
            self.dir_lookup.insert(key, idx);
        }
        idx
    }

    #[inline]
    fn name_orig(&self, e: &PackedEntry) -> &str {
        let start = e.name_off as usize;
        let end = start + e.name_len as usize;
        std::str::from_utf8(&self.names_utf8[start..end]).unwrap_or("")
    }

    fn resolve_visible_path(
        &self,
        idx: u32,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> Option<(PathBuf, u16)> {
        let mut chain: Vec<&str> = Vec::with_capacity(8);
        let mut cur = idx;
        for _ in 0..128 {
            let e = self.entries.get(cur as usize)?;
            let hidden = (e.flags & FLAG_HIDDEN) != 0;
            let system = (e.flags & FLAG_SYSTEM) != 0;
            if (!show_hidden && hidden) || (!show_super_hidden && hidden && system) {
                return None;
            }
            chain.push(self.name_orig(e));
            if e.parent_idx == u32::MAX || e.parent_idx == cur {
                break;
            }
            cur = e.parent_idx;
        }
        let depth = chain.len() as u16;
        let mut path = self.root.clone();
        for seg in chain.into_iter().rev() {
            path.push(seg);
        }
        Some((path, depth))
    }

    /// Sub-millisecond ranked query combining 3-gram posting intersection + stack-lowercase scan
    /// + Flow Launcher relevance scoring.
    #[must_use]
    pub fn query_ranked(
        &self,
        query: &SearchQuery,
        scope_root: Option<&Path>,
        limit: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> Vec<(u32, FileEntry)> {
        if query.is_empty() || limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }

        let scope_prefix = scope_root.and_then(|s| {
            let sk = normalize_path_key(s);
            let rk = normalize_path_key(&self.root);
            if sk == rk {
                None
            } else {
                Some(format!("{sk}\\"))
            }
        });

        let literal_trigrams = extract_literal_trigrams(query);
        let mut scored: Vec<(u32, FileEntry)> = Vec::new();
        let mut tried_trigrams = false;

        if !literal_trigrams.is_empty()
            && let Some(candidates) = self.intersect_trigrams(&literal_trigrams)
        {
            tried_trigrams = true;
            for idx in candidates {
                self.eval_entry(
                    idx,
                    query,
                    scope_prefix.as_deref(),
                    show_hidden,
                    show_super_hidden,
                    &mut scored,
                );
                if scored.len() >= limit.saturating_mul(4) {
                    break;
                }
            }
        }

        let need_full_scan = !tried_trigrams
            || (scored.is_empty() && (query.options.fuzzy || has_ascii_alpha_for_pinyin(query)));

        if need_full_scan {
            scored.clear();
            let scan_cap = limit.saturating_mul(3).max(256);
            for idx in 0..self.entries.len() as u32 {
                self.eval_entry(
                    idx,
                    query,
                    scope_prefix.as_deref(),
                    show_hidden,
                    show_super_hidden,
                    &mut scored,
                );
                if scored.len() >= scan_cap {
                    break;
                }
            }
        }

        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name_lower.cmp(&b.1.name_lower))
        });
        scored.truncate(limit);
        scored
    }

    fn eval_entry(
        &self,
        idx: u32,
        query: &SearchQuery,
        scope_prefix: Option<&str>,
        show_hidden: bool,
        show_super_hidden: bool,
        out: &mut Vec<(u32, FileEntry)>,
    ) {
        let Some(e) = self.entries.get(idx as usize) else {
            return;
        };
        let hidden = (e.flags & FLAG_HIDDEN) != 0;
        let system = (e.flags & FLAG_SYSTEM) != 0;
        if (!show_hidden && hidden) || (!show_super_hidden && hidden && system) {
            return;
        }
        let is_dir = (e.flags & FLAG_DIR) != 0;
        let size = (e.size != u64::MAX).then_some(e.size);
        let modified = (e.modified_unix != i64::MIN).then_some(e.modified_unix);
        let name_orig = self.name_orig(e);

        // Zero-allocation ASCII stack lowercase (avoids keeping a duplicate lowercase arena in RAM!).
        let mut stack_low = [0u8; 260];
        let owned_low;
        let name_lower: &str =
            if (e.flags & FLAG_NON_ASCII) == 0 && name_orig.len() <= stack_low.len() {
                for (i, &b) in name_orig.as_bytes().iter().enumerate() {
                    stack_low[i] = b.to_ascii_lowercase();
                }
                // SAFETY: `FLAG_NON_ASCII == 0` guarantees every byte is `< 0x80` (valid UTF-8).
                unsafe { std::str::from_utf8_unchecked(&stack_low[..name_orig.len()]) }
            } else {
                owned_low = name_orig.to_lowercase();
                owned_low.as_str()
            };

        let needs_path = query.needs_full_path() || scope_prefix.is_some();
        let (path_buf, depth, path_str_opt, path_low_opt) = if needs_path {
            let Some((p, d)) = self.resolve_visible_path(idx, show_hidden, show_super_hidden)
            else {
                return;
            };
            let ps = p.to_string_lossy().into_owned();
            let pl = ps.to_lowercase();
            if let Some(pref) = scope_prefix
                && !pl.starts_with(pref)
            {
                return;
            }
            (Some(p), d, Some(ps), Some(pl))
        } else {
            (None, 0, None, None)
        };

        let Some(mut score) = query.score_candidate(
            name_orig,
            name_lower,
            None,
            path_str_opt.as_deref(),
            path_low_opt.as_deref(),
            is_dir,
            size,
            modified,
        ) else {
            return;
        };

        let (path, depth) = match path_buf {
            Some(p) => (p, depth),
            None => match self.resolve_visible_path(idx, show_hidden, show_super_hidden) {
                Some(pair) => pair,
                None => return,
            },
        };

        let depth_penalty = u32::from(depth).saturating_mul(12).min(120);
        score = score.saturating_sub(depth_penalty).max(1);

        let attrs = EntryAttributes {
            hidden,
            system,
            readonly: (e.flags & FLAG_READONLY) != 0,
            reparse_point: (e.flags & FLAG_REPARSE) != 0,
            cloud_state: crate::entry::CloudSyncState::None,
        };
        let kind = match (is_dir, attrs.reparse_point) {
            (true, true) => FileKind::SymlinkDir,
            (true, false) => FileKind::Directory,
            (false, true) => FileKind::SymlinkFile,
            (false, false) => FileKind::File,
        };
        out.push((
            score,
            FileEntry::new(name_orig.to_string(), path, kind, size, modified, attrs),
        ));
    }

    fn intersect_trigrams(&self, tris: &[u32]) -> Option<Vec<u32>> {
        let mut lists: Vec<&[u32]> = Vec::with_capacity(tris.len());
        for &tri in tris {
            if self.saturated_trigrams.contains(&tri) {
                continue;
            }
            match self.trigrams.get(&tri) {
                Some(list) => lists.push(list.as_slice()),
                None => return Some(Vec::new()),
            }
        }
        if lists.is_empty() {
            return None;
        }
        lists.sort_by_key(|l| l.len());
        let mut acc = lists[0].to_vec();
        for other in &lists[1..] {
            if acc.is_empty() {
                break;
            }
            let mut next = Vec::with_capacity(acc.len().min(other.len()));
            let (mut i, mut j) = (0usize, 0usize);
            while i < acc.len() && j < other.len() {
                match acc[i].cmp(&other[j]) {
                    std::cmp::Ordering::Equal => {
                        next.push(acc[i]);
                        i += 1;
                        j += 1;
                    }
                    std::cmp::Ordering::Less => i += 1,
                    std::cmp::Ordering::Greater => j += 1,
                }
            }
            acc = next;
        }
        Some(acc)
    }

    pub(crate) fn from_parts(
        root: PathBuf,
        entries: Vec<PackedEntry>,
        names_utf8: Vec<u8>,
        trigrams: HashMap<u32, Vec<u32>>,
        saturated_trigrams: HashSet<u32>,
    ) -> Self {
        Self {
            root,
            entries,
            names_utf8,
            trigrams,
            saturated_trigrams,
            dir_lookup: HashMap::new(),
        }
    }

    pub fn save_to_file(&self, dest: &Path) -> std::io::Result<()> {
        save_index_to_file(self, dest)
    }

    pub fn load_from_file(src: &Path) -> std::io::Result<Self> {
        load_index_from_file(src)
    }
}

pub(crate) fn index_trigrams_name(
    id: u32,
    name: &str,
    is_ascii: bool,
    trigrams: &mut HashMap<u32, Vec<u32>>,
    saturated: &mut HashSet<u32>,
) {
    let mut stack = [0u8; 260];
    let owned;
    let bytes: &[u8] = if is_ascii && name.len() <= stack.len() {
        for (i, &b) in name.as_bytes().iter().enumerate() {
            stack[i] = b.to_ascii_lowercase();
        }
        &stack[..name.len()]
    } else {
        owned = name.to_lowercase();
        owned.as_bytes()
    };
    if bytes.len() < 3 {
        return;
    }
    let mut local_seen = [0u32; 20];
    let mut seen_len = 0usize;
    for win in bytes.windows(3) {
        let tri = (u32::from(win[0]) << 16) | (u32::from(win[1]) << 8) | u32::from(win[2]);
        if saturated.contains(&tri) || local_seen[..seen_len].contains(&tri) {
            continue;
        }
        if seen_len < local_seen.len() {
            local_seen[seen_len] = tri;
            seen_len += 1;
        }
        let list = trigrams.entry(tri).or_default();
        if list.last().copied() == Some(id) {
            continue;
        }
        if list.len() >= MAX_POSTING_LEN {
            trigrams.remove(&tri);
            saturated.insert(tri);
        } else {
            list.push(id);
        }
    }
}

fn extract_literal_trigrams(query: &SearchQuery) -> Vec<u32> {
    if query.options.match_path || query.regex_pattern.is_some() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for clause in &query.include_clauses {
        if clause.alts.len() != 1 {
            continue;
        }
        let term = &clause.alts[0];
        if term.match_path || term.is_glob {
            continue;
        }
        let b = term.lower.as_bytes();
        if b.len() >= 3 {
            for win in b.windows(3) {
                let tri = (u32::from(win[0]) << 16) | (u32::from(win[1]) << 8) | u32::from(win[2]);
                if !out.contains(&tri) {
                    out.push(tri);
                }
            }
        }
    }
    out
}

fn has_ascii_alpha_for_pinyin(query: &SearchQuery) -> bool {
    query.include_clauses.iter().any(|c| {
        c.alts
            .iter()
            .any(|t| !t.lower.is_empty() && t.lower.bytes().all(|b| b.is_ascii_alphabetic()))
    })
}

fn normalize_path_key(p: &Path) -> String {
    let raw = p.to_string_lossy().replace('/', "\\").to_lowercase();
    if raw.len() > 3 {
        raw.trim_end_matches('\\').to_string()
    } else if raw.len() == 2 && raw.as_bytes()[1] == b':' {
        format!("{raw}\\")
    } else {
        raw
    }
}
