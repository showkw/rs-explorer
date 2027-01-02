#[path = "clipboard_claim.rs"]
mod claim;

use std::path::{Path, PathBuf};

use crate::ShellError;
use crate::ops::FileOpOutcome;

use claim::ClaimReleaseGuard;
pub use claim::{
    CutClipboardClaimToken, claim_cut_clipboard_seq, claim_cut_clipboard_seq_with_job_token,
    is_cut_clipboard_seq_claimed, release_cut_clipboard_seq,
};

/// Clipboard file transfer semantics shared with Windows Explorer (`Preferred DropEffect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardMode {
    Copy,
    Cut,
}

/// Result of reconciling a consumed or partially moved Cut clipboard payload on the STA worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardClearOutcome {
    /// System clipboard was emptied atomically while sequence matched; `new_seq` was read in-lock.
    Cleared { new_seq: u32 },
    /// Partial Cut-Move trimmed confirmed-moved paths and kept remaining paths on the Cut clipboard.
    Trimmed {
        new_seq: u32,
        remaining: Vec<PathBuf>,
    },
    /// Clipboard had already been modified by another operation/app and was left untouched.
    SkippedChanged,
}

/// Lock-free Win32 clipboard sequence counter (`GetClipboardSequenceNumber`).
/// Never opens the clipboard or blocks the caller; safe to query from the UI thread.
#[cfg(windows)]
#[must_use]
pub fn clipboard_sequence_number() -> u32 {
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    // SAFETY: Stateless Win32 shared-page read returning a monotonic `u32` counter.
    unsafe { GetClipboardSequenceNumber() }
}

#[cfg(not(windows))]
#[must_use]
pub fn clipboard_sequence_number() -> u32 {
    0
}

/// Lock-free Win32 check whether the system clipboard currently holds `CF_HDROP` file paths.
/// Never calls `OpenClipboard` or triggers delayed rendering; safe to query from the UI thread.
#[cfg(windows)]
#[must_use]
pub fn clipboard_has_files() -> bool {
    use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
    use windows::Win32::System::Ole::CF_HDROP;
    // SAFETY: Lock-free kernel format availability query for standard `CF_HDROP`.
    unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP.0)).is_ok() }
}

#[cfg(not(windows))]
#[must_use]
pub fn clipboard_has_files() -> bool {
    false
}

#[cfg(windows)]
struct ClipboardLockGuard;

