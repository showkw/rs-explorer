//! Window-client drop-zone hit-testing, cached in-process drag snapshots, and cyclic self-drop guards.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::OleDropEffect;
#[cfg(windows)]
use crate::ShellError;

#[cfg(windows)]
pub(crate) struct OleInitGuard(bool);

#[cfg(windows)]
impl OleInitGuard {
    pub(crate) fn init() -> Result<Self, ShellError> {
        use windows::Win32::System::Ole::OleInitialize;
        // SAFETY: Initializes OLE on this STA thread; both `S_OK` and `S_FALSE` return `Ok(())`
        // and require a matching `OleUninitialize` call on drop.
        unsafe { OleInitialize(None) }
            .map(|()| Self(true))
            .map_err(|e| ShellError::Windows(format!("初始化 OLE 拖拽环境失败: {e}")))
    }
}

#[cfg(windows)]
impl Drop for OleInitGuard {
    fn drop(&mut self) {
        if self.0 {
            use windows::Win32::System::Ole::OleUninitialize;
            // SAFETY: Balances the successful `OleInitialize` on the same STA thread.
            unsafe { OleUninitialize() };
        }
    }
}

/// Logical client-coordinate drop target rectangle painted by a visible folder, drive, sidebar
/// entry, breadcrumb segment, or open directory tab (clipped to its visible scroll/mask viewport).
#[derive(Debug, Clone, PartialEq)]
pub struct OleDropZone {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub target_dir: PathBuf,
}

/// Snapshot of a window's active writable directory and visible sub-target drop zones.
#[derive(Debug, Default, Clone)]
pub struct DropTargetLayout {
    pub default_dir: Option<PathBuf>,
    pub scale_factor: f32,
    pub zones: Vec<OleDropZone>,
}

/// Pre-normalized immutable snapshot of the active in-process drag sources so `DragOver` hover
/// checks run with zero per-item string allocations even when dragging thousands of files.
#[derive(Debug)]
pub(crate) struct InternalDragSnapshot {
    pub(crate) first_volume_key: Option<String>,
    entries: Vec<(String, Option<String>)>,
}

impl InternalDragSnapshot {
    fn from_paths(paths: &[PathBuf]) -> Self {
        let first_volume_key = paths.first().and_then(|p| lexical_volume_key(p));
        let entries = paths
            .iter()
            .map(|p| {
                let src = normalize_cmp_path(p);
                let parent = p.parent().map(normalize_cmp_path);
                (src, parent)
            })
            .collect();
        Self {
            first_volume_key,
            entries,
        }
    }

    pub(crate) fn same_volume_as(&self, target_dir: &Path) -> bool {
        match (&self.first_volume_key, lexical_volume_key(target_dir)) {
            (Some(a), Some(b)) => *a == b,
            _ => false,
        }
    }

    pub(crate) fn is_valid_destination(&self, target_dir: &Path, effect: OleDropEffect) -> bool {
        if self.entries.is_empty() || effect == OleDropEffect::None {
            return false;
        }
        let target_norm = normalize_cmp_path(target_dir);
        if target_norm.is_empty() {
            return false;
        }
        for (src_norm, parent_norm) in &self.entries {
            if !is_pair_valid(src_norm, parent_norm.as_deref(), &target_norm, effect) {
                return false;
            }
        }
        true
    }
}

static ACTIVE_INTERNAL_DRAG: Mutex<Option<Arc<InternalDragSnapshot>>> = Mutex::new(None);

/// RAII guard publishing the pre-normalized paths currently dragged out of an `rs-explorer` window
/// so same-process targets compute native same-volume Move vs Copy defaults in O(1) without `GetData`.
pub(crate) struct InternalDragGuard;

impl InternalDragGuard {
    pub(crate) fn enter(paths: &[PathBuf]) -> Self {
        let snap = Arc::new(InternalDragSnapshot::from_paths(paths));
        *ACTIVE_INTERNAL_DRAG
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(snap);
        Self
    }
}

