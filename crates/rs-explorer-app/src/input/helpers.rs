use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

pub(super) fn clamp_boundary(content: &str, offset: usize) -> usize {
    let mut idx = offset.min(content.len());
    while idx > 0 && !content.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

pub(super) fn clamp_range(content: &str, range: Range<usize>) -> Range<usize> {
    let a = clamp_boundary(content, range.start);
    let b = clamp_boundary(content, range.end);
    if a <= b { a..b } else { b..a }
}

pub(super) fn prev_grapheme(content: &str, offset: usize) -> usize {
    content
        .grapheme_indices(true)
        .rev()
        .find_map(|(idx, _)| (idx < offset).then_some(idx))
        .unwrap_or(0)
}

pub(super) fn next_grapheme(content: &str, offset: usize) -> usize {
    content
        .grapheme_indices(true)
        .find_map(|(idx, _)| (idx > offset).then_some(idx))
        .unwrap_or(content.len())
}

pub(super) fn is_word_sep(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '\\' | '/' | ':' | '.' | '-' | '_' | ';' | ',' | '?' | '&'
        )
}

pub(super) fn prev_word_boundary(content: &str, offset: usize) -> usize {
    let s = &content[..clamp_boundary(content, offset)];
    let trimmed = s.trim_end_matches(is_word_sep);
    trimmed.rfind(is_word_sep).map_or(0, |i| {
        i + trimmed[i..].chars().next().map_or(1, char::len_utf8)
    })
}

pub(super) fn next_word_boundary(content: &str, offset: usize) -> usize {
    let start = clamp_boundary(content, offset);
    let tail = &content[start..];
    let skip_sep = tail.find(|c: char| !is_word_sep(c)).unwrap_or(tail.len());
    let after = &tail[skip_sep..];
    let word_end = after.find(is_word_sep).unwrap_or(after.len());
    start + skip_sep + word_end
}

pub(super) fn offset_from_utf16(content: &str, offset: usize) -> usize {
    let (mut utf8, mut utf16) = (0usize, 0usize);
    for ch in content.chars() {
        if utf16 >= offset {
            break;
        }
        utf16 += ch.len_utf16();
        utf8 += ch.len_utf8();
    }
    utf8
}

pub(super) fn offset_to_utf16(content: &str, offset: usize) -> usize {
    let (mut utf8, mut utf16) = (0usize, 0usize);
    for ch in content.chars() {
        if utf8 >= offset {
            break;
        }
        utf16 += ch.len_utf16();
        utf8 += ch.len_utf8();
    }
    utf16
}