#[cfg(windows)]
impl Drop for ClipboardLockGuard {
    fn drop(&mut self) {
        use windows::Win32::System::DataExchange::CloseClipboard;
        // SAFETY: Matches a successful `OpenClipboard` on the current thread.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Open the Windows clipboard with brief retry backoff for contention with Clipboard History or
/// screen-capture tools, aborting early if `expected_seq` is provided and no longer matches.
#[cfg(windows)]
fn open_clipboard_with_retry(
    hwnd_raw: Option<isize>,
    expected_seq: Option<u32>,
) -> Result<Option<ClipboardLockGuard>, ShellError> {
    use std::ffi::c_void;
    use std::thread;
    use std::time::Duration;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::DataExchange::{GetClipboardSequenceNumber, OpenClipboard};

    let hwnd = hwnd_raw.filter(|&h| h != 0).map(|h| HWND(h as *mut c_void));
    let mut last_err = None;
    for attempt in 0..5u32 {
        if let Some(exp) = expected_seq
            && clipboard_sequence_number() != exp
        {
            return Ok(None);
        }
        // SAFETY: Standard Win32 clipboard lock acquisition on background STA worker.
        match unsafe { OpenClipboard(hwnd) } {
            Ok(()) => {
                let guard = ClipboardLockGuard;
                if let Some(exp) = expected_seq {
                    // Re-verify INSIDE the clipboard lock so concurrent copies cannot race.
                    // SAFETY: Clipboard is owned by this thread.
                    if unsafe { GetClipboardSequenceNumber() } != exp {
                        return Ok(None);
                    }
                }
                return Ok(Some(guard));
            }
            Err(err) => {
                last_err = Some(err);
                if attempt < 4 {
                    thread::sleep(Duration::from_millis(15));
                }
            }
        }
    }
    match last_err {
        Some(err) => Err(ShellError::Windows(format!("无法打开系统剪贴板: {err}"))),
        None => Ok(None),
    }
}

/// Populate `CF_HDROP` + `Preferred DropEffect` while the caller already holds `OpenClipboard`.
/// On `ClipboardMode::Cut`, `Preferred DropEffect` failure empties the clipboard and returns `Err`
/// so a failed Cut can never silently downgrade into a Copy payload.
#[cfg(windows)]
fn write_clipboard_payload_locked(
    paths: &[PathBuf],
    mode: ClipboardMode,
) -> Result<u32, ShellError> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, POINT};
    use windows::Win32::System::DataExchange::{
        EmptyClipboard, GetClipboardSequenceNumber, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::DROPFILES;
    use windows::core::{BOOL, w};

    // Allocate and populate `CF_HDROP` BEFORE `EmptyClipboard()` so allocation/lock failures
    // never leave the user's prior clipboard wiped.
    let list_w = super::build_double_nul_paths(paths);
    let header_len = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_len + list_w.len() * std::mem::size_of::<u16>();

    // SAFETY: `GlobalAlloc` allocates movable zeroed memory for clipboard handoff.
    let hdrop_mem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) }
        .map_err(|e| ShellError::Windows(format!("分配剪贴板内存失败: {e}")))?;

    // SAFETY: `hdrop_mem` is valid movable memory of `total_bytes`.
    let raw_ptr = unsafe { GlobalLock(hdrop_mem) };
    if raw_ptr.is_null() {
        // SAFETY: Free unhanded allocation on lock failure.
        let _ = unsafe { GlobalFree(Some(hdrop_mem)) };
        return Err(ShellError::Windows("锁定剪贴板内存失败".to_string()));
    }

    let header = DROPFILES {
        pFiles: header_len as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    // SAFETY: `raw_ptr` points to at least `header_len + list_w.len()*2` writable bytes.
    unsafe {
        std::ptr::write(raw_ptr.cast::<DROPFILES>(), header);
        let text_dst = raw_ptr.cast::<u8>().add(header_len).cast::<u16>();
        std::ptr::copy_nonoverlapping(list_w.as_ptr(), text_dst, list_w.len());
        let _ = GlobalUnlock(hdrop_mem);
    }

    // SAFETY: Caller holds the Win32 clipboard lock on this thread.
    if let Err(e) = unsafe { EmptyClipboard() } {
        // SAFETY: Free unhanded allocation when EmptyClipboard fails.
        let _ = unsafe { GlobalFree(Some(hdrop_mem)) };
        return Err(ShellError::Windows(format!("清空系统剪贴板失败: {e}")));
    }

    // SAFETY: On success, Windows takes ownership of `hdrop_mem`; on failure we free it.
    if let Err(e) = unsafe { SetClipboardData(u32::from(CF_HDROP.0), Some(HANDLE(hdrop_mem.0))) } {
        // SAFETY: Clipboard did not assume ownership after error.
        let _ = unsafe { GlobalFree(Some(hdrop_mem)) };
        return Err(ShellError::Windows(format!("写入 CF_HDROP 失败: {e}")));
    }

    let effect_res: Result<(), ShellError> = (|| {
        // SAFETY: Static UTF-16 clipboard format name.
        let drop_effect_fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
        if drop_effect_fmt == 0 {
            return Err(ShellError::Windows(
                "注册 Preferred DropEffect 剪贴板格式失败".to_string(),
            ));
        }
        let effect_val: u32 = match mode {
            ClipboardMode::Copy => 1,
            ClipboardMode::Cut => 2,
        };
        // SAFETY: Allocates 4 bytes for DWORD drop effect.
        let heffect = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4) }
            .map_err(|e| ShellError::Windows(format!("分配 Preferred DropEffect 内存失败: {e}")))?;
        // SAFETY: Locking freshly allocated 4-byte block.
        let ptr = unsafe { GlobalLock(heffect) };
        if ptr.is_null() {
            // SAFETY: Free allocation on lock failure.
            let _ = unsafe { GlobalFree(Some(heffect)) };
            return Err(ShellError::Windows(
                "锁定 Preferred DropEffect 内存失败".to_string(),
            ));
        }
        // SAFETY: `ptr` holds 4 writable bytes.
        unsafe {
            std::ptr::write(ptr.cast::<u32>(), effect_val);
            let _ = GlobalUnlock(heffect);
        }
        // SAFETY: Handoff to system clipboard; free on error.
        if let Err(e) = unsafe { SetClipboardData(drop_effect_fmt, Some(HANDLE(heffect.0))) } {
            // SAFETY: Free allocation not accepted by clipboard.
            let _ = unsafe { GlobalFree(Some(heffect)) };
            return Err(ShellError::Windows(format!(
                "写入 Preferred DropEffect 失败: {e}"
            )));
        }
        Ok(())
    })();

    if let Err(err) = effect_res
        && mode == ClipboardMode::Cut
    {
        // Never leave an unmarked CF_HDROP behind after a failed Cut (would behave like Copy).
        // SAFETY: Clipboard is still open by this thread.
        let _ = unsafe { EmptyClipboard() };
        return Err(err);
    }

    // SAFETY: Clipboard is still open by this thread; capture exact post-write sequence number.
    Ok(unsafe { GetClipboardSequenceNumber() })
}

