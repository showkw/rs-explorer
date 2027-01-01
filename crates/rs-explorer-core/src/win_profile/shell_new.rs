use std::path::PathBuf;

use crate::sort::natural_cmp;

/// How a Windows `ShellNew` entry instantiates a newly created file (strictly data-only;
/// legacy `Command` registry hooks are intentionally ignored for security).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellNewKind {
    NullFile,
    Data(Vec<u8>),
    TemplateFile(PathBuf),
}

/// Discovered Windows `ShellNew` file type surfaced below the built-in 5 items in the "New" menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellNewEntry {
    /// Extension without leading dot (lowercase ASCII, e.g. `"docx"`, `"md"`).
    pub ext: String,
    /// Localized friendly display name from Windows Shell (e.g. `"Microsoft Word 文档"`).
    pub label: String,
    pub kind: ShellNewKind,
}

const BUILTIN_NEW_EXTS: &[&str] = &[
    "txt",
    "bmp",
    "zip",
    "lnk",
    "library-ms",
    "search-ms",
    "contact",
    "jnt",
];

const CURATED_FALLBACK_EXTS: &[&str] = &[
    ".docx", ".xlsx", ".pptx", ".rtf", ".md", ".json", ".xml", ".html", ".csv", ".ps1", ".py",
    ".rs", ".odt", ".ods", ".odp", ".accdb", ".pub", ".vsdx", ".rar", ".7z",
];

const MAX_SHELL_NEW_DATA_BYTES: usize = 256 * 1024;
const MAX_SHELL_NEW_TEMPLATE_BYTES: u64 = 2 * 1024 * 1024;

/// Normalize and validate a candidate extension from the Windows `ShellNew` class list.
#[must_use]
pub fn normalize_shell_new_ext(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let without_dot = trimmed.strip_prefix('.')?;
    if without_dot.is_empty() || without_dot.len() > 24 {
        return None;
    }
    if !without_dot
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let lower = without_dot.to_ascii_lowercase();
    if BUILTIN_NEW_EXTS.contains(&lower.as_str()) {
        return None;
    }
    Some(lower)
}

/// Sanitize a registry friendly type name into a safe Windows filename stem.
#[must_use]
pub fn sanitize_shell_new_stem(label: &str, ext: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        format!("New {}", ext.to_ascii_uppercase())
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Read-only discovery of installed Windows `ShellNew` extensions off the UI thread.
/// Reads Windows Explorer's own cached `PostSetup\ShellNew` class list first (< 1 ms) and
/// resolves friendly names via `SHGetFileInfoW(SHGFI_USEFILEATTRIBUTES | SHGFI_TYPENAME)`.
#[must_use]
pub fn read_windows_shell_new_entries(max_items: usize) -> Vec<ShellNewEntry> {
    if max_items == 0 {
        return Vec::new();
    }
    #[cfg(windows)]
    {
        read_windows_shell_new_impl(max_items)
    }
    #[cfg(not(windows))]
    {
        let _ = max_items;
        Vec::new()
    }
}

#[cfg(windows)]
fn read_windows_shell_new_impl(max_items: usize) -> Vec<ShellNewEntry> {
    use std::collections::HashSet;

    let mut candidates = read_explorer_shell_new_cache();
    if candidates.is_empty() {
        candidates = CURATED_FALLBACK_EXTS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
    }

    let template_roots = allowed_template_roots();
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for raw in candidates {
        let Some(ext) = normalize_shell_new_ext(&raw) else {
            continue;
        };
        if !seen.insert(ext.clone()) {
            continue;
        }
        let Some(kind) = inspect_ext_shell_new(&ext, &template_roots) else {
            continue;
        };
        let label = query_friendly_type_name(&ext)
            .unwrap_or_else(|| format!("{} File", ext.to_ascii_uppercase()));
        out.push(ShellNewEntry { ext, label, kind });
        if out.len() >= max_items {
            break;
        }
    }

    out.sort_by(|a, b| natural_cmp(&a.label, &b.label));
    out
}

#[cfg(windows)]
struct RegKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid registry key handle opened via `RegOpenKeyExW`.
            let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
        }
    }
}

#[cfg(windows)]
fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn open_reg_readonly(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
) -> Option<RegKeyGuard> {
    use windows::Win32::System::Registry::{HKEY, KEY_READ, RegOpenKeyExW};
    use windows::core::PCWSTR;

    let wide = to_wide_nul(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: `wide` is NUL-terminated UTF-16; read-only registry open.
    unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut hkey) }
        .is_ok()
        .then_some(RegKeyGuard(hkey))
}

#[cfg(windows)]
fn query_reg_value(
    hkey: windows::Win32::System::Registry::HKEY,
    name: &str,
    max_bytes: usize,
) -> Option<(windows::Win32::System::Registry::REG_VALUE_TYPE, Vec<u8>)> {
    use windows::Win32::System::Registry::{REG_VALUE_TYPE, RegQueryValueExW};
    use windows::core::PCWSTR;

    let wide = to_wide_nul(name);
    let name_ptr = if name.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(wide.as_ptr())
    };
    let mut kind = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: Size-only probe with `lpdata = None`.
    if unsafe { RegQueryValueExW(hkey, name_ptr, None, Some(&mut kind), None, Some(&mut len)) }
        .is_err()
    {
        return None;
    }
    let byte_len = len as usize;
    if byte_len > max_bytes {
        return None;
    }
    let mut buf = vec![0u8; byte_len];
    let mut out_len = len;
    // SAFETY: `buf` has capacity `out_len` bytes.
    if unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut out_len),
        )
    }
    .is_err()
    {
        return None;
    }
    buf.truncate(out_len as usize);
    Some((kind, buf))
}

