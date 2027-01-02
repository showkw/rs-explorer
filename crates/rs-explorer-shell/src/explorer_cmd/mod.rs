//! Read-only discovery and STA invocation of modern Windows 11 MSIX/Appx `IExplorerCommand`
//! context menu verbs.

#[cfg(windows)]
mod discovery;

use std::path::PathBuf;

use crate::ShellError;

/// Upper bound on discovered modern Explorer command verbs per scan.
pub const MAX_DISCOVERED_VERBS: usize = 64;

/// Bitmask registration scope of a Windows 11 modern `IExplorerCommand` context menu verb.
/// Allows merging multiple registry roots (e.g., `*\shell` + `Directory\shell`) for the same CLSID
/// and strictly separates `AllFilesystemObjects` from `Directory\Background`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModernVerbScope(u8);

impl ModernVerbScope {
    pub const FILES: Self = Self(0b0001);
    pub const DIRECTORIES: Self = Self(0b0010);
    pub const BACKGROUND: Self = Self(0b0100);
    pub const FILESYSTEM_OBJECTS: Self = Self(0b0011);
    pub const ALL: Self = Self(0b0111);

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// Filter verb applicability against the COMPLETE selection set:
    /// - Background menu requires `BACKGROUND`.
    /// - Pure file selection requires `FILES`.
    /// - Pure directory selection requires `DIRECTORIES`.
    /// - Mixed file+directory selection requires BOTH `FILES` and `DIRECTORIES`.
    #[must_use]
    pub const fn matches_selection(
        self,
        is_background: bool,
        all_files: bool,
        all_dirs: bool,
    ) -> bool {
        if is_background {
            self.contains(Self::BACKGROUND)
        } else if all_files {
            self.contains(Self::FILES)
        } else if all_dirs {
            self.contains(Self::DIRECTORIES)
        } else {
            self.contains(Self::FILESYSTEM_OBJECTS)
        }
    }
}

impl Default for ModernVerbScope {
    fn default() -> Self {
        Self::ALL
    }
}

/// Discovered Windows 11 modern `IExplorerCommand` verb metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModernExplorerVerb {
    /// Canonical uppercase braced CLSID (`{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`).
    pub clsid: String,
    pub title: String,
    pub icon_spec: Option<String>,
    pub scope: ModernVerbScope,
}