/// Atomically empty the Windows clipboard ONLY if `GetClipboardSequenceNumber()` still matches
/// `expected_seq` while holding the clipboard lock. Returns `Ok(Some(new_seq))` captured in-lock
/// when cleared, or `Ok(None)` when another write already superseded `expected_seq`.
#[cfg(windows)]
pub fn clear_clipboard_if_seq_matches(expected_seq: u32) -> Result<Option<u32>, ShellError> {
    use windows::Win32::System::DataExchange::{EmptyClipboard, GetClipboardSequenceNumber};

    // Pass `None` so `EmptyClipboard()` succeeds even if the initiating window already closed.
    let Some(_guard) = open_clipboard_with_retry(None, Some(expected_seq))? else {
        return Ok(None);
    };
    // SAFETY: Clipboard is open by this thread and sequence matched `expected_seq`.
    unsafe { EmptyClipboard() }
        .map_err(|e| ShellError::Windows(format!("清空系统剪贴板失败: {e}")))?;
    // SAFETY: Capture post-empty sequence number while still holding the clipboard lock.
    Ok(Some(unsafe { GetClipboardSequenceNumber() }))
}

#[cfg(not(windows))]
pub fn clear_clipboard_if_seq_matches(_expected_seq: u32) -> Result<Option<u32>, ShellError> {
    Ok(None)
}

/// Reconcile a claimed Cut clipboard after its Move transfer finishes, releasing the caller's
/// reference on the process-wide claim unconditionally on exit:
/// - `full_consume == true`: empties clipboard atomically if sequence still equals `expected_seq`.
/// - `full_consume == false` (partial move): probes disk OUTSIDE the clipboard lock, removing only
///   paths confirmed `ErrorKind::NotFound` (preserving items on transient permission/offline errors).
#[cfg(windows)]
pub fn reconcile_cut_clipboard(
    hwnd_raw: isize,
    expected_seq: u32,
    full_consume: bool,
) -> Result<ClipboardClearOutcome, ShellError> {
    let _release = ClaimReleaseGuard(expected_seq);
    if full_consume {
        return match clear_clipboard_if_seq_matches(expected_seq)? {
            Some(new_seq) => Ok(ClipboardClearOutcome::Cleared { new_seq }),
            None => Ok(ClipboardClearOutcome::SkippedChanged),
        };
    }

    let (paths, mode, seq) = read_clipboard_files_with_seq(hwnd_raw)?;
    if seq != expected_seq || mode != ClipboardMode::Cut {
        return Ok(ClipboardClearOutcome::SkippedChanged);
    }
    let original_len = paths.len();
    let remaining: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| {
            !matches!(
                std::fs::symlink_metadata(p),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound
            )
        })
        .collect();

    if remaining.is_empty() {
        return match clear_clipboard_if_seq_matches(expected_seq)? {
            Some(new_seq) => Ok(ClipboardClearOutcome::Cleared { new_seq }),
            None => Ok(ClipboardClearOutcome::SkippedChanged),
        };
    }
    if remaining.len() == original_len || hwnd_raw == 0 {
        return Ok(ClipboardClearOutcome::SkippedChanged);
    }
    let Some(_guard) = open_clipboard_with_retry(Some(hwnd_raw), Some(expected_seq))? else {
        return Ok(ClipboardClearOutcome::SkippedChanged);
    };
    let new_seq = write_clipboard_payload_locked(&remaining, ClipboardMode::Cut)?;
    Ok(ClipboardClearOutcome::Trimmed { new_seq, remaining })
}

#[cfg(not(windows))]
pub fn reconcile_cut_clipboard(
    _hwnd_raw: isize,
    expected_seq: u32,
    _full_consume: bool,
) -> Result<ClipboardClearOutcome, ShellError> {
    let _release = ClaimReleaseGuard(expected_seq);
    Ok(ClipboardClearOutcome::SkippedChanged)
}

