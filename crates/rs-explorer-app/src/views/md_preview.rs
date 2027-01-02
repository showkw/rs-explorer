use gpui::{AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, px, rgba};
use rs_explorer_core::preview::{CodeSpan, CodeTokenKind};

use crate::theme::ExplorerTheme;

/// Line-numbered syntax-highlighted monospace code preview rendered from background-cached spans
/// (zero tokenization on GPUI render frames), shared by Preview Pane & Quick Look.
pub fn render_highlighted_code_preview(
    lines: &[Vec<CodeSpan>],
    theme: &ExplorerTheme,
) -> AnyElement {
    let dark = theme.is_dark;
    let token_color = |kind: CodeTokenKind| -> Hsla {
        match (kind, dark) {
            (CodeTokenKind::Keyword, true) => rgba(0x569C_D6FF).into(),
            (CodeTokenKind::Keyword, false) => rgba(0x0000_FFFF).into(),
            (CodeTokenKind::Type, true) => rgba(0x4EC9_B0FF).into(),
            (CodeTokenKind::Type, false) => rgba(0x267F_99FF).into(),
            (CodeTokenKind::String, true) => rgba(0xCE91_78FF).into(),
            (CodeTokenKind::String, false) => rgba(0xA315_15FF).into(),
            (CodeTokenKind::Comment, true) => rgba(0x6A99_55FF).into(),
            (CodeTokenKind::Comment, false) => rgba(0x0080_00FF).into(),
            (CodeTokenKind::Number, true) => rgba(0xB5CE_A8FF).into(),
            (CodeTokenKind::Number, false) => rgba(0x0986_58FF).into(),
            (CodeTokenKind::Attribute, true) => rgba(0xDCDC_AAFF).into(),
            (CodeTokenKind::Attribute, false) => rgba(0x795E_26FF).into(),
            (CodeTokenKind::Key, true) => rgba(0x9CDC_FEFF).into(),
            (CodeTokenKind::Key, false) => rgba(0x0451_A5FF).into(),
            (CodeTokenKind::Plain, _) => theme.text_primary,
        }
    };

    div()
        .p_2()
        .rounded(px(6.0))
        .bg(theme.content_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .font_family("Consolas")
        .text_size(px(11.5))
        .flex()
        .flex_col()
        .children(lines.iter().enumerate().map(|(ix, spans)| {
            let mut content = div().flex_1().min_w_0().flex().flex_wrap().items_baseline();
            for span in spans {
                content = content.child(
                    div()
                        .whitespace_nowrap()
                        .text_color(token_color(span.kind))
                        .child(span.text.clone()),
                );
            }
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .w(px(28.0))
                        .flex_none()
                        .text_right()
                        .text_color(theme.text_muted)
                        .child(format!("{}", ix + 1)),
                )
                .child(content)
        }))
        .into_any_element()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InlineSpan {
    Plain(String),
    Bold(String),
    Code(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MdBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    BulletItem {
        marker: String,
        text: String,
    },
    Quote(String),
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
}

/// Pure-Rust zero-dependency Markdown renderer for the GPUI Preview Pane supporting headings,
/// GFM tables, fenced code blocks, bullet/ordered lists, blockquotes, rules, bold & inline code.
pub fn render_markdown_preview(source: &str, theme: &ExplorerTheme) -> AnyElement {
    let blocks = parse_markdown_blocks(source);
    let mut col = div().w_full().flex().flex_col().gap_2();

    for block in blocks {
        let el = match block {
            MdBlock::Heading { level, text } => {
                let sz = match level {
                    1 => 16.0,
                    2 => 14.0,
                    3 => 13.0,
                    _ => 12.5,
                };
                let mut h = div()
                    .w_full()
                    .pt_1()
                    .text_size(px(sz))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(render_inline_spans(&text, theme, true));
                if level <= 2 {
                    h = h.pb_1().border_b_1().border_color(theme.border_subtle);
                }
                h.into_any_element()
            }
            MdBlock::Paragraph(text) => div()
                .w_full()
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .child(render_inline_spans(&text, theme, false))
                .into_any_element(),
            MdBlock::BulletItem { marker, text } => div()
                .w_full()
                .pl_1()
                .flex()
                .items_start()
                .gap_1p5()
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .child(
                    div()
                        .flex_none()
                        .text_color(theme.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(marker),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(render_inline_spans(&text, theme, false)),
                )
                .into_any_element(),
            MdBlock::Quote(text) => div()
                .w_full()
                .pl_2p5()
                .py_1()
                .pr_2()
                .rounded_r(px(4.0))
                .bg(theme.surface_bg)
                .border_l_2()
                .border_color(theme.accent)
                .text_size(px(11.5))
                .text_color(theme.text_secondary)
                .child(render_inline_spans(&text, theme, false))
                .into_any_element(),
            MdBlock::CodeBlock { lang, code } => {
                let mut box_el = div()
                    .w_full()
                    .p_2()
                    .rounded(px(5.0))
                    .bg(theme.surface_bg)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .flex()
                    .flex_col()
                    .gap_1();
                if !lang.is_empty() {
                    box_el = box_el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(theme.text_muted)
                            .child(lang),
                    );
                }
                box_el
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .text_color(theme.text_primary)
                            .child(code),
                    )
                    .into_any_element()
            }
            MdBlock::Table { headers, rows } => render_table(&headers, &rows, theme),
            MdBlock::Rule => div()
                .my_1()
                .h(px(1.0))
                .w_full()
                .bg(theme.border)
                .into_any_element(),
        };
        col = col.child(el);
    }

    col.into_any_element()
}

fn render_table(headers: &[String], rows: &[Vec<String>], theme: &ExplorerTheme) -> AnyElement {
    let col_count = headers.len().max(1);
    let mut table = div()
        .w_full()
        .rounded(px(5.0))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .flex()
        .flex_col();

    let mut header_row = div()
        .w_full()
        .bg(theme.surface_bg)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .items_stretch();
    for (ci, cell) in headers.iter().enumerate() {
        let mut cell_el = div()
            .flex_1()
            .min_w_0()
            .px_2()
            .py_1()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_primary)
            .child(render_inline_spans(cell, theme, true));
        if ci + 1 < col_count {
            cell_el = cell_el.border_r_1().border_color(theme.border_subtle);
        }
        header_row = header_row.child(cell_el);
    }
    table = table.child(header_row);

    for (ri, row) in rows.iter().enumerate() {
        let mut tr = div().w_full().flex().items_stretch();
        if ri + 1 < rows.len() {
            tr = tr.border_b_1().border_color(theme.border_subtle);
        }
        if ri % 2 == 1 {
            tr = tr.bg(theme.row_hover_bg);
        }
        for ci in 0..col_count {
            let text = row.get(ci).map(String::as_str).unwrap_or("");
            let mut cell_el = div()
                .flex_1()
                .min_w_0()
                .px_2()
                .py_1()
                .text_size(px(11.0))
                .text_color(theme.text_primary)
                .child(render_inline_spans(text, theme, false));
            if ci + 1 < col_count {
                cell_el = cell_el.border_r_1().border_color(theme.border_subtle);
            }
            tr = tr.child(cell_el);
        }
        table = table.child(tr);
    }

    table.into_any_element()
}

