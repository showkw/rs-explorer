use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "RSExplorer";
/// Windows `HKCU\...\Run` command-line compatibility ceiling (`MAX_PATH` UTF-16 code units).
pub const MAX_RUN_CMD_UTF16: usize = 260;

/// Process-wide mutex serializing all HKCU `Run` registry reads/writes so concurrent toggles
/// across sibling windows can never interleave read-modify-write and resurrect a deleted entry.
static AUTOSTART_LOCK: Mutex<()> = Mutex::new(());
static LATEST_AUTOSTART_SEQ: AtomicU64 = AtomicU64::new(0);

/// Allocate a strictly monotonic revision token guarding stale UI updates after rapid toggles.
#[must_use]
pub fn next_autostart_seq() -> u64 {
    LATEST_AUTOSTART_SEQ.fetch_add(1, Ordering::AcqRel) + 1
}

/// Read the latest issued autostart revision token.
#[must_use]
pub fn latest_autostart_seq() -> u64 {
    LATEST_AUTOSTART_SEQ.load(Ordering::Acquire)
}

/// Enqueue a task on the process-wide strict-FIFO autostart worker (lazily spawned on first use).
/// Calling this on the UI thread and awaiting the returned receiver off-thread guarantees rapid
/// toggles execute against `HKCU\...\Run` in exact user click order with zero UI blocking.
pub fn enqueue_autostart_job<T, F>(job: F) -> std::sync::mpsc::Receiver<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    static TX: OnceLock<std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let _ = std::thread::Builder::new()
            .name("rs-explorer-autostart".to_string())
            .spawn(move || {
                while let Ok(task) = rx.recv() {
                    task();
                }
            });
        tx
    });
    let (res_tx, res_rx) = std::sync::mpsc::sync_channel(1);
    let _ = tx.send(Box::new(move || {
        let _ = res_tx.send(job());
    }));
    res_rx
}

/// Structured, language-neutral error returned by Windows login auto-start registry operations
/// so the UI layer renders localized messages via external 7-language JSON dictionaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartError {
    InvalidPath,
    OwnershipConflict,
    RegistryIo,
}

/// Format a safely quoted Win32 Run-key startup command line for `exe`.
/// Strictly requires a local drive-letter path (`C:\...`), rejects UNC shares, embedded quotes
/// (which `CreateProcessW` truncates), control chars, and commands exceeding `MAX_RUN_CMD_UTF16`.
#[must_use]
pub fn format_autostart_command(exe: &Path, start_in_background: bool) -> Option<String> {
    if !exe.is_absolute() {
        return None;
    }
    let raw = exe.to_str()?;
    let bytes = raw.as_bytes();
    if raw.is_empty()
        || raw.len() > 4096
        || raw.starts_with(r"\\")
        || raw.starts_with("//")
        || raw.contains('"')
        || raw.ends_with('\\')
        || raw.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return None;
    }
    if !(bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\')
    {
        return None;
    }
    let cmd = if start_in_background {
        format!("\"{raw}\" --background")
    } else {
        format!("\"{raw}\"")
    };
    if cmd.encode_utf16().count() > MAX_RUN_CMD_UTF16 {
        return None;
    }
    Some(cmd)
}

