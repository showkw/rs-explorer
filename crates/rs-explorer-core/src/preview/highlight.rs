use super::keywords::{is_keyword, is_type_name};

/// Supported language families for zero-dependency syntax highlighting in Preview & Quick Look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLanguage {
    Rust,
    JsTs,
    Python,
    Go,
    CFamily,
    Json,
    TomlIni,
    Yaml,
    Shell,
    Sql,
    Markup,
    Css,
    Plain,
}

/// Semantic syntax token kind mapped to adaptive Light/Dark Fluent palette colors in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeTokenKind {
    Plain,
    Keyword,
    Type,
    String,
    Comment,
    Number,
    Attribute,
    Key,
}

/// Single contiguous highlighted span on one line of source code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSpan {
    pub kind: CodeTokenKind,
    pub text: String,
}

/// Map a lowercase file extension (without leading dot) to a syntax highlighting language.
#[must_use]
pub fn detect_code_language(ext: &str) -> CodeLanguage {
    match ext {
        "rs" => CodeLanguage::Rust,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" => CodeLanguage::JsTs,
        "py" | "pyi" | "pyw" => CodeLanguage::Python,
        "go" => CodeLanguage::Go,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "cs" | "java" | "kt" | "swift" => {
            CodeLanguage::CFamily
        }
        "json" | "jsonc" => CodeLanguage::Json,
        "toml" | "ini" | "cfg" | "conf" | "env" => CodeLanguage::TomlIni,
        "yaml" | "yml" => CodeLanguage::Yaml,
        "ps1" | "psm1" | "psd1" | "sh" | "bash" | "zsh" | "bat" | "cmd" => CodeLanguage::Shell,
        "sql" => CodeLanguage::Sql,
        "html" | "htm" | "xml" | "svg" | "xaml" | "csproj" | "plist" => CodeLanguage::Markup,
        "css" | "scss" | "less" => CodeLanguage::Css,
        _ => CodeLanguage::Plain,
    }
}

const MAX_LINE_BYTES: usize = 1024;