fn render_inline_spans(text: &str, theme: &ExplorerTheme, force_bold: bool) -> AnyElement {
    let spans = parse_inline_spans(text);
    if spans.len() == 1
        && let InlineSpan::Plain(s) = &spans[0]
    {
        return div().child(s.clone()).into_any_element();
    }
    let mut row = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x_0p5();
    for span in spans {
        match span {
            InlineSpan::Plain(s) => {
                let mut d = div().child(s);
                if force_bold {
                    d = d.font_weight(FontWeight::SEMIBOLD);
                }
                row = row.child(d);
            }
            InlineSpan::Bold(s) => {
                row = row.child(div().font_weight(FontWeight::BOLD).child(s));
            }
            InlineSpan::Code(s) => {
                row = row.child(
                    div()
                        .px_1()
                        .rounded(px(3.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .font_family("Consolas")
                        .text_size(px(11.0))
                        .text_color(theme.accent)
                        .child(s),
                );
            }
        }
    }
    row.into_any_element()
}

pub(crate) fn parse_markdown_blocks(src: &str) -> Vec<MdBlock> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_string();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            out.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }
        if is_horizontal_rule(trimmed) {
            out.push(MdBlock::Rule);
            i += 1;
            continue;
        }
        if let Some((level, text)) = parse_heading(trimmed) {
            out.push(MdBlock::Heading {
                level,
                text: text.to_string(),
            });
            i += 1;
            continue;
        }
        if trimmed.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1].trim()) {
            let headers = split_table_row(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let row_line = lines[i].trim();
                if row_line.is_empty() || !row_line.contains('|') {
                    break;
                }
                rows.push(split_table_row(row_line));
                i += 1;
            }
            out.push(MdBlock::Table { headers, rows });
            continue;
        }
        if let Some(q) = trimmed.strip_prefix('>') {
            let mut parts = vec![q.trim()];
            i += 1;
            while i < lines.len() {
                if let Some(more) = lines[i].trim().strip_prefix('>') {
                    parts.push(more.trim());
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(MdBlock::Quote(parts.join("\n")));
            continue;
        }
        if let Some((marker, body)) = parse_list_item(trimmed) {
            out.push(MdBlock::BulletItem {
                marker,
                text: body.to_string(),
            });
            i += 1;
            continue;
        }

        let mut para = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let next = lines[i].trim();
            if next.is_empty()
                || next.starts_with("```")
                || next.starts_with('>')
                || is_horizontal_rule(next)
                || parse_heading(next).is_some()
                || parse_list_item(next).is_some()
                || (next.contains('|')
                    && i + 1 < lines.len()
                    && is_table_separator(lines[i + 1].trim()))
            {
                break;
            }
            para.push(next);
            i += 1;
        }
        out.push(MdBlock::Paragraph(para.join(" ")));
    }

    out
}

