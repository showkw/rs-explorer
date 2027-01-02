//! Read-only registry scanning and in-proc COM probing for Windows 11 `IExplorerCommand` verbs.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSIDFromString, CoCreateInstance, CoTaskMemFree,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::UI::Shell::{ECS_HIDDEN, IExplorerCommand};
use windows::core::{PCWSTR, PWSTR};

use super::{ModernExplorerVerb, ModernVerbScope, deduplicate_modern_verbs, normalize_braced_guid};
use crate::worker_guard::ComStaGuard;

const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(600);
const MAX_SCAN_PACKAGES: usize = 256;
const MAX_SCAN_CLASSES_PER_PACKAGE: usize = 32;
const MAX_SCAN_SHELL_VERBS: usize = 128;
const MAX_PACKAGED_COM_PROBES: usize = 24;

struct VerbCandidate {
    clsid: String,
    fallback_title: Option<String>,
    fallback_icon: Option<String>,
    scope: ModernVerbScope,
    require_com_verified: bool,
    probe_com: bool,
}

pub(super) fn discover_modern_explorer_verbs_impl(max_verbs: usize) -> Vec<ModernExplorerVerb> {
    let deadline = Instant::now() + DISCOVERY_TIMEOUT;
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut candidates = Vec::new();

    // 1. Direct `DesktopFileExplorerCommand` and shell `ExplorerCommandHandler` verb keys.
    let shell_roots = [
        (
            r"Software\Classes\DesktopFileExplorerCommand",
            ModernVerbScope::ALL,
        ),
        (r"Software\Classes\*\shell", ModernVerbScope::FILES),
        (
            r"Software\Classes\Directory\shell",
            ModernVerbScope::DIRECTORIES,
        ),
        (
            r"Software\Classes\Directory\Background\shell",
            ModernVerbScope::BACKGROUND,
        ),
        (
            r"Software\Classes\AllFilesystemObjects\shell",
            ModernVerbScope::FILESYSTEM_OBJECTS,
        ),
    ];
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for (root, scope) in shell_roots {
            if Instant::now() >= deadline || candidates.len() >= max_verbs.saturating_mul(2) {
                break;
            }
            scan_shell_command_verbs(hive, root, scope, deadline, &mut seen, &mut candidates);
        }
    }

    // 2. Windows 11 MSIX/Appx `PackagedCom\Package\<Pkg>\Class\<CLSID>` in-proc registrations.
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if Instant::now() >= deadline || candidates.len() >= max_verbs.saturating_mul(2) {
            break;
        }
        scan_packaged_com_classes(
            hive,
            r"Software\Classes\PackagedCom\Package",
            deadline,
            &mut seen,
            &mut candidates,
        );
    }

    let _com = ComStaGuard::init();
    let mut probes_used = 0usize;
    let mut raw_verbs = Vec::new();

    for cand in candidates {
        if raw_verbs.len() >= max_verbs || Instant::now() >= deadline {
            break;
        }

        let (title, icon_spec, hidden) = if cand.probe_com && probes_used < MAX_PACKAGED_COM_PROBES
        {
            probes_used += 1;
            match probe_inproc_explorer_command(&cand.clsid) {
                Some((com_title, com_icon, is_hidden)) => (
                    com_title.or(cand.fallback_title),
                    com_icon.or(cand.fallback_icon),
                    is_hidden,
                ),
                None => {
                    if cand.require_com_verified || cand.fallback_title.is_none() {
                        continue;
                    }
                    (cand.fallback_title, cand.fallback_icon, false)
                }
            }
        } else {
            if cand.require_com_verified {
                continue;
            }
            (cand.fallback_title, cand.fallback_icon, false)
        };

        if hidden {
            continue;
        }
        let Some(clean_title) = title.filter(|t| !t.trim().is_empty() && !t.starts_with('@'))
        else {
            continue;
        };

        raw_verbs.push(ModernExplorerVerb {
            clsid: cand.clsid,
            title: clean_title,
            icon_spec,
            scope: cand.scope,
        });
    }

    deduplicate_modern_verbs(raw_verbs, max_verbs)
}

