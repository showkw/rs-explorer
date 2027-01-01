use regex::{Regex, RegexBuilder};

use crate::entry::FileEntry;
use crate::search::query_match::{
    extension_matches_kind, extract_ext_lower, match_term_score, parse_date_filter,
    parse_size_filter, tokenize_query,
};

/// Where a deep search executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchScope {
    /// Search recursively under the active folder.
    #[default]
    CurrentDir,
    /// Search the entire active volume (e.g. `C:\`).
    CurrentDrive,
    /// Search across all mounted fixed local drives (`C:\`, `D:\`, ...).
    AllDrives,
}

/// Which backend fulfilled a search request (surfaced in telemetry & status bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchEngineKind {
    NtfsMft,
    EverythingIpc,
    InstantIndex,
    #[default]
    ParallelStream,
}

impl SearchEngineKind {
    #[must_use]
    pub const fn is_indexed(self) -> bool {
        matches!(
            self,
            Self::NtfsMft | Self::EverythingIpc | Self::InstantIndex
        )
    }
}

/// UI toggleable options combined with inline Everything syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub match_path: bool,
    pub case_sensitive: bool,
    pub use_regex: bool,
    /// Flow Launcher-style fuzzy subsequence + acronym relevance matching.
    pub fuzzy: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            match_path: false,
            case_sensitive: false,
            use_regex: false,
            fuzzy: true,
        }
    }
}

/// Size predicate parsed from `size:>10mb`, `size:>=10mb`, `size:<500kb`, `size:1mb..50mb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeFilter {
    Gt(u64),
    Ge(u64),
    Lt(u64),
    Le(u64),
    Range(u64, u64),
}

impl SizeFilter {
    #[must_use]
    pub const fn matches(self, bytes: u64) -> bool {
        match self {
            Self::Gt(min) => bytes > min,
            Self::Ge(min) => bytes >= min,
            Self::Lt(max) => bytes < max,
            Self::Le(max) => bytes <= max,
            Self::Range(lo, hi) => bytes >= lo && bytes <= hi,
        }
    }
}

/// Modified-date predicate parsed from `dm:today|yesterday|thisweek|thismonth|thisyear|>YYYY-MM-DD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFilter {
    After(i64),
    Before(i64),
    Range(i64, i64),
}

impl DateFilter {
    #[must_use]
    pub const fn matches(self, unix_secs: i64) -> bool {
        match self {
            Self::After(min) => unix_secs >= min,
            Self::Before(max) => unix_secs <= max,
            Self::Range(lo, hi) => unix_secs >= lo && unix_secs <= hi,
        }
    }
}

/// File vs folder constraint (`file:` / `folder:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EntryTypeFilter {
    #[default]
    Any,
    FilesOnly,
    FoldersOnly,
}

#[derive(Debug, Clone)]
pub struct CompiledTerm {
    pub raw: String,
    pub lower: String,
    pub match_path: bool,
    pub is_glob: bool,
}

#[derive(Debug, Clone)]
pub struct OrClause {
    pub alts: Vec<CompiledTerm>,
}

/// Unified Everything + Flow Launcher + Chinese Pinyin query representation.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub raw: String,
    pub options: SearchOptions,
    /// Legacy flat lowercased positive terms (kept for callers & tests).
    pub terms: Vec<String>,
    pub include_clauses: Vec<OrClause>,
    pub exclude_terms: Vec<CompiledTerm>,
    pub extensions: Vec<String>,
    pub exclude_extensions: Vec<String>,
    pub kind_filter: Option<String>,
    pub size_filter: Option<SizeFilter>,
    pub date_filter: Option<DateFilter>,
    pub entry_type: EntryTypeFilter,
    pub regex_pattern: Option<Regex>,
    /// Legacy single extension accessor (first extension when present).
    pub extension_filter: Option<String>,
}