/// Write paths to the Windows clipboard, optionally checking `expected_seq` INSIDE `OpenClipboard`
/// before calling `EmptyClipboard()` so concurrent writes are never clobbered.
/// Returns `Ok(Some(new_seq))` on write or `Ok(None)` if `expected_seq` did not match.
#[cfg(windows)]
pub fn write_clipboard_files_checked(
    hwnd_raw: isize,
    paths: &[PathBuf],
    mode: ClipboardMode,
    expected_seq: Option<u32>,
) -> Result<Option<u32>, ShellError> {
    if paths.is_empty() {
        return Ok(Some(clipboard_sequence_number()));
    }
    let Some(_guard) = open_clipboard_with_retry(Some(hwnd_raw), expected_seq)? else {
        return Ok(None);
    };
    write_clipboard_payload_locked(paths, mode).map(Some)
}

#[cfg(not(windows))]
pub fn write_clipboard_files_checked(
    _hwnd_raw: isize,
    _paths: &[PathBuf],
    _mode: ClipboardMode,
    _expected_seq: Option<u32>,
) -> Result<Option<u32>, ShellError> {
    Ok(Some(0))
}

/// Write paths to the native Windows clipboard (`CF_HDROP` + `Preferred DropEffect`).
pub fn write_clipboard_files(
    hwnd_raw: isize,
    paths: &[PathBuf],
    mode: ClipboardMode,
) -> Result<u32, ShellError> {
    write_clipboard_files_checked(hwnd_raw, paths, mode, None)?
        .ok_or_else(|| ShellError::Windows("无法打开系统剪贴板".to_string()))
}

/// Read file list, Copy/Cut mode (`CF_HDROP` + `Preferred DropEffect`), and the FINAL
/// `GetClipboardSequenceNumber()` captured AFTER both `GetClipboardData` calls complete (so
/// delayed rendering `WM_RENDERFORMAT` increments are reflected accurately inside the lock).
#[cfg(windows)]
pub fn read_clipboard_files_with_seq(
    hwnd_raw: isize,
) -> Result<(Vec<PathBuf>, ClipboardMode, u32), ShellError> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        GetClipboardData, GetClipboardSequenceNumber, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::core::w;

    let Some(_guard) = open_clipboard_with_retry(Some(hwnd_raw), None)? else {
        return Err(ShellError::Windows("无法读取系统剪贴板".to_string()));
    };

    // SAFETY: Clipboard is open; `GetClipboardData` returns a system-owned handle.
    let Ok(hdrop_handle) = (unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }) else {
        // SAFETY: Capture sequence number before releasing clipboard lock.
        let seq = unsafe { GetClipboardSequenceNumber() };
        return Ok((Vec::new(), ClipboardMode::Copy, seq));
    };
    let hdrop = HDROP(hdrop_handle.0);

    // SAFETY: Query number of dropped file entries with index `0xFFFF_FFFF`.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
    let mut files = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: Query required UTF-16 length for entry `idx`.
        let len = unsafe { DragQueryFileW(hdrop, idx, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        // SAFETY: `buf` has space for `len + 1` UTF-16 code units.
        let copied = unsafe { DragQueryFileW(hdrop, idx, Some(&mut buf)) };
        if copied > 0 {
            files.push(PathBuf::from(String::from_utf16_lossy(
                &buf[..copied as usize],
            )));
        }
    }

    let mut clip_mode = ClipboardMode::Copy;
    // SAFETY: Query optional `Preferred DropEffect` DWORD.
    let drop_effect_fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if drop_effect_fmt != 0 {
        // SAFETY: Clipboard is open by this thread; returns a system-owned handle if present.
        if let Ok(effect_handle) = unsafe { GetClipboardData(drop_effect_fmt) } {
            let hglobal = HGLOBAL(effect_handle.0);
            // SAFETY: Clipboard handle is valid while clipboard remains open; verify >= 4 bytes
            // before reading so a malformed <4-byte payload from another process cannot cause UB.
            if unsafe { GlobalSize(hglobal) } >= std::mem::size_of::<u32>() {
                // SAFETY: Lock clipboard DWORD memory while clipboard remains open.
                let ptr = unsafe { GlobalLock(hglobal) };
                if !ptr.is_null() {
                    // SAFETY: `GlobalSize >= 4` verified above; `read_unaligned` avoids alignment UB.
                    let effect = unsafe { std::ptr::read_unaligned(ptr.cast::<u32>()) };
                    // SAFETY: Match `GlobalLock`.
                    let _ = unsafe { GlobalUnlock(hglobal) };
                    if (effect & 2) != 0 {
                        clip_mode = ClipboardMode::Cut;
                    }
                }
            }
        }
    }

    // Capture sequence number AFTER all `GetClipboardData` calls so any `WM_RENDERFORMAT`
    // delayed-rendering increments are included in the final sequence token.
    // SAFETY: Clipboard is still open by this thread.
    let seq = unsafe { GetClipboardSequenceNumber() };
    Ok((files, clip_mode, seq))
}

