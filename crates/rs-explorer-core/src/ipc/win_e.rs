use std::path::Path;

const FOLDER_CMD_SUBKEY: &str = r"Software\Classes\Folder\shell\open\command";
const BACKUP_SUBKEY: &str = r"Software\rs-explorer\DefaultFolderBackup";

/// Check whether `rs-explorer` is currently registered as the user's HKCU default folder handler
/// by matching the exact installed command recorded in our backup key.
#[must_use]
pub fn is_default_folder_handler() -> bool {
    is_handler_registered_at(FOLDER_CMD_SUBKEY, BACKUP_SUBKEY)
}

/// Opt-in, zero-UAC, 100% reversible registration under `HKCU\Software\Classes\Folder\shell\open\command`.
/// Preserves original registry types (`REG_SZ` / `REG_EXPAND_SZ`) without expanding env vars, refuses
/// destructive writes on read errors or ownership mismatch, and only removes backup after full restore.
pub fn set_default_folder_handler(enable: bool, exe: &Path) -> Result<(), String> {
    set_handler_at(FOLDER_CMD_SUBKEY, BACKUP_SUBKEY, enable, exe)
}

#[cfg(windows)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct RegStringVal {
    kind: u32,
    data: String,
}

#[cfg(windows)]
fn is_handler_registered_at(cmd_subkey: &str, backup_subkey: &str) -> bool {
    use windows::Win32::System::Registry::REG_SZ;
    let Ok(Some(cur)) = read_hkcu_string_exact(cmd_subkey, None) else {
        return false;
    };
    let Ok(Some(cur_del)) = read_hkcu_string_exact(cmd_subkey, Some("DelegateExecute")) else {
        return false;
    };
    let Ok(Some(installed)) = read_hkcu_string_exact(backup_subkey, Some("InstalledCommand"))
    else {
        return false;
    };
    cur.data.trim().eq_ignore_ascii_case(installed.data.trim())
        && cur_del.kind == REG_SZ.0
        && cur_del.data.is_empty()
}

#[cfg(not(windows))]
fn is_handler_registered_at(_cmd_subkey: &str, _backup_subkey: &str) -> bool {
    false
}