fn scan_shell_command_verbs(
    hive: HKEY,
    root_path: &str,
    scope: ModernVerbScope,
    deadline: Instant,
    seen: &mut HashMap<String, usize>,
    out: &mut Vec<VerbCandidate>,
) {
    let Some(root) = open_subkey_readonly(hive, root_path) else {
        return;
    };
    for sub_name in enum_subkeys(root.0, MAX_SCAN_SHELL_VERBS) {
        if Instant::now() >= deadline {
            break;
        }
        let Some(verb_key) = open_subkey_readonly(root.0, &sub_name) else {
            continue;
        };
        let (raw_clsid, from_delegate_execute) = if let Some(c) =
            read_reg_string(verb_key.0, "ExplorerCommandHandler")
                .or_else(|| read_reg_string(verb_key.0, "Clsid"))
        {
            (Some(c), false)
        } else {
            let de = open_subkey_readonly(verb_key.0, "command")
                .and_then(|cmd_k| read_reg_string(cmd_k.0, "DelegateExecute"));
            (de, true)
        };
        let Some(clsid) = raw_clsid.and_then(|c| normalize_braced_guid(c.trim())) else {
            continue;
        };
        // Merge scopes when the same CLSID is registered under multiple shell roots.
        if let Some(&idx) = seen.get(&clsid) {
            out[idx].scope = out[idx].scope.union(scope);
            if !from_delegate_execute {
                out[idx].require_com_verified = false;
            }
            continue;
        }
        let title = read_reg_string(verb_key.0, "MUIVerb")
            .or_else(|| read_reg_string(verb_key.0, ""))
            .filter(|t| !t.trim().is_empty())
            .or(Some(sub_name));
        let icon = read_reg_string(verb_key.0, "Icon");
        seen.insert(clsid.clone(), out.len());
        out.push(VerbCandidate {
            clsid,
            fallback_title: title,
            fallback_icon: icon,
            scope,
            require_com_verified: from_delegate_execute,
            probe_com: true,
        });
    }
}

fn scan_packaged_com_classes(
    hive: HKEY,
    root_path: &str,
    deadline: Instant,
    seen: &mut HashMap<String, usize>,
    out: &mut Vec<VerbCandidate>,
) {
    let Some(pkg_root) = open_subkey_readonly(hive, root_path) else {
        return;
    };
    for pkg_name in enum_subkeys(pkg_root.0, MAX_SCAN_PACKAGES) {
        if Instant::now() >= deadline {
            break;
        }
        let Some(class_root) = open_subkey_readonly(pkg_root.0, &format!(r"{pkg_name}\Class"))
        else {
            continue;
        };
        for clsid_name in enum_subkeys(class_root.0, MAX_SCAN_CLASSES_PER_PACKAGE) {
            if Instant::now() >= deadline {
                break;
            }
            let Some(clsid) = normalize_braced_guid(&clsid_name) else {
                continue;
            };
            if seen.contains_key(&clsid) {
                continue;
            }
            let Some(cls_key) = open_subkey_readonly(class_root.0, &clsid_name) else {
                continue;
            };
            // Only probe in-proc DLL servers during read-only discovery to guarantee zero
            // background process launches from out-of-proc `ServerId` COM servers.
            let Some(dll_path) = read_reg_string(cls_key.0, "DllPath") else {
                continue;
            };
            if !looks_like_explorer_command_dll(&dll_path) {
                continue;
            }
            let display = read_reg_string(cls_key.0, "DisplayName")
                .or_else(|| read_reg_string(cls_key.0, "ShortDisplayName"))
                .filter(|t| !t.trim().is_empty() && !t.starts_with('@'));
            let icon = read_reg_string(cls_key.0, "Icon");
            seen.insert(clsid.clone(), out.len());
            out.push(VerbCandidate {
                clsid,
                fallback_title: display,
                fallback_icon: icon,
                scope: ModernVerbScope::ALL,
                require_com_verified: true,
                probe_com: true,
            });
        }
    }
}