#[cfg(not(windows))]
pub fn read_clipboard_files_with_seq(
    _hwnd_raw: isize,
) -> Result<(Vec<PathBuf>, ClipboardMode, u32), ShellError> {
    Ok((Vec::new(), ClipboardMode::Copy, 0))
}

/// Read file list and Copy/Cut mode (`CF_HDROP` + `Preferred DropEffect`) from the Windows
/// clipboard without performing the filesystem transfer yet.
pub fn read_clipboard_files(hwnd_raw: isize) -> Result<(Vec<PathBuf>, ClipboardMode), ShellError> {
    let (files, mode, _) = read_clipboard_files_with_seq(hwnd_raw)?;
    Ok((files, mode))
}

#[cfg(windows)]
fn execute_sh_file_paste(
    hwnd_raw: isize,
    sources: &[PathBuf],
    mode: ClipboardMode,
    seq: u32,
    target_dir: &Path,
) -> Result<(FileOpOutcome, Option<u32>), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        FO_COPY, FO_MOVE, FOF_ALLOWUNDO, FOF_RENAMEONCOLLISION, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    use windows::core::PCWSTR;

    if sources.is_empty() {
        return Ok((FileOpOutcome::Completed(0), None));
    }
    let from_buf = super::build_double_nul_paths(sources);
    let to_buf = super::build_double_nul_paths(&[target_dir.to_path_buf()]);
    let func = match mode {
        ClipboardMode::Copy => FO_COPY,
        ClipboardMode::Cut => FO_MOVE,
    };
    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND(hwnd_raw as *mut c_void),
        wFunc: func,
        pFrom: PCWSTR(from_buf.as_ptr()),
        pTo: PCWSTR(to_buf.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION).0 as u16,
        ..Default::default()
    };
    // SAFETY: Both `from_buf` and `to_buf` are double-NUL UTF-16 lists alive across the call.
    let rc = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() {
        return Ok((FileOpOutcome::Aborted, None));
    }
    if rc != 0 {
        return Err(ShellError::Windows(format!(
            "粘贴文件失败 (SHFileOperationW code={rc})"
        )));
    }
    let cleared_seq = if mode == ClipboardMode::Cut {
        clear_clipboard_if_seq_matches(seq).ok().flatten()
    } else {
        None
    };
    Ok((FileOpOutcome::Completed(sources.len()), cleared_seq))
}

/// Paste files from the Windows system clipboard (`CF_HDROP`) into `target_dir`.
/// Consumes (clears) the system clipboard on successful `Cut` paste if unchanged.
#[cfg(windows)]
pub fn paste_clipboard_files(
    hwnd_raw: isize,
    target_dir: &Path,
) -> Result<FileOpOutcome, ShellError> {
    let (sources, mode, seq) = read_clipboard_files_with_seq(hwnd_raw)?;
    Ok(execute_sh_file_paste(hwnd_raw, &sources, mode, seq, target_dir)?.0)
}

#[cfg(not(windows))]
pub fn paste_clipboard_files(
    _hwnd_raw: isize,
    _target_dir: &Path,
) -> Result<FileOpOutcome, ShellError> {
    Ok(FileOpOutcome::Completed(0))
}

/// Single-read verified paste: reads clipboard once, checks `expected_seq`, `expected_mode`, and
/// `expected_paths` against that exact snapshot, and executes `SHFileOperationW` strictly on the
/// verified paths so desktop E2E tests can never move a concurrently copied user file.
#[cfg(windows)]
pub fn paste_clipboard_files_if_matches(
    hwnd_raw: isize,
    target_dir: &Path,
    expected_seq: u32,
    expected_mode: ClipboardMode,
    expected_paths: &[PathBuf],
) -> Result<Option<(FileOpOutcome, Option<u32>)>, ShellError> {
    let (sources, mode, seq) = read_clipboard_files_with_seq(hwnd_raw)?;
    if seq != expected_seq || mode != expected_mode || sources != expected_paths {
        return Ok(None);
    }
    execute_sh_file_paste(hwnd_raw, &sources, mode, seq, target_dir).map(Some)
}

#[cfg(not(windows))]
pub fn paste_clipboard_files_if_matches(
    _hwnd_raw: isize,
    _target_dir: &Path,
    _expected_seq: u32,
    _expected_mode: ClipboardMode,
    _expected_paths: &[PathBuf],
) -> Result<Option<(FileOpOutcome, Option<u32>)>, ShellError> {
    Ok(None)
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