/// Tokenize up to `max_lines` of `text` into semantic syntax spans (fast, single-pass, bounded).
#[must_use]
pub fn highlight_code_lines(
    lang: CodeLanguage,
    text: &str,
    max_lines: usize,
) -> Vec<Vec<CodeSpan>> {
    let mut in_block_comment = false;
    let mut out = Vec::new();
    for raw_line in text.lines().take(max_lines) {
        let line = truncate_utf8(raw_line, MAX_LINE_BYTES);
        if lang == CodeLanguage::Plain {
            out.push(vec![CodeSpan {
                kind: CodeTokenKind::Plain,
                text: line.to_string(),
            }]);
            continue;
        }
        out.push(tokenize_line(lang, line, &mut in_block_comment));
    }
    out
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn push_span(spans: &mut Vec<CodeSpan>, kind: CodeTokenKind, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.kind == kind
    {
        last.text.push_str(text);
        return;
    }
    spans.push(CodeSpan {
        kind,
        text: text.to_string(),
    });
}

fn tokenize_line(lang: CodeLanguage, line: &str, in_block_comment: &mut bool) -> Vec<CodeSpan> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut spans: Vec<CodeSpan> = Vec::new();

    let supports_c_block = matches!(
        lang,
        CodeLanguage::Rust
            | CodeLanguage::JsTs
            | CodeLanguage::Go
            | CodeLanguage::CFamily
            | CodeLanguage::Json
            | CodeLanguage::Css
            | CodeLanguage::Sql
    );
    let supports_slash_line = matches!(
        lang,
        CodeLanguage::Rust
            | CodeLanguage::JsTs
            | CodeLanguage::Go
            | CodeLanguage::CFamily
            | CodeLanguage::Json
    );
    let supports_hash_line = matches!(
        lang,
        CodeLanguage::Python | CodeLanguage::TomlIni | CodeLanguage::Yaml | CodeLanguage::Shell
    );

    while i < len {
        if *in_block_comment {
            if let Some(rel) = line[i..].find("*/") {
                let end = i + rel + 2;
                push_span(&mut spans, CodeTokenKind::Comment, &line[i..end]);
                i = end;
                *in_block_comment = false;
            } else {
                push_span(&mut spans, CodeTokenKind::Comment, &line[i..]);
                break;
            }
            continue;
        }

        // Line comments: `//`, `#`, `--` (SQL), `;` (INI)
        if supports_slash_line && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            push_span(&mut spans, CodeTokenKind::Comment, &line[i..]);
            break;
        }
        if supports_hash_line && bytes[i] == b'#' {
            push_span(&mut spans, CodeTokenKind::Comment, &line[i..]);
            break;
        }
        if lang == CodeLanguage::Sql && i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            push_span(&mut spans, CodeTokenKind::Comment, &line[i..]);
            break;
        }
        if lang == CodeLanguage::TomlIni && bytes[i] == b';' {
            push_span(&mut spans, CodeTokenKind::Comment, &line[i..]);
            break;
        }
        if lang == CodeLanguage::Markup && line[i..].starts_with("<!--") {
            let end = line[i..].find("-->").map_or(len, |rel| i + rel + 3);
            push_span(&mut spans, CodeTokenKind::Comment, &line[i..end]);
            i = end;
            continue;
        }

        // Block comment start `/*`
        if supports_c_block && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            if let Some(rel) = line[i + 2..].find("*/") {
                let end = i + 2 + rel + 2;
                push_span(&mut spans, CodeTokenKind::Comment, &line[i..end]);
                i = end;
            } else {
                push_span(&mut spans, CodeTokenKind::Comment, &line[i..]);
                *in_block_comment = true;
                break;
            }
            continue;
        }

        // Rust attributes `#[...]` / `#![...]` or TOML `[section]` headers
        if lang == CodeLanguage::Rust
            && bytes[i] == b'#'
            && i + 1 < len
            && (bytes[i + 1] == b'['
                || (bytes[i + 1] == b'!' && i + 2 < len && bytes[i + 2] == b'['))
        {
            let end = line[i..].find(']').map_or(len, |rel| i + rel + 1);
            push_span(&mut spans, CodeTokenKind::Attribute, &line[i..end]);
            i = end;
            continue;
        }
        if lang == CodeLanguage::TomlIni && i == 0 && bytes[i] == b'[' {
            let end = line[i..].find(']').map_or(len, |rel| i + rel + 1);
            push_span(&mut spans, CodeTokenKind::Attribute, &line[i..end]);
            i = end;
            continue;
        }

        // Python/Java/TS decorators `@name`
        if matches!(
            lang,
            CodeLanguage::Python | CodeLanguage::JsTs | CodeLanguage::CFamily
        ) && bytes[i] == b'@'
        {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            push_span(&mut spans, CodeTokenKind::Attribute, &line[start..i]);
            continue;
        }

        // Quoted strings `"..."`, `'...'`, `` `...` ``
        if bytes[i] == b'"'
            || (bytes[i] == b'\'' && lang != CodeLanguage::Rust)
            || (bytes[i] == b'`'
                && matches!(
                    lang,
                    CodeLanguage::JsTs | CodeLanguage::Go | CodeLanguage::Shell
                ))
        {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            // JSON object key check: `"key":`
            let mut look = i;
            while look < len && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let kind = if lang == CodeLanguage::Json && look < len && bytes[look] == b':' {
                CodeTokenKind::Key
            } else {
                CodeTokenKind::String
            };
            push_span(&mut spans, kind, &line[start..i]);
            continue;
        }

        // Rust char literal or lifetime (`'a` / `'x'`)
        if lang == CodeLanguage::Rust && bytes[i] == b'\'' {
            let start = i;
            if i + 2 < len && bytes[i + 1] == b'\\' {
                let mut end = i + 2;
                while end < len && bytes[end] != b'\'' {
                    end += 1;
                }
                if end < len {
                    end += 1;
                }
                push_span(&mut spans, CodeTokenKind::String, &line[start..end]);
                i = end;
                continue;
            }
            if i + 2 < len && bytes[i + 2] == b'\'' {
                push_span(&mut spans, CodeTokenKind::String, &line[start..i + 3]);
                i += 3;
                continue;
            }
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            push_span(&mut spans, CodeTokenKind::Attribute, &line[start..i]);
            continue;
        }

        // Markup tags `<tag` / `</tag>`
        if lang == CodeLanguage::Markup && bytes[i] == b'<' {
            let start = i;
            i += 1;
            if i < len && bytes[i] == b'/' {
                i += 1;
            }
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':'))
            {
                i += 1;
            }
            push_span(&mut spans, CodeTokenKind::Keyword, &line[start..i]);
            continue;
        }

        // Numeric literals
        if bytes[i].is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'.')) {
                i += 1;
            }
            push_span(&mut spans, CodeTokenKind::Number, &line[start..i]);
            continue;
        }

        // Identifiers, keywords, types, and TOML/YAML keys
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b'$' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-')) {
                if bytes[i] == b'-'
                    && !matches!(
                        lang,
                        CodeLanguage::Yaml | CodeLanguage::Css | CodeLanguage::TomlIni
                    )
                {
                    break;
                }
                i += 1;
            }
            let word = &line[start..i];
            let mut look = i;
            while look < len && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let kind = if matches!(
                lang,
                CodeLanguage::TomlIni | CodeLanguage::Yaml | CodeLanguage::Css
            ) && look < len
                && matches!(bytes[look], b'=' | b':')
            {
                CodeTokenKind::Key
            } else if is_keyword(lang, word) {
                CodeTokenKind::Keyword
            } else if is_type_name(lang, word) {
                CodeTokenKind::Type
            } else {
                CodeTokenKind::Plain
            };
            push_span(&mut spans, kind, word);
            continue;
        }

        // Advance one UTF-8 scalar cleanly.
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        push_span(&mut spans, CodeTokenKind::Plain, &line[i..i + ch_len]);
        i += ch_len;
    }

    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_rust_json_and_multiline_block_comments() {
        let rust_src = "#[inline]\npub fn add(a: u32) -> u32 {\n    /* block\n       comment */\n    a + 42 // trailing\n}";
        let lines = highlight_code_lines(CodeLanguage::Rust, rust_src, 32);
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0][0].kind, CodeTokenKind::Attribute);
        assert!(
            lines[1]
                .iter()
                .any(|s| s.kind == CodeTokenKind::Keyword && s.text == "pub")
        );
        assert!(
            lines[1]
                .iter()
                .any(|s| s.kind == CodeTokenKind::Type && s.text == "u32")
        );
        assert!(lines[2].iter().any(|s| s.kind == CodeTokenKind::Comment));
        assert!(lines[3].iter().any(|s| s.kind == CodeTokenKind::Comment));
        assert!(
            lines[4]
                .iter()
                .any(|s| s.kind == CodeTokenKind::Number && s.text == "42")
        );
        assert!(lines[4].iter().any(|s| s.kind == CodeTokenKind::Comment));

        let json_src = "{\"version\": 1, \"ok\": true}";
        let jlines = highlight_code_lines(CodeLanguage::Json, json_src, 8);
        assert!(
            jlines[0]
                .iter()
                .any(|s| s.kind == CodeTokenKind::Key && s.text == "\"version\"")
        );
        assert!(
            jlines[0]
                .iter()
                .any(|s| s.kind == CodeTokenKind::Number && s.text == "1")
        );
        assert!(
            jlines[0]
                .iter()
                .any(|s| s.kind == CodeTokenKind::Keyword && s.text == "true")
        );
    }
}