impl SearchQuery {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        Self::parse_with_options(raw, SearchOptions::default())
    }

    #[must_use]
    pub fn parse_with_options(raw: &str, mut options: SearchOptions) -> Self {
        let mut terms = Vec::new();
        let mut include_clauses = Vec::new();
        let mut exclude_terms = Vec::new();
        let mut extensions = Vec::new();
        let mut exclude_extensions = Vec::new();
        let mut kind_filter = None;
        let mut size_filter = None;
        let mut date_filter = None;
        let mut entry_type = EntryTypeFilter::Any;
        let mut regex_src: Option<String> = None;

        for token in tokenize_query(raw) {
            let (negated, body) = if let Some(rest) = token.strip_prefix('!') {
                if rest.is_empty() {
                    continue;
                }
                (true, rest)
            } else {
                (false, token.as_str())
            };

            let low = body.to_lowercase();

            if low == "file:" || low == "files:" || low == "type:file" {
                entry_type = if negated {
                    EntryTypeFilter::FoldersOnly
                } else {
                    EntryTypeFilter::FilesOnly
                };
                continue;
            }
            if low == "folder:" || low == "folders:" || low == "dir:" || low == "type:folder" {
                entry_type = if negated {
                    EntryTypeFilter::FilesOnly
                } else {
                    EntryTypeFilter::FoldersOnly
                };
                continue;
            }
            if low == "case:" {
                options.case_sensitive = !negated;
                continue;
            }
            if low == "path:" {
                options.match_path = !negated;
                continue;
            }
            if low == "fuzzy:" {
                options.fuzzy = !negated;
                continue;
            }
            if let Some(ext_spec) = low.strip_prefix("ext:").filter(|e| !e.is_empty()) {
                for part in ext_spec.split([';', ',']) {
                    let clean = part.trim().trim_start_matches('.');
                    if !clean.is_empty() {
                        if negated {
                            exclude_extensions.push(clean.to_string());
                        } else {
                            extensions.push(clean.to_string());
                        }
                    }
                }
                continue;
            }
            if let Some(ext) = low
                .strip_prefix("*.")
                .filter(|e| !e.is_empty() && !e.contains('*') && !e.contains('?'))
            {
                if negated {
                    exclude_extensions.push(ext.to_string());
                } else {
                    extensions.push(ext.to_string());
                }
                continue;
            }
            if let Some(kind) = low.strip_prefix("kind:").filter(|k| !k.is_empty()) {
                kind_filter = Some(kind.to_string());
                continue;
            }
            if let Some(sz) = low.strip_prefix("size:").and_then(parse_size_filter) {
                size_filter = Some(sz);
                continue;
            }
            if let Some(df) = low
                .strip_prefix("dm:")
                .or_else(|| low.strip_prefix("datemodified:"))
                .and_then(parse_date_filter)
            {
                date_filter = Some(df);
                continue;
            }
            if let Some(rx) = body
                .strip_prefix("regex:")
                .or_else(|| body.strip_prefix("REGEX:"))
                .filter(|r| !r.is_empty())
            {
                regex_src = Some(rx.to_string());
                continue;
            }
            if let Some(p) = body
                .strip_prefix("path:")
                .or_else(|| body.strip_prefix("in:"))
                .filter(|p| !p.is_empty())
            {
                let ct = CompiledTerm {
                    raw: p.to_string(),
                    lower: p.to_lowercase(),
                    match_path: true,
                    is_glob: p.contains('*') || p.contains('?'),
                };
                if negated {
                    exclude_terms.push(ct);
                } else {
                    terms.push(ct.lower.clone());
                    include_clauses.push(OrClause { alts: vec![ct] });
                }
                continue;
            }

            if options.use_regex && !negated && regex_src.is_none() {
                regex_src = Some(body.to_string());
                continue;
            }

            if negated {
                exclude_terms.push(CompiledTerm {
                    raw: body.to_string(),
                    lower: low,
                    match_path: options.match_path,
                    is_glob: body.contains('*') || body.contains('?'),
                });
            } else if body.contains('|') {
                let alts: Vec<CompiledTerm> = body
                    .split('|')
                    .filter(|s| !s.is_empty())
                    .map(|s| CompiledTerm {
                        raw: s.to_string(),
                        lower: s.to_lowercase(),
                        match_path: options.match_path,
                        is_glob: s.contains('*') || s.contains('?'),
                    })
                    .collect();
                if !alts.is_empty() {
                    if alts.len() == 1 {
                        terms.push(alts[0].lower.clone());
                    }
                    include_clauses.push(OrClause { alts });
                }
            } else if !low.is_empty() {
                terms.push(low.clone());
                include_clauses.push(OrClause {
                    alts: vec![CompiledTerm {
                        raw: body.to_string(),
                        lower: low,
                        match_path: options.match_path,
                        is_glob: body.contains('*') || body.contains('?'),
                    }],
                });
            }
        }

        let regex_pattern = regex_src.and_then(|pat| {
            RegexBuilder::new(&pat)
                .case_insensitive(!options.case_sensitive)
                .size_limit(1 << 20)
                .dfa_size_limit(1 << 20)
                .build()
                .ok()
        });

        let extension_filter = extensions.first().cloned();
        Self {
            raw: raw.trim().to_string(),
            options,
            terms,
            include_clauses,
            exclude_terms,
            extensions,
            exclude_extensions,
            kind_filter,
            size_filter,
            date_filter,
            entry_type,
            regex_pattern,
            extension_filter,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.include_clauses.is_empty()
            && self.exclude_terms.is_empty()
            && self.extensions.is_empty()
            && self.exclude_extensions.is_empty()
            && self.kind_filter.is_none()
            && self.size_filter.is_none()
            && self.date_filter.is_none()
            && self.entry_type == EntryTypeFilter::Any
            && self.regex_pattern.is_none()
    }

    /// True if any positive or negative clause requires inspecting the full path.
    #[must_use]
    pub fn needs_full_path(&self) -> bool {
        self.options.match_path
            || self
                .include_clauses
                .iter()
                .any(|c| c.alts.iter().any(|t| t.match_path))
            || self.exclude_terms.iter().any(|t| t.match_path)
    }

    /// Extract mandatory 3-byte trigrams from pure-literal filename AND terms for sub-ms index pruning.
    /// Returns empty when fuzzy matching or non-literal operators make trigram pruning unsound.
    #[must_use]
    pub fn extract_index_trigrams(&self) -> Vec<u32> {
        if self.options.fuzzy || self.options.match_path || self.regex_pattern.is_some() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for clause in &self.include_clauses {
            if clause.alts.len() != 1 {
                continue;
            }
            let term = &clause.alts[0];
            if term.match_path || term.is_glob {
                continue;
            }
            let bytes = term.lower.as_bytes();
            // Skip pure ASCII-letter terms when non-ASCII filenames could match via Pinyin initials.
            if bytes.len() >= 3 && !bytes.iter().all(u8::is_ascii_alphabetic) {
                for win in bytes.windows(3) {
                    let tri =
                        (u32::from(win[0]) << 16) | (u32::from(win[1]) << 8) | u32::from(win[2]);
                    if !out.contains(&tri) {
                        out.push(tri);
                    }
                }
            }
        }
        out
    }

    /// Legacy name+pinyin+extension match helper (kept for `NtfsVolumeIndex` and tests).
    #[must_use]
    pub fn matches_parts(&self, name_lower: &str, pinyin_initials: &str, extension: &str) -> bool {
        if !self.matches_extension_and_kind(extension, false) {
            return false;
        }
        self.score_candidate(
            name_lower,
            name_lower,
            Some(pinyin_initials),
            None,
            None,
            false,
            None,
            None,
        )
        .is_some()
    }

    #[must_use]
    pub fn matches_entry(&self, entry: &FileEntry) -> bool {
        let path_str = self
            .needs_full_path()
            .then(|| entry.path.to_string_lossy().into_owned());
        let path_low = path_str.as_ref().map(|p| p.to_lowercase());
        self.score_candidate(
            &entry.name,
            &entry.name_lower,
            Some(&entry.pinyin_initials),
            path_str.as_deref(),
            path_low.as_deref(),
            entry.is_dir(),
            entry.size,
            entry.modified_unix_secs,
        )
        .is_some()
    }

    /// Ultra-fast zero-allocation matcher + Flow Launcher relevance scorer.
    ///
    /// Pass `pinyin_precomputed = None` on the hot walker path so Chinese Pinyin is computed
    /// **lazily** only for non-ASCII filenames whose literal name did not already match!
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn score_candidate(
        &self,
        name_orig: &str,
        name_lower: &str,
        pinyin_precomputed: Option<&str>,
        path_orig: Option<&str>,
        path_lower: Option<&str>,
        is_dir: bool,
        size: Option<u64>,
        modified_unix: Option<i64>,
    ) -> Option<u32> {
        match self.entry_type {
            EntryTypeFilter::Any => {}
            EntryTypeFilter::FilesOnly if is_dir => return None,
            EntryTypeFilter::FoldersOnly if !is_dir => return None,
            _ => {}
        }

        if let Some(sf) = self.size_filter {
            let bytes = size?;
            if !sf.matches(bytes) {
                return None;
            }
        }

        if let Some(df) = self.date_filter {
            let mtime = modified_unix?;
            if !df.matches(mtime) {
                return None;
            }
        }

        let ext = if is_dir {
            ""
        } else {
            extract_ext_lower(name_lower)
        };
        if !self.matches_extension_and_kind(ext, is_dir) {
            return None;
        }

        if let Some(ref rx) = self.regex_pattern {
            let hay = if self.options.match_path {
                path_orig.unwrap_or(name_orig)
            } else {
                name_orig
            };
            if !rx.is_match(hay) {
                return None;
            }
        }

        // Lazy Pinyin cache for non-ASCII names (0 cost on ASCII filenames!).
        let mut owned_pinyin: Option<String> = None;
        let is_ascii = name_orig.is_ascii();

        for excl in &self.exclude_terms {
            if match_term_score(
                excl,
                self.options.case_sensitive,
                false,
                name_orig,
                name_lower,
                is_ascii,
                pinyin_precomputed,
                &mut owned_pinyin,
                path_orig,
                path_lower,
            )
            .is_some()
            {
                return None;
            }
        }

        let mut total_score = if self.include_clauses.is_empty() {
            100u32
        } else {
            0u32
        };

        for clause in &self.include_clauses {
            let mut best_alt: Option<u32> = None;
            for alt in &clause.alts {
                if let Some(s) = match_term_score(
                    alt,
                    self.options.case_sensitive,
                    self.options.fuzzy,
                    name_orig,
                    name_lower,
                    is_ascii,
                    pinyin_precomputed,
                    &mut owned_pinyin,
                    path_orig,
                    path_lower,
                ) {
                    best_alt = Some(best_alt.map_or(s, |prev| prev.max(s)));
                }
            }
            total_score = total_score.saturating_add(best_alt?);
        }

        // Mild bonus for directories and concise names (Flow Launcher UX convention).
        if is_dir {
            total_score = total_score.saturating_add(25);
        }
        let len_penalty = (name_lower.len() as u32).min(80);
        Some(total_score.saturating_sub(len_penalty / 2).max(1))
    }

    fn matches_extension_and_kind(&self, ext: &str, is_dir: bool) -> bool {
        if !self.extensions.is_empty() && (is_dir || !self.extensions.iter().any(|e| e == ext)) {
            return false;
        }
        if !self.exclude_extensions.is_empty()
            && !is_dir
            && self.exclude_extensions.iter().any(|e| e == ext)
        {
            return false;
        }
        if let Some(ref kind) = self.kind_filter {
            if kind == "folder" || kind == "dir" {
                return is_dir;
            }
            if is_dir || !extension_matches_kind(ext, kind) {
                return false;
            }
        }
        true
    }
}
