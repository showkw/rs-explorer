use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use memchr::{memchr, memmem};

use crate::search::query::{CompiledTerm, DateFilter, SizeFilter};
use crate::sort::compute_pinyin_initials;

/// Zero-setup SIMD substring search: uses `memchr` anchor for short needles (1–4 bytes) to avoid
/// per-call Two-Way `memmem::Finder` setup in 100k-entry filter loops.
#[inline]
fn fast_find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let nlen = needle.len();
    if nlen == 0 {
        return Some(0);
    }
    if nlen > hay.len() {
        return None;
    }
    if nlen == 1 {
        return memchr(needle[0], hay);
    }
    if nlen <= 4 {
        let first = needle[0];
        let rest = &needle[1..];
        let limit = hay.len() - nlen + 1;
        let mut pos = 0usize;
        while pos < limit {
            let rel = memchr(first, &hay[pos..limit])?;
            let idx = pos + rel;
            if &hay[idx + 1..idx + nlen] == rest {
                return Some(idx);
            }
            pos = idx + 1;
        }
        return None;
    }
    memmem::find(hay, needle)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn match_term_score(
    term: &CompiledTerm,
    case_sensitive: bool,
    allow_fuzzy: bool,
    name_orig: &str,
    name_lower: &str,
    is_ascii: bool,
    pinyin_precomputed: Option<&str>,
    owned_pinyin: &mut Option<String>,
    path_orig: Option<&str>,
    path_lower: Option<&str>,
) -> Option<u32> {
    let hay = if term.match_path {
        if case_sensitive {
            path_orig.unwrap_or(name_orig)
        } else {
            path_lower.unwrap_or(name_lower)
        }
    } else if case_sensitive {
        name_orig
    } else {
        name_lower
    };
    let needle = if case_sensitive {
        term.raw.as_str()
    } else {
        term.lower.as_str()
    };

    if term.is_glob {
        return wildcard_match(needle, hay).then_some(450);
    }
    if hay == needle {
        return Some(1000);
    }
    if hay.starts_with(needle) {
        return Some(750);
    }
    if let Some(pos) = fast_find_bytes(hay.as_bytes(), needle.as_bytes()) {
        let boundary = pos == 0
            || matches!(
                hay.as_bytes().get(pos.saturating_sub(1)),
                Some(b'\\' | b'/' | b'_' | b'-' | b' ' | b'.')
            );
        return Some(if boundary { 560 } else { 380 });
    }

    // Chinese Pinyin initial match (lazily computed ONLY for non-ASCII filenames!).
    if !term.match_path && !is_ascii {
        let py = match pinyin_precomputed {
            Some(p) => p,
            None => owned_pinyin
                .get_or_insert_with(|| compute_pinyin_initials(name_orig))
                .as_str(),
        };
        if py == term.lower {
            return Some(620);
        }
        if py.starts_with(&term.lower) {
            return Some(480);
        }
        if fast_find_bytes(py.as_bytes(), term.lower.as_bytes()).is_some() {
            return Some(320);
        }
    }

    // Flow Launcher-style fuzzy subsequence / acronym match (ASCII terms len >= 2).
    if allow_fuzzy && !term.match_path && needle.len() >= 2 && needle.is_ascii() {
        return fuzzy_subsequence_score(needle, name_orig, name_lower);
    }
    None
}

/// Flow Launcher / fzf-style subsequence scorer rewarding word boundaries, camelCase & runs.
fn fuzzy_subsequence_score(needle: &str, orig: &str, lower: &str) -> Option<u32> {
    let nb = needle.as_bytes();
    let lb = lower.as_bytes();
    let ob = orig.as_bytes();
    if nb.len() > lb.len() || nb.is_empty() {
        return None;
    }
    // SIMD early rejection: skip entire filename in 1 instruction if first char is absent.
    let start_i = memchr(nb[0], &lb[..lb.len() - nb.len() + 1])?;

    let mut ni = 0usize;
    let mut score = 0u32;
    let mut consecutive = 0u32;
    let mut first_pos = 0usize;
    let mut last_pos = 0usize;
    let mut boundary_hits = 0usize;

    for (i, &ch) in lb.iter().enumerate().skip(start_i) {
        if ch == nb[ni] {
            if ni == 0 {
                first_pos = i;
            }
            let is_boundary = i == 0
                || matches!(lb[i - 1], b'_' | b'-' | b' ' | b'.' | b'\\' | b'/')
                || (ob.len() == lb.len()
                    && ob[i].is_ascii_uppercase()
                    && ob[i - 1].is_ascii_lowercase());
            if is_boundary {
                boundary_hits += 1;
                score += 45;
            } else if i == last_pos + 1 && ni > 0 {
                consecutive += 1;
                score += 28 + consecutive.min(6) * 8;
            } else {
                consecutive = 0;
                score += 10;
            }
            last_pos = i;
            ni += 1;
            if ni == nb.len() {
                break;
            }
        }
    }

    if ni < nb.len() {
        return None;
    }
    let span = last_pos.saturating_sub(first_pos) + 1;
    let tight_enough = span <= nb.len().saturating_mul(3).max(nb.len() + 4);
    let strong_acronym = boundary_hits >= nb.len().div_ceil(2);
    if !tight_enough && !strong_acronym {
        return None;
    }
    Some(120 + score.min(200))
}