#[cfg(windows)]
fn set_handler_at(
    cmd_subkey: &str,
    backup_subkey: &str,
    enable: bool,
    exe: &Path,
) -> Result<(), String> {
    use windows::Win32::System::Registry::REG_SZ;

    if enable {
        let key_existed = hkcu_key_exists(cmd_subkey)?;
        let existing_default = read_hkcu_string_exact(cmd_subkey, None)?;
        let existing_delegate = read_hkcu_string_exact(cmd_subkey, Some("DelegateExecute"))?;
        let prev_installed = read_hkcu_string_exact(backup_subkey, Some("InstalledCommand"))?;
        let enable_pending = read_hkcu_string_exact(backup_subkey, Some("EnableInProgress"))?
            .is_some_and(|v| v.data == "1");
        let restore_pending = read_hkcu_string_exact(backup_subkey, Some("RestoreInProgress"))?
            .is_some_and(|v| v.data == "1");
        let already_ours = !enable_pending
            && !restore_pending
            && existing_default.as_ref().is_some_and(|cur| {
                prev_installed
                    .as_ref()
                    .is_some_and(|ins| cur.data.trim().eq_ignore_ascii_case(ins.data.trim()))
            })
            && existing_delegate
                .as_ref()
                .is_some_and(|d| d.kind == REG_SZ.0 && d.data.is_empty());
        let cmd_line = format!("\"{}\" \"%1\"", exe.display());

        if !already_ours && !enable_pending && !restore_pending {
            write_hkcu_string_typed(backup_subkey, Some("BackupVersion"), REG_SZ.0, "1")?;
            write_hkcu_string_typed(
                backup_subkey,
                Some("HadKey"),
                REG_SZ.0,
                if key_existed { "1" } else { "0" },
            )?;
            write_hkcu_string_typed(
                backup_subkey,
                Some("HadDefault"),
                REG_SZ.0,
                if existing_default.is_some() { "1" } else { "0" },
            )?;
            if let Some(ref prev) = existing_default {
                write_hkcu_string_typed(backup_subkey, Some("PrevDefault"), REG_SZ.0, &prev.data)?;
                write_hkcu_string_typed(
                    backup_subkey,
                    Some("PrevDefaultType"),
                    REG_SZ.0,
                    &prev.kind.to_string(),
                )?;
            } else {
                delete_hkcu_value(backup_subkey, "PrevDefault")?;
                delete_hkcu_value(backup_subkey, "PrevDefaultType")?;
            }
            write_hkcu_string_typed(
                backup_subkey,
                Some("HadDelegate"),
                REG_SZ.0,
                if existing_delegate.is_some() {
                    "1"
                } else {
                    "0"
                },
            )?;
            if let Some(ref prev_del) = existing_delegate {
                write_hkcu_string_typed(
                    backup_subkey,
                    Some("PrevDelegateExecute"),
                    REG_SZ.0,
                    &prev_del.data,
                )?;
                write_hkcu_string_typed(
                    backup_subkey,
                    Some("PrevDelegateType"),
                    REG_SZ.0,
                    &prev_del.kind.to_string(),
                )?;
            } else {
                delete_hkcu_value(backup_subkey, "PrevDelegateExecute")?;
                delete_hkcu_value(backup_subkey, "PrevDelegateType")?;
            }
        }
        delete_hkcu_value(backup_subkey, "RestoreInProgress")?;
        write_hkcu_string_typed(backup_subkey, Some("EnableInProgress"), REG_SZ.0, "1")?;
        write_hkcu_string_typed(backup_subkey, Some("InstalledCommand"), REG_SZ.0, &cmd_line)?;
        write_hkcu_string_typed(cmd_subkey, None, REG_SZ.0, &cmd_line)?;
        write_hkcu_string_typed(cmd_subkey, Some("DelegateExecute"), REG_SZ.0, "")?;
        delete_hkcu_value(backup_subkey, "EnableInProgress")?;
        Ok(())
    } else {
        // Read & validate the complete backup BEFORE writing any key so mid-restore failures can
        // always resume cleanly without losing original Windows settings.
        let Some(installed) = read_hkcu_string_exact(backup_subkey, Some("InstalledCommand"))?
        else {
            return Err(
                "No rs-explorer registry backup found; refusing to modify Windows settings"
                    .to_string(),
            );
        };
        let restore_in_progress = read_hkcu_string_exact(backup_subkey, Some("RestoreInProgress"))?
            .is_some_and(|v| v.data == "1");
        let had_key =
            read_hkcu_string_exact(backup_subkey, Some("HadKey"))?.is_some_and(|v| v.data == "1");
        let had_default = read_hkcu_string_exact(backup_subkey, Some("HadDefault"))?
            .is_some_and(|v| v.data == "1");
        let had_delegate = read_hkcu_string_exact(backup_subkey, Some("HadDelegate"))?
            .is_some_and(|v| v.data == "1");
        let prev_default = if had_default {
            let prev = read_hkcu_string_exact(backup_subkey, Some("PrevDefault"))?
                .ok_or_else(|| "Corrupt backup: missing PrevDefault".to_string())?;
            let kind = read_hkcu_string_exact(backup_subkey, Some("PrevDefaultType"))?
                .and_then(|v| v.data.parse::<u32>().ok())
                .unwrap_or(REG_SZ.0);
            Some((kind, prev.data))
        } else {
            None
        };
        let prev_delegate = if had_delegate {
            let prev = read_hkcu_string_exact(backup_subkey, Some("PrevDelegateExecute"))?
                .ok_or_else(|| "Corrupt backup: missing PrevDelegateExecute".to_string())?;
            let kind = read_hkcu_string_exact(backup_subkey, Some("PrevDelegateType"))?
                .and_then(|v| v.data.parse::<u32>().ok())
                .unwrap_or(REG_SZ.0);
            Some((kind, prev.data))
        } else {
            None
        };

        let cur_default = read_hkcu_string_exact(cmd_subkey, None)?;
        let cur_delegate = read_hkcu_string_exact(cmd_subkey, Some("DelegateExecute"))?;
        let default_is_ours = cur_default
            .as_ref()
            .is_some_and(|cur| cur.data.trim().eq_ignore_ascii_case(installed.data.trim()));
        let delegate_is_ours = cur_delegate
            .as_ref()
            .is_some_and(|d| d.kind == REG_SZ.0 && d.data.is_empty());
        let default_matches_prev = match (&cur_default, &prev_default) {
            (Some(cur), Some((kind, data))) => cur.kind == *kind && cur.data == *data,
            (None, None) => true,
            _ => false,
        };
        let delegate_matches_prev = match (&cur_delegate, &prev_delegate) {
            (Some(cur), Some((kind, data))) => cur.kind == *kind && cur.data == *data,
            (None, None) => true,
            _ => false,
        };
        let safe_to_restore = if restore_in_progress {
            (default_is_ours || default_matches_prev) && (delegate_is_ours || delegate_matches_prev)
        } else {
            default_is_ours && delegate_is_ours
        };
        if !safe_to_restore {
            return Err(
                "Folder handler or DelegateExecute was changed externally; kept current Windows setting intact"
                    .to_string(),
            );
        }

        write_hkcu_string_typed(backup_subkey, Some("RestoreInProgress"), REG_SZ.0, "1")?;

        if let Some((kind, data)) = prev_default {
            write_hkcu_string_typed(cmd_subkey, None, kind, &data)?;
        } else {
            delete_hkcu_value(cmd_subkey, "")?;
        }
        if let Some((kind, data)) = prev_delegate {
            write_hkcu_string_typed(cmd_subkey, Some("DelegateExecute"), kind, &data)?;
        } else {
            delete_hkcu_value(cmd_subkey, "DelegateExecute")?;
        }
        if !had_key {
            delete_empty_hkcu_key_if_empty(cmd_subkey)?;
        }
        delete_hkcu_tree_strict(backup_subkey)?;
        Ok(())
    }
}

