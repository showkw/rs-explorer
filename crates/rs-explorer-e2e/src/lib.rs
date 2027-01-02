use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Locate the newest compiled binary (`rs-explorer.exe` or `bench-probe.exe`) across
/// `target/{quick,debug,release}` (respecting optional `RS_EXPLORER_BIN` override).
#[must_use]
pub fn find_workspace_binary(bin_name: &str) -> Option<PathBuf> {
    if bin_name == "rs-explorer"
        && let Ok(explicit) = std::env::var("RS_EXPLORER_BIN")
        && !explicit.trim().is_empty()
    {
        let p = PathBuf::from(explicit);
        return p.is_file().then_some(p);
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent()?.parent()?;
    let exe = format!("{bin_name}.exe");
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = ["quick", "debug", "release"]
        .into_iter()
        .map(|profile| workspace_root.join("target").join(profile).join(&exe))
        .filter(|p| p.is_file())
        .map(|p| {
            let mtime = p
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (mtime, p)
        })
        .collect();
    candidates.sort_by_key(|(mtime, _)| std::cmp::Reverse(*mtime));
    candidates.into_iter().next().map(|(_, p)| p)
}

/// Set real Windows file attributes (`FILE_ATTRIBUTE_HIDDEN`, `FILE_ATTRIBUTE_READONLY`, etc.).
#[cfg(windows)]
pub fn set_win32_file_attributes(path: &Path, hidden: bool, readonly: bool) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
        FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW,
    };
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut flags = 0u32;
    if hidden {
        flags |= FILE_ATTRIBUTE_HIDDEN.0;
    }
    if readonly {
        flags |= FILE_ATTRIBUTE_READONLY.0;
    }
    if flags == 0 {
        flags = FILE_ATTRIBUTE_NORMAL.0;
    }
    // SAFETY: `wide` is a NUL-terminated UTF-16 path alive across `SetFileAttributesW`.
    unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(flags)) }
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))
}

#[cfg(not(windows))]
pub fn set_win32_file_attributes(
    _path: &Path,
    _hidden: bool,
    _readonly: bool,
) -> std::io::Result<()> {
    Ok(())
}

/// Discovered top-level Windows GUI window belonging to a specific PID.
#[derive(Debug, Clone)]
pub struct FoundWindow {
    pub hwnd: isize,
    pub title: String,
}

/// Enumerate visible top-level windows belonging to `pid` (filtering out IME / zero-title helpers).
#[cfg(windows)]
#[must_use]
pub fn find_main_windows_by_pid(pid: u32) -> Vec<FoundWindow> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };
    use windows::core::BOOL;

    struct SearchCtx {
        target_pid: u32,
        results: Vec<FoundWindow>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points to `SearchCtx` living on the caller stack for `EnumWindows`.
        let ctx = unsafe { &mut *(lparam.0 as *mut SearchCtx) };
        let mut win_pid = 0u32;
        // SAFETY: `hwnd` is supplied by `EnumWindows` and `win_pid` is writable stack memory.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut win_pid)) };
        if win_pid != ctx.target_pid {
            return BOOL(1);
        }
        // SAFETY: Valid HWND from `EnumWindows`.
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return BOOL(1);
        }
        // SAFETY: Valid HWND from `EnumWindows`.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        // SAFETY: `buf` has capacity `len + 1`.
        let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if copied > 0 {
            let title = String::from_utf16_lossy(&buf[..copied as usize]);
            ctx.results.push(FoundWindow {
                hwnd: hwnd.0 as isize,
                title,
            });
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        target_pid: pid,
        results: Vec::new(),
    };
    // SAFETY: `ctx` outlives the synchronous `EnumWindows` callback invocation.
    let _ = unsafe {
        EnumWindows(
            Some(enum_proc),
            LPARAM((&mut ctx as *mut SearchCtx) as isize),
        )
    };
    ctx.results
}

#[cfg(not(windows))]
#[must_use]
pub fn find_main_windows_by_pid(_pid: u32) -> Vec<FoundWindow> {
    Vec::new()
}