/// Verify an existing Run-key command string belongs strictly to this exact `exe` installation
/// (full normalized path match + optional `--background` flag only), preventing another portable
/// copy or unrelated program's entry from being overwritten or deleted.
#[must_use]
pub fn is_owned_autostart_command(existing: &str, exe: &Path) -> bool {
    let trimmed = existing.trim();
    if trimmed.is_empty() {
        return false;
    }
    let (exe_part, rest) = if let Some(after_q) = trimmed.strip_prefix('"') {
        let Some(end_q) = after_q.find('"') else {
            return false;
        };
        (&after_q[..end_q], after_q[end_q + 1..].trim())
    } else {
        match trimmed.split_once(char::is_whitespace) {
            Some((head, tail)) => (head, tail.trim()),
            None => (trimmed, ""),
        }
    };
    if !rest.is_empty() && !rest.eq_ignore_ascii_case("--background") {
        return false;
    }
    let norm = |s: &str| {
        let t = s.trim();
        let stripped = t
            .strip_prefix(r"\\?\")
            .or_else(|| t.strip_prefix(r"\\.\"))
            .unwrap_or(t);
        stripped.replace('/', "\\").to_lowercase()
    };
    exe.to_str()
        .is_some_and(|cur| !exe_part.trim().is_empty() && norm(exe_part) == norm(cur))
}

/// Query whether this executable is currently configured to launch at Windows sign-in under
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\RSExplorer`, preserving structured errors.
pub fn query_launch_at_startup_status() -> Result<bool, AutostartError> {
    let exe = std::env::current_exe().map_err(|_| AutostartError::InvalidPath)?;
    let _lock = AUTOSTART_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    query_autostart_status_at(RUN_SUBKEY, RUN_VALUE_NAME, &exe)
}

/// Check whether this executable is currently configured to launch at Windows sign-in (zero UAC).
#[must_use]
pub fn is_launch_at_startup_enabled() -> bool {
    query_launch_at_startup_status().unwrap_or(false)
}

/// Opt-in, zero-UAC, 100% reversible Windows login auto-start registration under per-user
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\RSExplorer`.
/// Serialized process-wide and verifies strict ownership & value type before modifying or deleting.
pub fn set_launch_at_startup(
    enable: bool,
    exe: &Path,
    start_in_background: bool,
) -> Result<(), AutostartError> {
    let _lock = AUTOSTART_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_autostart_at(RUN_SUBKEY, RUN_VALUE_NAME, enable, exe, start_in_background)
}

/// Update ONLY the `--background` flag of an ALREADY-REGISTERED owned `RSExplorer` startup entry.
/// Serialized under `AUTOSTART_LOCK` so it can never race with a disable call and resurrect an entry.
pub fn sync_launch_at_startup_background_flag(
    exe: &Path,
    start_in_background: bool,
) -> Result<bool, AutostartError> {
    let _lock = AUTOSTART_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    sync_autostart_flag_at(RUN_SUBKEY, RUN_VALUE_NAME, exe, start_in_background)
}

#[cfg(windows)]
fn query_autostart_status_at(
    subkey: &str,
    value_name: &str,
    exe: &Path,
) -> Result<bool, AutostartError> {
    match read_hkcu_reg_sz_strict(subkey, value_name)? {
        Some(v) => Ok(is_owned_autostart_command(&v, exe)),
        None => Ok(false),
    }
}

#[cfg(not(windows))]
fn query_autostart_status_at(
    _subkey: &str,
    _value_name: &str,
    _exe: &Path,
) -> Result<bool, AutostartError> {
    Ok(false)
}

#[cfg(windows)]
fn sync_autostart_flag_at(
    subkey: &str,
    value_name: &str,
    exe: &Path,
    start_in_background: bool,
) -> Result<bool, AutostartError> {
    let existing = match read_hkcu_reg_sz_strict(subkey, value_name) {
        Ok(Some(val)) => val,
        Ok(None) => return Ok(false),
        Err(AutostartError::OwnershipConflict) => return Ok(false),
        Err(e) => return Err(e),
    };
    if !is_owned_autostart_command(&existing, exe) {
        return Ok(false);
    }
    let cmd =
        format_autostart_command(exe, start_in_background).ok_or(AutostartError::InvalidPath)?;
    if !existing.eq_ignore_ascii_case(&cmd) {
        write_hkcu_reg_sz(subkey, value_name, &cmd)?;
    }
    Ok(true)
}

#[cfg(not(windows))]
fn sync_autostart_flag_at(
    _subkey: &str,
    _value_name: &str,
    _exe: &Path,
    _start_in_background: bool,
) -> Result<bool, AutostartError> {
    Ok(false)
}

#[cfg(windows)]
fn set_autostart_at(
    subkey: &str,
    value_name: &str,
    enable: bool,
    exe: &Path,
    start_in_background: bool,
) -> Result<(), AutostartError> {
    // Distinguish explicit `NotFound` (`Ok(None)`) from unreadable/non-string/foreign entries
    // so non-`REG_SZ` values (e.g. `REG_BINARY`) or foreign apps are NEVER overwritten or deleted.
    match read_hkcu_reg_sz_strict(subkey, value_name)? {
        Some(existing)
            if !existing.trim().is_empty() && !is_owned_autostart_command(&existing, exe) =>
        {
            return Err(AutostartError::OwnershipConflict);
        }
        _ => {}
    }
    if enable {
        let cmd = format_autostart_command(exe, start_in_background)
            .ok_or(AutostartError::InvalidPath)?;
        write_hkcu_reg_sz(subkey, value_name, &cmd)
    } else {
        delete_hkcu_reg_value(subkey, value_name)
    }
}

#[cfg(not(windows))]
fn set_autostart_at(
    _subkey: &str,
    _value_name: &str,
    _enable: bool,
    _exe: &Path,
    _start_in_background: bool,
) -> Result<(), AutostartError> {
    Ok(())
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

#[cfg(windows)]
fn read_hkcu_reg_sz_strict(
    subkey: &str,
    value_name: &str,
) -> Result<Option<String>, AutostartError> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    // SAFETY: Opens existing HKCU subkey read-only.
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
        return Ok(None);
    }
    if open_st.is_err() {
        return Err(AutostartError::RegistryIo);
    }

    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            // SAFETY: Valid key handle opened by `RegOpenKeyExW`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
    let _guard = KeyGuard(hkey);

    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes_len: u32 = 0;
    // SAFETY: Queries value type and required buffer byte length.
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut bytes_len),
        )
    };
    if q1 == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if q1.is_err() {
        return Err(AutostartError::RegistryIo);
    }
    // Existing value of unexpected type (e.g. `REG_BINARY`, `REG_DWORD`) or oversized -> refuse!
    if (kind != REG_SZ && kind != REG_EXPAND_SZ) || bytes_len > 32 * 1024 {
        return Err(AutostartError::OwnershipConflict);
    }
    if bytes_len == 0 {
        return Ok(Some(String::new()));
    }
    let mut buf = vec![0u8; bytes_len as usize];
    // SAFETY: Reads registry string bytes into allocated buffer of size `bytes_len`.
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut bytes_len),
        )
    };
    if q2.is_err() {
        return Err(AutostartError::RegistryIo);
    }
    let u16s: Vec<u16> = buf[..(bytes_len as usize) & !1]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&w| w != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&u16s)))
}

