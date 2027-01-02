use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::i18n::current_strings;

const MAX_LIBRARY_FILE_BYTES: u64 = 256 * 1024;

/// Read-only snapshot of a native Windows Library (`*.library-ms`) preserving all backing folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsLibrary {
    pub name: String,
    pub file_path: PathBuf,
    pub folders: Vec<PathBuf>,
    pub primary_folder: PathBuf,
}

/// Read-only check of Windows Folder Options -> Navigation Pane -> "Show libraries"
/// (`HKCU\Software\Classes\CLSID\{031E4825-7B94-4dc3-B131-E946B44C8DD5}\System.IsPinnedToNameSpaceTree`).
#[cfg(windows)]
#[must_use]
pub fn read_windows_show_libraries_pref() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::w;

    let mut hkey = HKEY::default();
    let subkey = w!(r"Software\Classes\CLSID\{031E4825-7B94-4dc3-B131-E946B44C8DD5}");
    // SAFETY: Strictly read-only registry query on current user's Libraries namespace pin flag.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return false;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut val = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: `hkey` is open and `val` has 4 writable stack bytes matching `len`.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            w!("System.IsPinnedToNameSpaceTree"),
            None,
            Some(&mut kind),
            Some((&mut val as *mut u32).cast::<u8>()),
            Some(&mut len),
        )
    };
    // SAFETY: Closes registry handle opened above.
    let _ = unsafe { RegCloseKey(hkey) };
    status.is_ok() && kind == REG_DWORD && val != 0
}

#[cfg(not(windows))]
#[must_use]
pub fn read_windows_show_libraries_pref() -> bool {
    false
}