/// Strictly validate `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` GUID syntax (exact length 38,
/// braces, hyphens at positions 9/14/19/24, and 32 ASCII hexadecimal digits).
#[must_use]
pub fn is_valid_braced_guid(clsid: &str) -> bool {
    let b = clsid.as_bytes();
    if b.len() != 38 || b[0] != b'{' || b[37] != b'}' {
        return false;
    }
    for (idx, &ch) in b.iter().enumerate().skip(1).take(36) {
        if matches!(idx, 9 | 14 | 19 | 24) {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// Validate and normalize a strict braced GUID into canonical uppercase form.
#[must_use]
pub fn normalize_braced_guid(clsid: &str) -> Option<String> {
    if !is_valid_braced_guid(clsid) {
        return None;
    }
    Some(clsid.to_ascii_uppercase())
}

/// Deduplicate candidate verbs by canonical uppercase braced CLSID while filtering invalid GUIDs
/// or empty titles and capping output to `max_verbs.min(MAX_DISCOVERED_VERBS)`.
#[must_use]
pub fn deduplicate_modern_verbs(
    verbs: Vec<ModernExplorerVerb>,
    max_verbs: usize,
) -> Vec<ModernExplorerVerb> {
    let cap = max_verbs.min(MAX_DISCOVERED_VERBS);
    if cap == 0 {
        return Vec::new();
    }
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut out: Vec<ModernExplorerVerb> = Vec::new();
    for verb in verbs {
        let Some(canonical) = normalize_braced_guid(&verb.clsid) else {
            continue;
        };
        if let Some(&idx) = seen.get(&canonical) {
            out[idx].scope = out[idx].scope.union(verb.scope);
            continue;
        }
        let title = verb.title.trim().to_string();
        if title.is_empty() {
            continue;
        }
        if out.len() >= cap {
            continue;
        }
        let icon_spec = verb
            .icon_spec
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        seen.insert(canonical.clone(), out.len());
        out.push(ModernExplorerVerb {
            clsid: canonical,
            title,
            icon_spec,
            scope: verb.scope,
        });
    }
    out
}

/// Strictly read-only discovery of installed Windows 11 modern `IExplorerCommand` registrations
/// (scanning `HKCU`/`HKLM\Software\Classes\DesktopFileExplorerCommand`, shell
/// `ExplorerCommandHandler` verb keys, and `PackagedCom\Package` in-proc command classes) with
/// bounded scan counts, wall-clock timeout, and CLSID deduplication.
#[must_use]
pub fn discover_modern_explorer_verbs(max_verbs: usize) -> Vec<ModernExplorerVerb> {
    let cap = max_verbs.min(MAX_DISCOVERED_VERBS);
    if cap == 0 {
        return Vec::new();
    }

    #[cfg(windows)]
    {
        discovery::discover_modern_explorer_verbs_impl(cap)
    }

    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Validate `clsid` strictly and invoke the target COM `IExplorerCommand` on the STA thread with
/// `SHCreateShellItemArrayFromIDLists` built from `paths`.
#[cfg(windows)]
pub fn invoke_modern_explorer_command(clsid: &str, paths: &[PathBuf]) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CLSIDFromString, CoCreateInstance, CoTaskMemFree,
    };
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ECS_DISABLED, ECS_HIDDEN, IExplorerCommand, SHCreateShellItemArrayFromIDLists,
        SHParseDisplayName,
    };
    use windows::core::PCWSTR;

    use crate::ops::to_utf16_nul;
    use crate::worker_guard::ComStaGuard;

    let canonical = normalize_braced_guid(clsid).ok_or_else(|| {
        ShellError::Validation(format!(
            "无效的 IExplorerCommand CLSID 格式 (要求 {{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}}): '{clsid}'"
        ))
    })?;
    if paths.is_empty() {
        return Err(ShellError::Validation("未提供任何目标路径".to_string()));
    }

    struct PidlGuard(*mut ITEMIDLIST);
    impl Drop for PidlGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: PIDL allocated by `SHParseDisplayName`, freed once via `CoTaskMemFree`.
                unsafe { CoTaskMemFree(Some(self.0.cast::<c_void>())) };
            }
        }
    }

    let _com = ComStaGuard::init();

    let clsid_w = discovery::to_wide_nul(&canonical);
    // SAFETY: `clsid_w` is NUL-terminated UTF-16 strictly validated as a braced GUID.
    let guid = unsafe { CLSIDFromString(PCWSTR(clsid_w.as_ptr())) }
        .map_err(|e| ShellError::Validation(format!("解析 CLSID 失败: {e}")))?;

    // SAFETY: Instantiates registered `IExplorerCommand` COM server on the STA thread.
    let cmd: IExplorerCommand =
        unsafe { CoCreateInstance(&guid, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER) }
            .map_err(|e| {
                ShellError::Windows(format!("创建 IExplorerCommand ({canonical}) 实例失败: {e}"))
            })?;

    let mut pidl_guards = Vec::with_capacity(paths.len());
    let mut raw_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
    for path in paths {
        let path_w = to_utf16_nul(path);
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `path_w` is NUL-terminated UTF-16; `pidl` receives an owned Shell PIDL.
        unsafe { SHParseDisplayName(PCWSTR(path_w.as_ptr()), None, &mut pidl, 0, None) }
            .map_err(|e| ShellError::Windows(format!("解析路径 '{}' 失败: {e}", path.display())))?;
        raw_pidls.push(pidl.cast_const());
        pidl_guards.push(PidlGuard(pidl));
    }

    // SAFETY: `raw_pidls` borrows from `pidl_guards`, which stays alive past this call.
    let item_array = unsafe { SHCreateShellItemArrayFromIDLists(&raw_pidls) }
        .map_err(|e| ShellError::Windows(format!("构建 IShellItemArray 失败: {e}")))?;

    // SAFETY: `cmd` and `item_array` are valid COM interfaces on this STA thread.
    if let Ok(state) = unsafe { cmd.GetState(&item_array, true) } {
        let disabled_or_hidden = (ECS_DISABLED.0 as u32) | (ECS_HIDDEN.0 as u32);
        if (state & disabled_or_hidden) != 0 {
            return Err(ShellError::Validation(format!(
                "现代扩展命令 {canonical} 当前处于禁用或隐藏状态"
            )));
        }
    }

    // SAFETY: `cmd` and `item_array` are valid COM interfaces; invokes the modern Explorer verb.
    unsafe { cmd.Invoke(&item_array, None) }
        .map_err(|e| ShellError::Windows(format!("执行 IExplorerCommand ({canonical}) 失败: {e}")))
}