#[cfg(windows)]
fn write_hkcu_reg_sz(subkey: &str, value_name: &str, data: &str) -> Result<(), AutostartError> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let data_w = to_wide(data);
    let mut hkey = HKEY::default();
    // SAFETY: Opens or creates the user-owned HKCU Run key with write access.
    let open_st = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if open_st.is_err() {
        return Err(AutostartError::RegistryIo);
    }

    // SAFETY: Reinterprets NUL-terminated `Vec<u16>` as contiguous little-endian bytes.
    let byte_slice =
        unsafe { std::slice::from_raw_parts(data_w.as_ptr().cast::<u8>(), data_w.len() * 2) };
    // SAFETY: Writes our dedicated `REG_SZ` value on the opened HKCU key.
    let set_st = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            Some(0),
            REG_SZ,
            Some(byte_slice),
        )
    };
    // SAFETY: Closes opened key handle unconditionally.
    let _ = unsafe { RegCloseKey(hkey) };
    if set_st.is_err() {
        return Err(AutostartError::RegistryIo);
    }
    Ok(())
}

#[cfg(windows)]
fn delete_hkcu_reg_value(subkey: &str, value_name: &str) -> Result<(), AutostartError> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    // SAFETY: Opens existing HKCU key to remove only our own value.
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
        return Err(AutostartError::RegistryIo);
    }
    // SAFETY: Removes strictly `value_name` from `hkey`.
    let del_st = unsafe { RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr())) };
    // SAFETY: Closes opened key handle.
    let _ = unsafe { RegCloseKey(hkey) };
    if del_st.is_ok() || del_st == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(AutostartError::RegistryIo)
    }
}

#[cfg(test)]
#[path = "autostart_tests.rs"]
mod tests;