#[must_use]
pub fn extract_ext_lower(name_lower: &str) -> &str {
    name_lower
        .rfind('.')
        .filter(|&i| i > 0 && i + 1 < name_lower.len())
        .map_or("", |i| &name_lower[i + 1..])
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub(crate) fn tokenize_query(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[must_use]
pub fn extension_matches_kind(ext: &str, kind: &str) -> bool {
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
                | "heif"
                | "tif"
                | "tiff"
                | "avif"
        ),
        "video" => matches!(
            ext,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v"
        ),
        "audio" | "music" => matches!(ext, "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma"),
        "archive" | "zip" => matches!(
            ext,
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst"
        ),
        "code" | "source" => matches!(
            ext,
            "rs" | "toml"
                | "ts"
                | "tsx"
                | "js"
                | "jsx"
                | "py"
                | "go"
                | "c"
                | "cc"
                | "cpp"
                | "h"
                | "hpp"
                | "cs"
                | "java"
                | "kt"
                | "json"
                | "yaml"
                | "yml"
                | "xml"
                | "html"
                | "css"
                | "sql"
                | "sh"
                | "ps1"
                | "md"
        ),
        "exe" | "app" | "program" => matches!(ext, "exe" | "msi" | "msix" | "bat" | "cmd" | "lnk"),
        "doc" | "document" => matches!(
            ext,
            "txt" | "md" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "rtf" | "csv"
        ),
        _ => true,
    }
}

fn parse_byte_amount(raw: &str) -> Option<u64> {
    let s = raw.trim();
    let (num_str, mult) = if let Some(n) = s.strip_suffix("gb").or_else(|| s.strip_suffix('g')) {
        (n, 1024u64 * 1024 * 1024)
    } else if let Some(n) = s.strip_suffix("mb").or_else(|| s.strip_suffix('m')) {
        (n, 1024u64 * 1024)
    } else if let Some(n) = s.strip_suffix("kb").or_else(|| s.strip_suffix('k')) {
        (n, 1024u64)
    } else {
        (s.trim_end_matches('b'), 1u64)
    };
    let val: u64 = num_str.trim().parse().ok()?;
    Some(val.saturating_mul(mult))
}

pub(crate) fn parse_size_filter(spec: &str) -> Option<SizeFilter> {
    if let Some((lo_s, hi_s)) = spec.split_once("..") {
        let lo = parse_byte_amount(lo_s)?;
        let hi = parse_byte_amount(hi_s)?;
        return Some(SizeFilter::Range(lo.min(hi), lo.max(hi)));
    }
    if let Some(r) = spec.strip_prefix(">=") {
        return Some(SizeFilter::Ge(parse_byte_amount(r)?));
    }
    if let Some(r) = spec.strip_prefix('>') {
        return Some(SizeFilter::Gt(parse_byte_amount(r)?));
    }
    if let Some(r) = spec.strip_prefix("<=") {
        return Some(SizeFilter::Le(parse_byte_amount(r)?));
    }
    if let Some(r) = spec.strip_prefix('<') {
        return Some(SizeFilter::Lt(parse_byte_amount(r)?));
    }
    None
}

pub(crate) fn parse_date_filter(spec: &str) -> Option<DateFilter> {
    let now_local = Local::now();
    let start_of_day = |date: NaiveDate| -> Option<i64> {
        let dt = date.and_hms_opt(0, 0, 0)?;
        Local
            .from_local_datetime(&dt)
            .earliest()
            .map(|d| d.timestamp())
    };
    let today = now_local.date_naive();
    match spec {
        "today" => return start_of_day(today).map(DateFilter::After),
        "yesterday" => {
            let yday = today.pred_opt()?;
            let lo = start_of_day(yday)?;
            let hi = start_of_day(today)?.saturating_sub(1);
            return Some(DateFilter::Range(lo, hi));
        }
        "thisweek" | "week" | "7d" => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            return Some(DateFilter::After(now.saturating_sub(7 * 86_400)));
        }
        "thismonth" | "month" | "30d" => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            return Some(DateFilter::After(now.saturating_sub(30 * 86_400)));
        }
        "thisyear" | "year" => {
            let jan1 = NaiveDate::from_ymd_opt(today.year(), 1, 1)?;
            return start_of_day(jan1).map(DateFilter::After);
        }
        _ => {}
    }
    if let Some(r) = spec.strip_prefix('>').or_else(|| spec.strip_prefix(">=")) {
        let d = NaiveDate::parse_from_str(r, "%Y-%m-%d").ok()?;
        return start_of_day(d).map(DateFilter::After);
    }
    if let Some(r) = spec.strip_prefix('<').or_else(|| spec.strip_prefix("<=")) {
        let d = NaiveDate::parse_from_str(r, "%Y-%m-%d").ok()?;
        return start_of_day(d).map(|t| DateFilter::Before(t.saturating_add(86_399)));
    }
    None
}