fn looks_like_explorer_command_dll(dll_path: &str) -> bool {
    let lower = dll_path.to_ascii_lowercase();
    lower.contains("shell")
        || lower.contains("explorer")
        || lower.contains("contextmenu")
        || lower.contains("context_menu")
        || lower.contains("fileexplorer")
}

fn probe_inproc_explorer_command(clsid: &str) -> Option<(Option<String>, Option<String>, bool)> {
    let clsid_w = to_wide_nul(clsid);
    // SAFETY: `clsid_w` is NUL-terminated UTF-16 strictly validated as a braced GUID.
    let guid = unsafe { CLSIDFromString(PCWSTR(clsid_w.as_ptr())) }.ok()?;

    // SAFETY: In-proc-only instantiation on STA thread; never launches out-of-proc apps.
    let cmd: IExplorerCommand =
        unsafe { CoCreateInstance(&guid, None, CLSCTX_INPROC_SERVER) }.ok()?;

    // SAFETY: Query command visibility without slow I/O (`foktobeslow = false`).
    let hidden = unsafe { cmd.GetState(None, false) }
        .is_ok_and(|state| (state & (ECS_HIDDEN.0 as u32)) != 0);

    // SAFETY: `cmd` is valid; returned `PWSTR` is immediately consumed and freed via `CoTaskMemFree`.
    let title = unsafe { cmd.GetTitle(None) }
        .ok()
        .and_then(consume_co_task_pwstr);
    // SAFETY: `cmd` is valid; returned `PWSTR` is immediately consumed and freed via `CoTaskMemFree`.
    let icon = unsafe { cmd.GetIcon(None) }
        .ok()
        .and_then(consume_co_task_pwstr);

    Some((title, icon, hidden))
}

fn consume_co_task_pwstr(pwstr: PWSTR) -> Option<String> {
    if pwstr.is_null() {
        return None;
    }
    // SAFETY: `pwstr` is a valid NUL-terminated UTF-16 string allocated by COM `CoTaskMemAlloc`.
    let s = unsafe { pwstr.to_string() }.ok();
    // SAFETY: Frees COM-allocated string exactly once.
    unsafe { CoTaskMemFree(Some(pwstr.0.cast::<c_void>())) };
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid registry key handle opened via `RegOpenKeyExW`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

pub(super) fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn open_subkey_readonly(parent: HKEY, subkey: &str) -> Option<RegKeyGuard> {
    let wide = to_wide_nul(subkey);
    let mut out = HKEY::default();
    // SAFETY: Strictly read-only `KEY_READ` open with NUL-terminated UTF-16 path.
    if unsafe { RegOpenKeyExW(parent, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut out) }.is_err()
    {
        return None;
    }
    Some(RegKeyGuard(out))
}

fn enum_subkeys(key: HKEY, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = vec![0u16; 256];
    for idx in 0..limit {
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is valid writable UTF-16 storage matching `len`.
        let status = unsafe {
            RegEnumKeyExW(
                key,
                idx as u32,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if status.is_err() {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}

fn read_reg_string(key: HKEY, name: &str) -> Option<String> {
    let wide = to_wide_nul(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: Query byte length of string value.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        )
    };
    if status.is_err() || (kind != REG_SZ && kind != REG_EXPAND_SZ) || !(2..=4096).contains(&len) {
        return None;
    }

    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    // SAFETY: `buf` is writable UTF-16 storage of at least `len` bytes.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut len),
        )
    };
    if status.is_err() || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
        return None;
    }
    let units = (len as usize) / 2;
    let slice = &buf[..units.min(buf.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..end]);
    (!text.is_empty()).then_some(text)
}