#[cfg(not(windows))]
pub fn invoke_modern_explorer_command(clsid: &str, paths: &[PathBuf]) -> Result<(), ShellError> {
    if !is_valid_braced_guid(clsid) {
        return Err(ShellError::Validation(format!("无效的 CLSID: '{clsid}'")));
    }
    if paths.is_empty() {
        return Err(ShellError::Validation("未提供任何目标路径".to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn validates_strict_braced_guid_syntax() {
        assert!(is_valid_braced_guid(
            "{7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C40}"
        ));
        assert!(is_valid_braced_guid(
            "{7a9c3e21-4b6d-4f8a-9e2c-1d5f8b3a6c40}"
        ));
        assert_eq!(
            normalize_braced_guid("{7a9c3e21-4b6d-4f8a-9e2c-1d5f8b3a6c40}"),
            Some("{7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C40}".to_string())
        );

        for bad in [
            "",
            "7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C40",
            "{7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C4}",
            "{7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C400}",
            "{7A9C3E21_4B6D-4F8A-9E2C-1D5F8B3A6C40}",
            "{7A9C3E2G-4B6D-4F8A-9E2C-1D5F8B3A6C40}",
            " {7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C40}",
            "{7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C40}\0",
        ] {
            assert!(!is_valid_braced_guid(bad), "expected rejection for {bad:?}");
            assert_eq!(normalize_braced_guid(bad), None);
        }
    }

    #[test]
    fn deduplicates_modern_verbs_case_insensitively_and_enforces_cap() {
        let input = vec![
            ModernExplorerVerb {
                clsid: "{aaaa1111-2222-3333-4444-555566667777}".to_string(),
                title: "Open in Contoso".to_string(),
                icon_spec: Some("contoso.dll,0".to_string()),
                scope: ModernVerbScope::FILES,
            },
            ModernExplorerVerb {
                clsid: "{AAAA1111-2222-3333-4444-555566667777}".to_string(),
                title: "Duplicate".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::DIRECTORIES,
            },
            ModernExplorerVerb {
                clsid: "not-a-guid".to_string(),
                title: "Invalid".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::ALL,
            },
            ModernExplorerVerb {
                clsid: "{bbbb1111-2222-3333-4444-555566667777}".to_string(),
                title: "   ".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::ALL,
            },
            ModernExplorerVerb {
                clsid: "{cccc1111-2222-3333-4444-555566667777}".to_string(),
                title: "Inspect with Contoso".to_string(),
                icon_spec: Some(" ".to_string()),
                scope: ModernVerbScope::BACKGROUND,
            },
            ModernExplorerVerb {
                clsid: "{dddd1111-2222-3333-4444-555566667777}".to_string(),
                title: "Third".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::DIRECTORIES,
            },
        ];

        let deduped = deduplicate_modern_verbs(input, 2);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].clsid, "{AAAA1111-2222-3333-4444-555566667777}");
        assert_eq!(deduped[0].title, "Open in Contoso");
        assert_eq!(deduped[0].icon_spec.as_deref(), Some("contoso.dll,0"));
        // Merged `FILES | DIRECTORIES` matches files, dirs, and mixed selections, but NOT background.
        assert_eq!(deduped[0].scope, ModernVerbScope::FILESYSTEM_OBJECTS);
        assert!(deduped[0].scope.matches_selection(false, true, false));
        assert!(deduped[0].scope.matches_selection(false, false, true));
        assert!(deduped[0].scope.matches_selection(false, false, false));
        assert!(!deduped[0].scope.matches_selection(true, false, false));
        assert_eq!(deduped[1].clsid, "{CCCC1111-2222-3333-4444-555566667777}");
        assert_eq!(deduped[1].icon_spec, None);
        assert!(deduped[1].scope.matches_selection(true, false, false));
        assert!(!deduped[1].scope.matches_selection(false, true, false));
        assert!(!ModernVerbScope::FILES.matches_selection(false, false, false));
        assert!(!ModernVerbScope::DIRECTORIES.matches_selection(false, false, false));
    }

    #[test]
    fn invoke_rejects_malformed_clsid_and_empty_paths_before_com() {
        let sample = [PathBuf::from(r"C:\Contoso\file.txt")];
        let err = invoke_modern_explorer_command("bad-clsid", &sample).unwrap_err();
        assert!(matches!(err, ShellError::Validation(_)));

        let err = invoke_modern_explorer_command("{7A9C3E21-4B6D-4F8A-9E2C-1D5F8B3A6C40}", &[])
            .unwrap_err();
        assert!(matches!(err, ShellError::Validation(_)));
    }

    #[test]
    fn discover_modern_explorer_verbs_respects_bounds_safely() {
        assert!(discover_modern_explorer_verbs(0).is_empty());
        let found = discover_modern_explorer_verbs(8);
        assert!(found.len() <= 8);
        let mut seen = HashSet::new();
        for verb in &found {
            assert!(is_valid_braced_guid(&verb.clsid));
            assert!(!verb.title.is_empty());
            assert!(seen.insert(verb.clsid.clone()));
        }
    }
}