#[cfg(not(windows))]
fn set_handler_at(
    _cmd_subkey: &str,
    _backup_subkey: &str,
    _enable: bool,
    _exe: &Path,
) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn hkcu_key_exists(subkey: &str) -> Result<bool, String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Probes HKCU key existence read-only.
    let st = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if st.is_ok() {
        // SAFETY: Closes opened registry key handle.
        let _ = unsafe { RegCloseKey(hkey) };
        Ok(true)
    } else if st == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Err(format!("RegOpenKeyExW({subkey}) failed: {st:?}"))
    }
}

#[cfg(windows)]
fn read_hkcu_string_exact(
    subkey: &str,
    value_name: Option<&str>,
) -> Result<Option<RegStringVal>, String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ,
        RRF_RT_REG_SZ, RegCloseKey, RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Opens existing HKCU subkey read-only.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status.is_err() {
        return Err(format!("RegOpenKeyExW({subkey}) failed: {status:?}"));
    }

    let val_w = value_name.map(to_wide);
    let val_ptr = val_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    // SAFETY: Queries exact type and raw size without expanding `%ENV%` placeholders.
    let sz_status = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            val_ptr,
            flags,
            Some(&mut reg_type),
            None,
            Some(&mut bytes),
        )
    };
    if sz_status == ERROR_FILE_NOT_FOUND {
        // SAFETY: Closes opened key handle.
        let _ = unsafe { RegCloseKey(hkey) };
        return Ok(None);
    }
    if sz_status.is_err() {
        // SAFETY: Closes opened key handle.
        let _ = unsafe { RegCloseKey(hkey) };
        return Err(format!("RegGetValueW size query failed: {sz_status:?}"));
    }
    if bytes > 16_384 {
        // SAFETY: Closes opened key handle.
        let _ = unsafe { RegCloseKey(hkey) };
        return Err("Registry string exceeds 16 KiB safety limit".to_string());
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2).max(1)];
    // SAFETY: Reads raw UTF-16 string without env expansion into sized buffer.
    let read_status = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            val_ptr,
            flags,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    // SAFETY: Closes opened key handle.
    let _ = unsafe { RegCloseKey(hkey) };
    if read_status.is_err() {
        return Err(format!("RegGetValueW read failed: {read_status:?}"));
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(Some(RegStringVal {
        kind: reg_type.0,
        data: String::from_utf16_lossy(&buf[..end]),
    }))
}