impl Drop for InternalDragGuard {
    fn drop(&mut self) {
        *ACTIVE_INTERNAL_DRAG
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub(crate) fn active_internal_drag() -> Option<Arc<InternalDragSnapshot>> {
    ACTIVE_INTERNAL_DRAG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(Arc::clone)
}

/// Resolve the effective target directory at logical window-client coordinates `(client_x, client_y)`.
/// Checks specific painted sub-zones (subfolders, sidebar items, breadcrumbs, tabs) in reverse
/// paint order before falling back to the window's active directory (`default_dir`).
#[must_use]
pub fn resolve_drop_target_dir(
    layout: &DropTargetLayout,
    client_x: f32,
    client_y: f32,
) -> Option<PathBuf> {
    if client_x.is_finite() && client_y.is_finite() {
        for zone in layout.zones.iter().rev() {
            if client_x >= zone.left
                && client_x <= zone.right
                && client_y >= zone.top
                && client_y <= zone.bottom
            {
                return Some(zone.target_dir.clone());
            }
        }
    }
    layout.default_dir.clone()
}

/// Lexical path canonicalizer handling `\\?\UNC\`, `\\?\`, `/`, redundant separators, `.` / `..`,
/// and full Unicode lowercase folding (zero filesystem I/O, safe for hot `DragOver` hover loops).
pub(crate) fn normalize_cmp_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    let (is_unc, rest) = if let Some(r) = trimmed
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| trimmed.strip_prefix(r"\\.\UNC\"))
    {
        (true, r)
    } else if let Some(r) = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\\.\"))
    {
        (false, r)
    } else if let Some(r) = trimmed
        .strip_prefix(r"\\")
        .or_else(|| trimmed.strip_prefix("//"))
    {
        (true, r)
    } else {
        (false, trimmed)
    };

    let unified = rest.replace('/', "\\");
    let mut stack: Vec<&str> = Vec::new();
    let mut drive_prefix: Option<String> = None;
    let mut parts = unified.split('\\').filter(|s| !s.is_empty());

    if is_unc {
        let Some(server) = parts.next() else {
            return String::new();
        };
        let Some(share) = parts.next() else {
            return String::new();
        };
        drive_prefix = Some(format!(
            "\\\\{}\\{}",
            server.to_lowercase(),
            share.to_lowercase()
        ));
    } else if let Some(first) = parts.next() {
        let b = first.as_bytes();
        if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            drive_prefix = Some(format!("{}:", (b[0] as char).to_ascii_lowercase()));
        } else if first != "." && first != ".." {
            stack.push(first);
        }
    }

    for seg in parts {
        match seg {
            "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }

    if let Some(prefix) = drive_prefix {
        if stack.is_empty() {
            format!("{prefix}\\")
        } else {
            let tail: Vec<String> = stack.into_iter().map(str::to_lowercase).collect();
            format!("{prefix}\\{}", tail.join("\\"))
        }
    } else {
        stack
            .into_iter()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join("\\")
    }
}

fn is_pair_valid(
    src_norm: &str,
    parent_norm: Option<&str>,
    target_norm: &str,
    effect: OleDropEffect,
) -> bool {
    if src_norm.is_empty() || target_norm == src_norm {
        return false;
    }
    if src_norm.ends_with('\\') {
        if target_norm.starts_with(src_norm) {
            return false;
        }
    } else if target_norm.len() > src_norm.len()
        && target_norm.starts_with(src_norm)
        && target_norm.as_bytes()[src_norm.len()] == b'\\'
    {
        return false;
    }
    !(effect == OleDropEffect::Move && parent_norm == Some(target_norm))
}

/// Pure lexical validation used on both hover and drop paths (zero disk I/O):
/// - Rejects dropping any folder onto itself or inside its own subtree (prevents cyclic corruption).
/// - Rejects moving items into the exact directory they already live in (Copy/Link remains allowed).
#[must_use]
pub fn is_valid_drop_destination(
    sources: &[PathBuf],
    target_dir: &Path,
    effect: OleDropEffect,
) -> bool {
    if sources.is_empty() || effect == OleDropEffect::None {
        return false;
    }
    let target_norm = normalize_cmp_path(target_dir);
    if target_norm.is_empty() {
        return false;
    }
    for src in sources {
        let src_norm = normalize_cmp_path(src);
        let parent_norm = src.parent().map(normalize_cmp_path);
        if !is_pair_valid(&src_norm, parent_norm.as_deref(), &target_norm, effect) {
            return false;
        }
    }
    true
}

/// Strict drop-execution validation combining lexical checks with real filesystem `canonicalize`
/// so NTFS Junctions, symlinks, and 8.3 short names can never bypass cyclic self-drop defenses.
/// Fails closed if `target_dir` cannot be canonicalized, is not a directory, or any source fails.
#[must_use]
pub fn is_valid_drop_destination_strict(
    sources: &[PathBuf],
    target_dir: &Path,
    effect: OleDropEffect,
) -> bool {
    if !is_valid_drop_destination(sources, target_dir, effect) {
        return false;
    }
    let Ok(canon_target) = std::fs::canonicalize(target_dir) else {
        return false;
    };
    if !canon_target.is_dir() {
        return false;
    }
    let target_norm = normalize_cmp_path(&canon_target);
    for src in sources {
        let Ok(canon_src) = std::fs::canonicalize(src) else {
            return false;
        };
        let src_norm = normalize_cmp_path(&canon_src);
        let parent_norm = canon_src.parent().map(normalize_cmp_path);
        if !is_pair_valid(&src_norm, parent_norm.as_deref(), &target_norm, effect) {
            return false;
        }
    }
    true
}

/// Pure lexical volume comparison with zero filesystem I/O.
/// Recognizes drive-letter roots (`C:\...`, `\\?\C:\...`) and UNC shares (`\\server\share\...`).
#[must_use]
pub fn same_volume_lexical(a: &Path, b: &Path) -> bool {
    match (lexical_volume_key(a), lexical_volume_key(b)) {
        (Some(va), Some(vb)) => va == vb,
        _ => false,
    }
}

fn lexical_volume_key(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| trimmed.strip_prefix(r"\\.\UNC\"))
    {
        return unc_share_key(rest);
    }
    let normalized = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\\.\"))
        .unwrap_or(trimmed);

    if let Some(rest) = normalized.strip_prefix(r"\\") {
        return unc_share_key(rest);
    }

    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(format!("{}:", (bytes[0] as char).to_ascii_lowercase()));
    }
    None
}

fn unc_share_key(after_slashes: &str) -> Option<String> {
    let mut parts = after_slashes
        .split(['\\', '/'])
        .filter(|segment| !segment.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    Some(format!(
        "\\\\{}\\{}",
        server.to_lowercase(),
        share.to_lowercase()
    ))
}

#[cfg(windows)]
pub(crate) fn screen_to_logical_client(
    hwnd: windows::Win32::Foundation::HWND,
    screen_x: i32,
    screen_y: i32,
    scale_factor: f32,
) -> Option<(f32, f32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ScreenToClient;

    let mut pt = POINT {
        x: screen_x,
        y: screen_y,
    };
    // SAFETY: `hwnd` is a valid top-level window registered with `RegisterDragDrop`.
    if !unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
        return None;
    }
    let scale = if scale_factor.is_finite() && scale_factor >= 0.5 {
        scale_factor
    } else {
        1.0
    };
    Some((pt.x as f32 / scale, pt.y as f32 / scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_topmost_drop_zone_and_falls_back_to_active_dir() {
        let layout = DropTargetLayout {
            default_dir: Some(PathBuf::from(r"D:\Work")),
            scale_factor: 1.5,
            zones: vec![
                OleDropZone {
                    left: 240.0,
                    top: 120.0,
                    right: 520.0,
                    bottom: 150.0,
                    target_dir: PathBuf::from(r"D:\Work\SubA"),
                },
                OleDropZone {
                    left: 10.0,
                    top: 100.0,
                    right: 200.0,
                    bottom: 128.0,
                    target_dir: PathBuf::from(r"C:\Users\Contoso\Desktop"),
                },
            ],
        };
        assert_eq!(
            resolve_drop_target_dir(&layout, 300.0, 130.0),
            Some(PathBuf::from(r"D:\Work\SubA"))
        );
        assert_eq!(
            resolve_drop_target_dir(&layout, 80.0, 110.0),
            Some(PathBuf::from(r"C:\Users\Contoso\Desktop"))
        );
        assert_eq!(
            resolve_drop_target_dir(&layout, 400.0, 300.0),
            Some(PathBuf::from(r"D:\Work"))
        );
    }

    #[test]
    fn rejects_cyclic_self_drop_dotdot_unicode_unc_and_same_parent_move() {
        let folder = vec![PathBuf::from(r"D:\Work\Docs")];
        assert!(!is_valid_drop_destination(
            &folder,
            Path::new(r"D:\Work\Docs"),
            OleDropEffect::Move
        ));
        assert!(!is_valid_drop_destination(
            &folder,
            Path::new(r"D:\Work\Docs\Nested"),
            OleDropEffect::Copy
        ));
        // `..` collapse must not bypass self-drop guard!
        assert!(!is_valid_drop_destination(
            &folder,
            Path::new(r"D:\Work\Other\..\Docs\Sub"),
            OleDropEffect::Link
        ));
        // `\\?\UNC\` extended UNC path must normalize identically to `\\srv\share`.
        assert!(!is_valid_drop_destination(
            &[PathBuf::from(r"\\?\UNC\Srv\Share\Dir")],
            Path::new(r"\\srv\share\dir\child"),
            OleDropEffect::Move
        ));
        // Unicode case folding (`Ä` / `ä`).
        assert!(!is_valid_drop_destination(
            &[PathBuf::from(r"D:\Äpfel")],
            Path::new(r"D:\äpfel\Sub"),
            OleDropEffect::Copy
        ));
        // Prefix trap: `D:\Work\Docs2` is NOT a child of `D:\Work\Docs`.
        assert!(is_valid_drop_destination(
            &folder,
            Path::new(r"D:\Work\Docs2"),
            OleDropEffect::Move
        ));
        // Same-parent Move rejected; Ctrl+Copy into same parent allowed.
        assert!(!is_valid_drop_destination(
            &folder,
            Path::new(r"D:\Work"),
            OleDropEffect::Move
        ));
        assert!(is_valid_drop_destination(
            &folder,
            Path::new(r"D:\Work"),
            OleDropEffect::Copy
        ));
    }

    #[test]
    fn strict_drop_validation_fails_closed_for_missing_or_non_dir_paths() {
        let root = std::env::temp_dir().join(format!("rs_exp_drop_strict_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dest = root.join("dest");
        std::fs::create_dir_all(&dest).expect("mkdir dest");
        let src_file = root.join("sample.txt");
        std::fs::write(&src_file, b"ok").expect("write sample");

        assert!(is_valid_drop_destination_strict(
            std::slice::from_ref(&src_file),
            &dest,
            OleDropEffect::Move
        ));
        assert!(!is_valid_drop_destination_strict(
            std::slice::from_ref(&src_file),
            &root.join("missing_dir"),
            OleDropEffect::Copy
        ));
        assert!(!is_valid_drop_destination_strict(
            std::slice::from_ref(&src_file),
            &src_file,
            OleDropEffect::Copy
        ));
        assert!(!is_valid_drop_destination_strict(
            &[root.join("missing_src.txt")],
            &dest,
            OleDropEffect::Copy
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}