/// Strictly read-only enumeration of the user's native Windows Libraries from
/// `%APPDATA%\Microsoft\Windows\Libraries\*.library-ms`.
#[must_use]
pub fn read_windows_libraries() -> Vec<WindowsLibrary> {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let lib_dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Libraries");
    let Ok(rd) = std::fs::read_dir(&lib_dir) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("library-ms"))
        {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut raw = Vec::new();
        if file
            .take(MAX_LIBRARY_FILE_BYTES + 1)
            .read_to_end(&mut raw)
            .is_err()
            || raw.len() as u64 > MAX_LIBRARY_FILE_BYTES
        {
            continue;
        }
        let xml = decode_xml_text(&raw);
        let fallback_name = path.file_stem().map_or_else(
            || "Library".to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
        if let Some(lib) = parse_library_xml(&xml, &path, &fallback_name) {
            out.push(lib);
        }
    }

    out.sort_by(|a, b| {
        library_sort_rank(&a.file_path)
            .cmp(&library_sort_rank(&b.file_path))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Strictly read-only resolution of Windows native Favorites links in `%USERPROFILE%\Links\*.lnk`,
/// preserving `(target_path, is_dir)` off the UI thread so clicking folder favorites navigates in-app.
#[must_use]
pub fn read_windows_links_favorites() -> Vec<(PathBuf, bool)> {
    #[cfg(windows)]
    {
        let Ok(profile) = std::env::var("USERPROFILE") else {
            return Vec::new();
        };
        let links_dir = PathBuf::from(profile).join("Links");
        let Ok(rd) = std::fs::read_dir(&links_dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                continue;
            }
            if let Some((target, is_dir)) = resolve_lnk_readonly(&p) {
                let key = target.to_string_lossy().to_ascii_lowercase();
                if seen.insert(key) {
                    out.push((target, is_dir));
                }
            }
        }
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn library_sort_rank(path: &Path) -> u8 {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match stem.as_str() {
        "documents" => 0,
        "pictures" => 1,
        "music" => 2,
        "videos" => 3,
        "savedpictures" | "cameraroll" => 4,
        _ => 10,
    }
}

pub(crate) fn decode_xml_text(raw: &[u8]) -> String {
    if raw.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let slice = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    String::from_utf8_lossy(slice).into_owned()
}

pub(crate) fn parse_library_xml(
    xml: &str,
    file_path: &Path,
    fallback_name: &str,
) -> Option<WindowsLibrary> {
    let raw_name = extract_tag_text(xml, "name").unwrap_or_else(|| fallback_name.to_string());
    let name = resolve_library_display_name(&raw_name, fallback_name);

    let mut folders = Vec::new();
    let mut seen = HashSet::new();
    let mut rest = xml;
    while let Some(open) = rest.find("<url>") {
        let after = &rest[open + 5..];
        let Some(close) = after.find("</url>") else {
            break;
        };
        let raw_url = unescape_xml(after[..close].trim());
        rest = &after[close + 6..];

        if let Some(resolved) = resolve_library_location_url(&raw_url) {
            let key = resolved.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                folders.push(resolved);
            }
        }
    }

    let primary_folder = folders.first()?.clone();
    Some(WindowsLibrary {
        name,
        file_path: file_path.to_path_buf(),
        folders,
        primary_folder,
    })
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open_pat = format!("<{tag}>");
    let close_pat = format!("</{tag}>");
    let start = xml.find(&open_pat)? + open_pat.len();
    let end = xml[start..].find(&close_pat)? + start;
    let text = unescape_xml(xml[start..end].trim());
    (!text.is_empty()).then_some(text)
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn resolve_library_display_name(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    if !trimmed.starts_with('@') {
        return trimmed.to_string();
    }
    // Map standard Windows shell32 library resource IDs to our live 7-language dictionary so
    // switching language in Settings updates library labels immediately without restart.
    let s = current_strings();
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("-34575") {
        return s.folder_documents.to_string();
    }
    if lower.contains("-34595") {
        return s.folder_pictures.to_string();
    }
    if lower.contains("-34584") {
        return s.folder_music.to_string();
    }
    if lower.contains("-34620") {
        return s.folder_videos.to_string();
    }
    fallback.to_string()
}

fn resolve_library_location_url(url: &str) -> Option<PathBuf> {
    if let Some(rest) = url.strip_prefix("knownfolder:") {
        let guid_str = rest.trim().trim_matches(|c| c == '{' || c == '}');
        return resolve_known_folder_guid(guid_str);
    }
    if let Some(rest) = url.strip_prefix("file:///") {
        let decoded = percent_decode_utf8(rest).replace('/', "\\");
        let p = PathBuf::from(decoded);
        return (!p.as_os_str().is_empty() && p.is_absolute()).then_some(p);
    }
    let p = PathBuf::from(url);
    (p.is_absolute()).then_some(p)
}

#[cfg(windows)]
fn resolve_known_folder_guid(guid_str: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    use windows::core::GUID;

    let guid = parse_guid(guid_str)?;
    // SAFETY: `SHGetKnownFolderPath` allocates a COM task-memory UTF-16 string freed below.
    let raw =
        unsafe { SHGetKnownFolderPath(&GUID::from_u128(guid), KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: Valid NUL-terminated UTF-16 string returned by Windows Shell.
    let text = unsafe { raw.to_string() }.ok();
    // SAFETY: Free COM task memory returned by `SHGetKnownFolderPath`.
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    text.filter(|s| !s.is_empty()).map(PathBuf::from)
}

#[cfg(not(windows))]
fn resolve_known_folder_guid(_guid_str: &str) -> Option<PathBuf> {
    None
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_guid(s: &str) -> Option<u128> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

#[cfg(windows)]
fn resolve_lnk_readonly(lnk_path: &Path) -> Option<(PathBuf, bool)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::{Interface, PCWSTR};

    // SAFETY: Ensure COM is initialized on the calling worker thread; paired with CoUninitialize.
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: Matches `CoInitializeEx` above.
                unsafe { CoUninitialize() };
            }
        }
    }
    let _g = Guard(com_ok);

    // SAFETY: Standard in-process COM instantiation of `ShellLink`.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let wide: Vec<u16> = lnk_path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: Read-only load of `.lnk` file.
    unsafe { persist.Load(PCWSTR(wide.as_ptr()), STGM_READ) }.ok()?;
    let mut buf = [0u16; 1024];
    // SAFETY: `buf` is valid writable UTF-16 buffer for `GetPath`.
    unsafe { link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32) }.ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let target = String::from_utf16_lossy(&buf[..len]);
    let p = PathBuf::from(target.trim());
    if p.as_os_str().is_empty() {
        return None;
    }
    let meta = std::fs::metadata(&p).ok()?;
    Some((p, meta.is_dir()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf8_and_utf16_library_ms_xml_cleanly() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<libraryDescription xmlns="http://schemas.microsoft.com/windows/2009/library">
  <name>Projects &amp; Docs</name>
  <searchConnectorDescriptionList>
    <searchConnectorDescription>
      <simpleLocation><url>C:\Contoso\Alpha</url></simpleLocation>
    </searchConnectorDescription>
    <searchConnectorDescription>
      <simpleLocation><url>D:\Contoso\Beta</url></simpleLocation>
    </searchConnectorDescription>
  </searchConnectorDescriptionList>
</libraryDescription>"#;

        let path = PathBuf::from(r"C:\Contoso\Projects.library-ms");
        let parsed = parse_library_xml(xml, &path, "Projects").expect("parsed library");
        assert_eq!(parsed.name, "Projects & Docs");
        assert_eq!(parsed.folders.len(), 2);
        assert_eq!(parsed.primary_folder, PathBuf::from(r"C:\Contoso\Alpha"));

        // Verify UTF-16LE BOM decoding round-trip & UTF-8 percent-decoded file:/// URIs.
        let mut u16_bytes = vec![0xFFu8, 0xFE];
        for unit in xml.encode_utf16() {
            u16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_xml_text(&u16_bytes), xml);
        assert_eq!(
            resolve_library_location_url("file:///C:/Contoso/%E6%96%87%E6%A1%A3%20%231"),
            Some(PathBuf::from(r"C:\Contoso\文档 #1"))
        );
    }
}