#[cfg(windows)]
fn write_hkcu_string_typed(
    subkey: &str,
    value_name: Option<&str>,
    reg_type: u32,
    data: &str,
) -> Result<(), String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_VALUE_TYPE,
        RegCloseKey, RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Opens/creates HKCU subkey scoped strictly to current user.
    let st = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if st.is_err() {
        return Err(format!("RegCreateKeyExW failed: {st:?}"));
    }
    let val_w = value_name.map(to_wide);
    let val_ptr = val_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let data_w = to_wide(data);
    // SAFETY: Valid NUL-terminated UTF-16 slice viewed as raw bytes.
    let byte_slice =
        unsafe { std::slice::from_raw_parts(data_w.as_ptr().cast::<u8>(), data_w.len() * 2) };
    // SAFETY: Writes exact `REG_VALUE_TYPE` string to the opened HKCU key.
    let set_st = unsafe {
        RegSetValueExW(
            hkey,
            val_ptr,
            Some(0),
            REG_VALUE_TYPE(reg_type),
            Some(byte_slice),
        )
    };
    // SAFETY: Closes opened HKCU key handle.
    let _ = unsafe { RegCloseKey(hkey) };
    if set_st.is_err() {
        return Err(format!("RegSetValueExW failed: {set_st:?}"));
    }
    Ok(())
}

#[cfg(windows)]
fn delete_hkcu_value(subkey: &str, value_name: &str) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Opens existing HKCU key to remove a single named value.
    let open_st = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_st == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if open_st.is_err() {
        return Err(format!("RegOpenKeyExW({subkey}) failed: {open_st:?}"));
    }
    let val_w = (!value_name.is_empty()).then(|| to_wide(value_name));
    let val_ptr = val_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    // SAFETY: Removes the targeted value on the opened HKCU key.
    let del_st = unsafe { RegDeleteValueW(hkey, val_ptr) };
    // SAFETY: Closes opened HKCU key handle.
    let _ = unsafe { RegCloseKey(hkey) };
    if del_st.is_ok() || del_st == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("RegDeleteValueW({value_name}) failed: {del_st:?}"))
    }
}

#[cfg(windows)]
fn delete_empty_hkcu_key_if_empty(subkey: &str) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegDeleteKeyW, RegOpenKeyExW,
        RegQueryInfoKeyW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Checks subkey/value counts before attempting non-recursive delete.
    let open_st = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if open_st == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if open_st.is_err() {
        return Err(format!("RegOpenKeyExW({subkey}) failed: {open_st:?}"));
    }
    let mut subkeys = 0u32;
    let mut values = 0u32;
    // SAFETY: Queries subkey and value counts on the opened key.
    let info_st = unsafe {
        RegQueryInfoKeyW(
            hkey,
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
    };
    // SAFETY: Closes opened key handle.
    let _ = unsafe { RegCloseKey(hkey) };
    if info_st.is_err() {
        return Err(format!("RegQueryInfoKeyW({subkey}) failed: {info_st:?}"));
    }
    if subkeys == 0 && values == 0 {
        // SAFETY: Non-recursive key delete only when confirmed completely empty.
        let del_st = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr())) };
        if del_st.is_err() && del_st != ERROR_FILE_NOT_FOUND {
            return Err(format!("RegDeleteKeyW({subkey}) failed: {del_st:?}"));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn delete_hkcu_tree_strict(subkey: &str) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    // SAFETY: Deletes only our own private backup subkey tree.
    let st = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr())) };
    if st.is_ok() || st == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("RegDeleteTreeW({subkey}) failed: {st:?}"))
    }
}

#[cfg(all(test, windows))]
#[path = "win_e_tests.rs"]
mod tests;