/// Gracefully request a Windows GUI process to exit by posting `WM_CLOSE` to its real main window.
#[cfg(windows)]
pub fn post_wm_close(hwnd_raw: isize) -> bool {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

    // SAFETY: `hwnd_raw` is a top-level HWND enumerated for the test child process.
    unsafe {
        PostMessageW(
            Some(HWND(hwnd_raw as *mut c_void)),
            WM_CLOSE,
            WPARAM(0),
            LPARAM(0),
        )
    }
    .is_ok()
}

#[cfg(not(windows))]
pub fn post_wm_close(_hwnd_raw: isize) -> bool {
    false
}

/// Query resident working set memory (in bytes) of a live process via `GetProcessMemoryInfo`.
#[cfg(windows)]
#[must_use]
pub fn query_process_working_set_bytes(pid: u32) -> Option<usize> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    struct Guard(HANDLE);
    impl Drop for Guard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Valid handle opened by `OpenProcess`.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    // SAFETY: Querying our own spawned test child process.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
            false,
            pid,
        )
    }
    .ok()?;
    let _guard = Guard(handle);
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: `counters` is stack-allocated and matches `cb`.
    unsafe { GetProcessMemoryInfo(handle, &mut counters, counters.cb) }.ok()?;
    Some(counters.WorkingSetSize)
}

#[cfg(not(windows))]
#[must_use]
pub fn query_process_working_set_bytes(_pid: u32) -> Option<usize> {
    None
}

/// Poll until the spawned `rs-explorer.exe` child displays a visible window whose title contains
/// `expected_substr`, or fail with diagnostics if the child crashes or times out.
pub fn wait_for_window_title(
    child: &mut Child,
    expected_substr: &str,
    timeout: Duration,
) -> Result<FoundWindow, String> {
    let deadline = Instant::now() + timeout;
    let mut last_titles = Vec::new();
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("rs-explorer 进程提前退出: status={status}"));
        }
        let windows = find_main_windows_by_pid(child.id());
        if let Some(found) = windows.iter().find(|w| w.title.contains(expected_substr)) {
            return Ok(found.clone());
        }
        if !windows.is_empty() {
            last_titles = windows.into_iter().map(|w| w.title).collect();
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Err(format!(
        "在 {:?} 内未找到包含 '{expected_substr}' 的窗口 (已观测窗口: {last_titles:?})",
        timeout
    ))
}

/// Spawn `rs-explorer.exe` with an isolated `APPDATA` directory so E2E runs never overwrite the
/// user's real `%APPDATA%\rs-explorer\config.json` or custom skins.
pub fn spawn_desktop_app(
    exe: &Path,
    initial_dir: &Path,
    isolated_appdata: &Path,
) -> std::io::Result<Child> {
    spawn_desktop_app_custom(exe, Some(initial_dir), isolated_appdata, None)
}