pub(crate) fn parse_inline_spans(input: &str) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let mut plain = String::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'`'
            && let Some(end_rel) = input[i + 1..].find('`')
        {
            if !plain.is_empty() {
                spans.push(InlineSpan::Plain(std::mem::take(&mut plain)));
            }
            let code = &input[i + 1..i + 1 + end_rel];
            if !code.is_empty() {
                spans.push(InlineSpan::Code(code.to_string()));
            }
            i = i + 2 + end_rel;
            continue;
        }
        if input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 2..].find("**")
        {
            if !plain.is_empty() {
                spans.push(InlineSpan::Plain(std::mem::take(&mut plain)));
            }
            let bold = &input[i + 2..i + 2 + end_rel];
            if !bold.is_empty() {
                spans.push(InlineSpan::Bold(bold.to_string()));
            }
            i = i + 4 + end_rel;
            continue;
        }
        if let Some(ch) = input[i..].chars().next() {
            plain.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if !plain.is_empty() {
        spans.push(InlineSpan::Plain(plain));
    }
    if spans.is_empty() {
        spans.push(InlineSpan::Plain(String::new()));
    }
    spans
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = line[hashes..].strip_prefix(' ')?;
        return Some((hashes as u8, rest.trim()));
    }
    None
}

fn is_horizontal_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
}

fn is_table_separator(line: &str) -> bool {
    if !line.contains('-') || !line.contains('|') {
        return false;
    }
    line.chars()
        .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn parse_list_item(line: &str) -> Option<(String, &str)> {
    for prefix in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Some(("•".to_string(), rest.trim()));
        }
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0
        && digits <= 4
        && let Some(rest) = line[digits..].strip_prefix(". ")
    {
        return Some((format!("{}.", &line[..digits]), rest.trim()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_tables_code_lists_and_inline_styles() {
        let md = "# Title\n\n* **Goal**: run `cargo t`\n\n| Col A | Col B |\n| --- | --- |\n| `x` | **y** |\n\n```rust\nfn main() {}\n```\n---";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(
            &blocks[0],
            MdBlock::Heading { level: 1, text } if text == "Title"
        ));
        assert!(matches!(&blocks[1], MdBlock::BulletItem { .. }));
        assert!(matches!(
            &blocks[2],
            MdBlock::Table { headers, rows } if headers.len() == 2 && rows.len() == 1
        ));
        assert!(matches!(
            &blocks[3],
            MdBlock::CodeBlock { lang, .. } if lang == "rust"
        ));
        assert!(matches!(&blocks[4], MdBlock::Rule));

        let spans = parse_inline_spans("Run **fast** `code` now");
        assert_eq!(
            spans,
            vec![
                InlineSpan::Plain("Run ".into()),
                InlineSpan::Bold("fast".into()),
                InlineSpan::Plain(" ".into()),
                InlineSpan::Code("code".into()),
                InlineSpan::Plain(" now".into()),
            ]
        );
    }
}