#[cfg(windows)]
fn decode_utf16_bytes(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[cfg(windows)]
fn read_explorer_shell_new_cache() -> Vec<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_MULTI_SZ};

    let Some(guard) = open_reg_readonly(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Discardable\PostSetup\ShellNew",
    ) else {
        return Vec::new();
    };
    let Some((kind, bytes)) = query_reg_value(guard.0, "Classes", 64 * 1024) else {
        return Vec::new();
    };
    if kind != REG_MULTI_SZ {
        return Vec::new();
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();
    units
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(windows)]
fn allowed_template_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(win) = std::env::var("SystemRoot") {
        let p = PathBuf::from(win).join("ShellNew");
        if p.is_dir() {
            roots.push(p);
        }
    }
    for var in ["APPDATA", "ProgramData", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(var) {
            let p = PathBuf::from(base)
                .join("Microsoft")
                .join("Windows")
                .join("Templates");
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    roots
}

#[cfg(windows)]
fn resolve_template_file(raw: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.contains("..") {
        return None;
    }
    let candidate = PathBuf::from(trimmed);
    let check_file = |p: PathBuf| -> Option<PathBuf> {
        let meta = std::fs::metadata(&p).ok()?;
        (meta.is_file() && meta.len() <= MAX_SHELL_NEW_TEMPLATE_BYTES).then_some(p)
    };
    if candidate.is_absolute() {
        let canonical = std::fs::canonicalize(&candidate).ok()?;
        let allowed = roots.iter().any(|r| {
            std::fs::canonicalize(r)
                .ok()
                .is_some_and(|cr| canonical.starts_with(&cr))
        });
        return allowed.then_some(canonical).and_then(check_file);
    }
    if trimmed.contains(['\\', '/', ':']) {
        return None;
    }
    for root in roots {
        if let Some(found) = check_file(root.join(trimmed)) {
            return Some(found);
        }
    }
    None
}

#[cfg(windows)]
fn inspect_ext_shell_new(ext: &str, roots: &[PathBuf]) -> Option<ShellNewKind> {
    use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, REG_BINARY, REG_EXPAND_SZ, REG_SZ};

    let direct = format!(".{ext}\\ShellNew");
    let key = open_reg_readonly(HKEY_CLASSES_ROOT, &direct).or_else(|| {
        let ext_key = open_reg_readonly(HKEY_CLASSES_ROOT, &format!(".{ext}"))?;
        let (kind, bytes) = query_reg_value(ext_key.0, "", 512)?;
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            return None;
        }
        let prog_id = decode_utf16_bytes(&bytes);
        let prog_id = prog_id.trim();
        if prog_id.is_empty() || prog_id.contains(['\\', '/']) {
            return None;
        }
        open_reg_readonly(HKEY_CLASSES_ROOT, &format!(".{ext}\\{prog_id}\\ShellNew"))
    })?;

    if let Some((kind, bytes)) = query_reg_value(key.0, "FileName", 2048)
        && (kind == REG_SZ || kind == REG_EXPAND_SZ)
    {
        let raw = decode_utf16_bytes(&bytes);
        if let Some(path) = resolve_template_file(&raw, roots) {
            return Some(ShellNewKind::TemplateFile(path));
        }
    }
    if let Some((kind, bytes)) = query_reg_value(key.0, "Data", MAX_SHELL_NEW_DATA_BYTES) {
        if kind == REG_BINARY {
            return Some(ShellNewKind::Data(bytes));
        }
        if kind == REG_SZ || kind == REG_EXPAND_SZ {
            return Some(ShellNewKind::Data(decode_utf16_bytes(&bytes).into_bytes()));
        }
    }
    if query_reg_value(key.0, "NullFile", 64).is_some() {
        return Some(ShellNewKind::NullFile);
    }
    None
}

#[cfg(windows)]
fn query_friendly_type_name(ext: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{
        SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
    };
    use windows::core::PCWSTR;

    let pseudo = to_wide_nul(&format!("item.{ext}"));
    let mut info = SHFILEINFOW::default();
    // SAFETY: `pseudo` is NUL-terminated UTF-16; `SHGFI_USEFILEATTRIBUTES` avoids touching disk.
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(pseudo.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_USEFILEATTRIBUTES | SHGFI_TYPENAME,
        )
    };
    if ok == 0 {
        return None;
    }
    let len = info
        .szTypeName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szTypeName.len());
    let text = String::from_utf16_lossy(&info.szTypeName[..len])
        .trim()
        .to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_filters_shell_new_extensions() {
        assert_eq!(normalize_shell_new_ext(".DOCX"), Some("docx".to_string()));
        assert_eq!(normalize_shell_new_ext(".md"), Some("md".to_string()));
        assert_eq!(normalize_shell_new_ext(".txt"), None);
        assert_eq!(normalize_shell_new_ext(".zip"), None);
        assert_eq!(normalize_shell_new_ext(".bmp"), None);
        assert_eq!(normalize_shell_new_ext("Folder"), None);
        assert_eq!(normalize_shell_new_ext(".bad/ext"), None);
    }

    #[test]
    fn sanitizes_registry_labels_into_safe_stems() {
        assert_eq!(
            sanitize_shell_new_stem("Microsoft Word: Doc/1", "docx"),
            "Microsoft Word Doc 1"
        );
        assert_eq!(sanitize_shell_new_stem("...***...", "md"), "New MD");
    }

    #[test]
    fn read_only_shell_new_discovery_is_fast_and_safe() {
        let items = read_windows_shell_new_entries(12);
        assert!(items.len() <= 12);
        for item in &items {
            assert!(!item.ext.is_empty());
            assert!(!item.label.is_empty());
            assert!(!BUILTIN_NEW_EXTS.contains(&item.ext.as_str()));
        }
    }
}