/// Spawn `rs-explorer.exe` with optional startup directory and optional `RS_EXPLORER_LANG` override.
pub fn spawn_desktop_app_custom(
    exe: &Path,
    initial_dir: Option<&Path>,
    isolated_appdata: &Path,
    lang_override: Option<&str>,
) -> std::io::Result<Child> {
    let mut cmd = Command::new(exe);
    if let Some(dir) = initial_dir {
        cmd.arg(dir);
    }
    cmd.env("APPDATA", isolated_appdata);
    cmd.env("RS_EXPLORER_NO_IPC", "1");
    if let Some(lang) = lang_override {
        cmd.env("RS_EXPLORER_LANG", lang);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// RAII guard that snapshots all HGLOBAL-backed clipboard formats (text, DIB images, CF_HDROP,
/// HTML, custom registered formats) and tracks `GetClipboardSequenceNumber` so desktop E2E runs
/// never erase a user's copied images/files or overwrite new content copied during the test.
#[cfg(windows)]
pub struct ClipboardTextRestoreGuard {
    captured_ok: bool,
    has_unpreserved_formats: bool,
    captured_seq: u32,
    saved_formats: Vec<(u32, Vec<u8>)>,
    expected_seq_after_test: Option<u32>,
}

#[cfg(windows)]
impl ClipboardTextRestoreGuard {
    #[must_use]
    pub fn capture() -> Self {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::DataExchange::{
            CloseClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber,
            OpenClipboard,
        };
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

        let mut saved_formats = Vec::new();
        let mut has_unpreserved_formats = false;
        let mut captured_ok = false;
        let mut captured_seq = 0u32;

        // SAFETY: Standard clipboard open/enumerate/close on test thread.
        if unsafe { OpenClipboard(None) }.is_ok() {
            captured_ok = true;
            let mut fmt = 0u32;
            loop {
                // SAFETY: Clipboard is open by this thread.
                fmt = unsafe { EnumClipboardFormats(fmt) };
                if fmt == 0 {
                    break;
                }
                // Skip GDI handle formats (`CF_BITMAP=2`, `CF_METAFILEPICT=3`, `CF_PALETTE=9`,
                // `CF_ENHMETAFILE=14`) that are not HGLOBAL blocks; mark them so we don't wipe them.
                if matches!(fmt, 2 | 3 | 9 | 14) {
                    has_unpreserved_formats = true;
                    continue;
                }
                // SAFETY: Clipboard is open.
                let Ok(handle) = (unsafe { GetClipboardData(fmt) }) else {
                    has_unpreserved_formats = true;
                    continue;
                };
                let hg = HGLOBAL(handle.0);
                // SAFETY: Valid HGLOBAL clipboard block while clipboard is open.
                let size = unsafe { GlobalSize(hg) };
                if size == 0 || size > 64 * 1024 * 1024 {
                    has_unpreserved_formats = true;
                    continue;
                }
                // SAFETY: Lock block to copy raw bytes.
                let ptr = unsafe { GlobalLock(hg) };
                if ptr.is_null() {
                    has_unpreserved_formats = true;
                    continue;
                }
                // SAFETY: Reading `size` bytes bounded by `GlobalSize`.
                let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec();
                // SAFETY: Matching `GlobalLock`.
                let _ = unsafe { GlobalUnlock(hg) };
                saved_formats.push((fmt, bytes));
            }
            // Capture final sequence inside the clipboard lock after any delayed-render reads.
            // SAFETY: Clipboard is still open by this thread.
            captured_seq = unsafe { GetClipboardSequenceNumber() };
            // SAFETY: Matching `OpenClipboard`.
            let _ = unsafe { CloseClipboard() };
        }

        Self {
            captured_ok,
            has_unpreserved_formats,
            captured_seq,
            saved_formats,
            expected_seq_after_test: None,
        }
    }

    /// Returns `true` only when the user's current clipboard was captured losslessly so the test
    /// may safely exercise live `CF_HDROP` writes and restore exact prior contents afterward.
    #[must_use]
    pub const fn can_safely_test(&self) -> bool {
        self.captured_ok && !self.has_unpreserved_formats
    }

    /// Record an exact in-lock confirmed sequence number returned by a clipboard write/clear so
    /// a concurrent external user copy can never be misattributed to the test.
    pub fn record_confirmed_sequence(&mut self, seq: u32) {
        self.expected_seq_after_test = Some(seq);
    }

    /// Return the exact expected clipboard sequence number required before the next test mutation,
    /// or `None` if clipboard contents were not losslessly captured.
    #[must_use]
    pub const fn current_expected_seq(&self) -> Option<u32> {
        if !self.can_safely_test() {
            return None;
        }
        match self.expected_seq_after_test {
            Some(seq) => Some(seq),
            None => Some(self.captured_seq),
        }
    }

    /// Record the clipboard sequence number right after the test mutates the clipboard.
    pub fn record_expected_sequence(&mut self) {
        use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
        // SAFETY: Stateless Win32 query returning clipboard change sequence counter.
        self.expected_seq_after_test = Some(unsafe { GetClipboardSequenceNumber() });
    }

    /// Verify the live Windows clipboard `CF_HDROP` payload matches `expected_paths` verbatim so
    /// desktop E2E tests can never paste or move a user's external files into a temporary directory.
    #[must_use]
    pub fn verify_hdrop_matches(&self, expected_paths: &[PathBuf]) -> bool {
        use windows::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardData, OpenClipboard,
        };
        use windows::Win32::System::Ole::CF_HDROP;
        use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

        // SAFETY: Standard clipboard read-only inspection on test thread.
        if unsafe { OpenClipboard(None) }.is_err() {
            return false;
        }
        let mut actual = Vec::new();
        // SAFETY: Clipboard is open by this thread.
        if let Ok(handle) = unsafe { GetClipboardData(u32::from(CF_HDROP.0)) } {
            let hdrop = HDROP(handle.0);
            // SAFETY: Query number of files in `CF_HDROP`.
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
            for i in 0..count {
                // SAFETY: Query required UTF-16 length for index `i`.
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                // SAFETY: `buf` fits `len + 1` UTF-16 code units.
                let written = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
                if written > 0 {
                    actual.push(PathBuf::from(String::from_utf16_lossy(
                        &buf[..written as usize],
                    )));
                }
            }
        }
        // SAFETY: Matching `OpenClipboard`.
        let _ = unsafe { CloseClipboard() };

        actual.len() == expected_paths.len()
            && actual
                .iter()
                .zip(expected_paths.iter())
                .all(|(a, b)| a == b)
    }

    /// Verify no external desktop app has modified the clipboard since our last test write.
    #[must_use]
    pub fn still_owns_clipboard(&self) -> bool {
        use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
        match self.expected_seq_after_test {
            Some(expected) => {
                // SAFETY: Stateless Win32 query.
                unsafe { GetClipboardSequenceNumber() == expected }
            }
            None => {
                // Protect against an external user copy between `capture()` and first test write.
                // SAFETY: Stateless Win32 query.
                self.can_safely_test()
                    && unsafe { GetClipboardSequenceNumber() == self.captured_seq }
            }
        }
    }
}

#[cfg(windows)]
impl Drop for ClipboardTextRestoreGuard {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
        use windows::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
            SetClipboardData,
        };
        use windows::Win32::System::Memory::{
            GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
        };

        // Never empty or restore unless we captured losslessly AND actually performed a test write.
        let Some(expected) = self.expected_seq_after_test else {
            return;
        };
        if !self.can_safely_test() {
            return;
        }

        // Open clipboard FIRST, then verify sequence number while holding the clipboard lock so
        // an external user copy cannot slip in between check and `EmptyClipboard`.
        // SAFETY: Best-effort restore of captured clipboard formats after test finishes.
        if unsafe { OpenClipboard(None) }.is_ok() {
            // SAFETY: Clipboard is open by this thread.
            let current = unsafe { GetClipboardSequenceNumber() };
            if current == expected {
                // SAFETY: Clipboard is open and still owned by our test write.
                let _ = unsafe { EmptyClipboard() };
                for (fmt, bytes) in &self.saved_formats {
                    // SAFETY: Allocating movable clipboard buffer.
                    if let Ok(hg) = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) } {
                        // SAFETY: Locking fresh buffer.
                        let ptr = unsafe { GlobalLock(hg) };
                        if !ptr.is_null() {
                            // SAFETY: Copying captured raw format bytes into allocated block.
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    bytes.as_ptr(),
                                    ptr.cast::<u8>(),
                                    bytes.len(),
                                );
                                let _ = GlobalUnlock(hg);
                            }
                            // SAFETY: Handoff to clipboard; free on error.
                            if unsafe { SetClipboardData(*fmt, Some(HANDLE(hg.0))) }.is_err() {
                                // SAFETY: Free rejected clipboard allocation.
                                let _ = unsafe { GlobalFree(Some(HGLOBAL(hg.0))) };
                            }
                        } else {
                            // SAFETY: Free allocation on lock failure.
                            let _ = unsafe { GlobalFree(Some(hg)) };
                        }
                    }
                }
            }
            // SAFETY: Matching `OpenClipboard`.
            let _ = unsafe { CloseClipboard() };
        }
    }
}
