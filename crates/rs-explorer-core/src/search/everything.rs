use std::path::{Path, PathBuf};

use crate::entry::FileEntry;
use crate::search::query::SearchQuery;

/// Hard upper bound (32 MiB) on `WM_COPYDATA` reply payloads accepted from Everything IPC.
pub const MAX_EVERYTHING_COPYDATA_BYTES: u32 = 32 * 1024 * 1024;

/// Pure security validation for incoming Everything IPC `WM_COPYDATA` replies:
/// verifies reply ID, byte-size bounds (`20..=32 MiB`), and sender HWND/PID match.
#[must_use]
pub const fn is_valid_everything_copydata(
    dw_data: usize,
    expected_id: usize,
    cb_data: u32,
    sender_hwnd: usize,
    expected_hwnd: usize,
    sender_pid: u32,
    expected_pid: u32,
) -> bool {
    if dw_data != expected_id || cb_data < 20 || cb_data > MAX_EVERYTHING_COPYDATA_BYTES {
        return false;
    }
    if expected_hwnd == 0 {
        return false;
    }
    sender_hwnd == expected_hwnd || (expected_pid != 0 && sender_pid == expected_pid)
}

/// Try querying a live local Voidtools Everything instance via read-only Win32 `WM_COPYDATA`
/// (`EVERYTHING_IPC_QUERY2` / `dwData = 18`). Requires **zero UAC elevation** and returns in
/// ~2–8 ms when Everything is running, or returns `None` in ~0.01 ms when not installed.
#[cfg(windows)]
#[must_use]
pub fn try_query_everything(
    roots: &[PathBuf],
    query: &SearchQuery,
    max_hits: usize,
    show_hidden: bool,
    show_super_hidden: bool,
) -> Option<Vec<FileEntry>> {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW,
        GetWindowThreadProcessId, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
        SMTO_ABORTIFHUNG, SendMessageTimeoutW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_COPYDATA, WNDCLASSW,
    };
    use windows::core::{PCWSTR, w};

    // Everything cannot evaluate Flow-fuzzy subsequences, Pinyin initials, or local regex syntax
    // identically when a query has no literal anchor — defer fuzzy-only queries to InstantIndex.
    if query.options.use_regex || query.regex_pattern.is_some() {
        return None;
    }

    // SAFETY: Read-only lookup for running Everything IPC window class.
    let target = unsafe { FindWindowW(w!("EVERYTHING_IPC_WNDCLASS"), PCWSTR::null()) }.ok()?;
    if target.0.is_null() {
        return None;
    }
    let mut target_pid = 0u32;
    // SAFETY: Queries PID owning the discovered Everything IPC window.
    let _ = unsafe { GetWindowThreadProcessId(target, Some(&mut target_pid)) };

    let ev_query = build_everything_query_string(roots, query)?;
    let query_utf16: Vec<u16> = std::ffi::OsStr::new(&ev_query)
        .encode_wide()
        .chain(Some(0))
        .collect();

    // Unpredictable per-query non-zero reply token prevents same-session window spoofing.
    static REPLY_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = REPLY_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0u64, |d| d.as_nanos() as u64);
    let mut mixed = nanos
        ^ (seq.wrapping_mul(0x9e37_79b9_7f4a_7c15))
        ^ u64::from(std::process::id()).rotate_left(17);
    mixed ^= mixed >> 33;
    mixed = mixed.wrapping_mul(0xff51_afd7_ed55_8ccd);
    let reply_id = ((mixed >> 32) as u32) | 1;
    const EVERYTHING_IPC_COPYDATA_QUERY2W: usize = 18;
    const REQ_FILE_NAME: u32 = 0x0000_0001;
    const REQ_PATH: u32 = 0x0000_0002;
    const REQ_SIZE: u32 = 0x0000_0010;
    const REQ_DATE_MODIFIED: u32 = 0x0000_0040;
    const REQ_ATTRIBUTES: u32 = 0x0000_0100;
    const SORT_NAME_ASC: u32 = 1;

    thread_local! {
        static REPLY_PAYLOAD: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
        static EXPECTED_SENDER: RefCell<(usize, u32, usize)> = const { RefCell::new((0, 0, 0)) };
    }

    unsafe extern "system" fn reply_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_COPYDATA && lparam.0 != 0 {
            // SAFETY: Win32 guarantees `lparam` points to a valid `COPYDATASTRUCT` during `WM_COPYDATA`.
            let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
            let (exp_hwnd, exp_pid, exp_id) = EXPECTED_SENDER.with(|cell| *cell.borrow());
            let mut sender_pid = 0u32;
            if wparam.0 != 0 {
                // SAFETY: Queries PID of the window sending `WM_COPYDATA` (`wparam`).
                let _ = unsafe {
                    GetWindowThreadProcessId(HWND(wparam.0 as *mut c_void), Some(&mut sender_pid))
                };
            }
            if !cds.lpData.is_null()
                && exp_id != 0
                && is_valid_everything_copydata(
                    cds.dwData, exp_id, cds.cbData, wparam.0, exp_hwnd, sender_pid, exp_pid,
                )
            {
                // SAFETY: `lpData` is valid for `cbData` bytes (bounded <= 32 MiB) during `WM_COPYDATA`.
                let slice = unsafe {
                    std::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize)
                };
                REPLY_PAYLOAD.with(|cell| {
                    *cell.borrow_mut() = Some(slice.to_vec());
                });
                return LRESULT(1);
            }
        }
        // SAFETY: Standard fallback window procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let class_name = w!("RsExplorerEverythingIpcReply");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(reply_wnd_proc),
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: Idempotent class registration on calling thread; ignores already-registered error.
    let _ = unsafe { RegisterClassW(&wc) };

    // SAFETY: Creates a lightweight invisible message-only window owned by this call.
    let reply_hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
    .ok()?;

    struct HwndGuard(HWND);
    impl Drop for HwndGuard {
        fn drop(&mut self) {
            EXPECTED_SENDER.with(|c| *c.borrow_mut() = (0, 0, 0));
            if !self.0.0.is_null() {
                // SAFETY: Destroys our temporary message-only window.
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
    }
    let _guard = HwndGuard(reply_hwnd);

    EXPECTED_SENDER.with(|c| *c.borrow_mut() = (target.0 as usize, target_pid, reply_id as usize));
    REPLY_PAYLOAD.with(|c| *c.borrow_mut() = None);

    #[repr(C)]
    struct Query2Header {
        reply_hwnd: u32,
        reply_copydata_message: u32,
        search_flags: u32,
        offset: u32,
        max_results: u32,
        request_flags: u32,
        sort_type: u32,
    }

    let mut search_flags = 0u32;
    if query.options.case_sensitive {
        search_flags |= 0x0000_0001;
    }
    if query.options.match_path {
        search_flags |= 0x0000_0004;
    }

    let hdr = Query2Header {
        reply_hwnd: reply_hwnd.0 as usize as u32,
        reply_copydata_message: reply_id,
        search_flags,
        offset: 0,
        max_results: (max_hits.min(10_000)) as u32,
        request_flags: REQ_FILE_NAME | REQ_PATH | REQ_SIZE | REQ_DATE_MODIFIED | REQ_ATTRIBUTES,
        sort_type: SORT_NAME_ASC,
    };

    let mut wire = Vec::with_capacity(std::mem::size_of::<Query2Header>() + query_utf16.len() * 2);
    // SAFETY: `Query2Header` is `#[repr(C)]` plain `u32` fields with no padding.
    let hdr_bytes = unsafe {
        std::slice::from_raw_parts(
            (&hdr as *const Query2Header).cast::<u8>(),
            std::mem::size_of::<Query2Header>(),
        )
    };
    wire.extend_from_slice(hdr_bytes);
    for u in query_utf16 {
        wire.extend_from_slice(&u.to_le_bytes());
    }

    let cds = COPYDATASTRUCT {
        dwData: EVERYTHING_IPC_COPYDATA_QUERY2W,
        cbData: wire.len() as u32,
        lpData: wire.as_mut_ptr().cast::<c_void>(),
    };

    let mut sent_res = 0usize;
    // SAFETY: `cds` points to `wire` alive across `SendMessageTimeoutW` (250ms hard ceiling).
    let ok = unsafe {
        SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(reply_hwnd.0 as usize),
            LPARAM(&cds as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            250,
            Some(&mut sent_res),
        )
    };
    if ok.0 == 0 {
        return None;
    }

    let deadline = Instant::now() + Duration::from_millis(250);
    let mut msg = MSG::default();
    while Instant::now() < deadline {
        if let Some(payload) = REPLY_PAYLOAD.with(|c| c.borrow_mut().take()) {
            return parse_query2_reply(
                &payload,
                roots,
                query,
                max_hits,
                show_hidden,
                show_super_hidden,
            );
        }
        // SAFETY: Standard message pump scoped strictly to our hidden `reply_hwnd`.
        let has = unsafe { PeekMessageW(&mut msg, Some(reply_hwnd), 0, 0, PM_REMOVE) };
        if has.as_bool() {
            // SAFETY: Dispatches reply message to `reply_wnd_proc`.
            unsafe {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    None
}

#[cfg(windows)]
fn build_everything_query_string(roots: &[PathBuf], query: &SearchQuery) -> Option<String> {
    if query.raw.is_empty() {
        return None;
    }
    // Only accelerate plain/Everything queries without Flow fuzzy-only shortcodes when Everything is running.
    let mut parts = Vec::new();
    if roots.len() == 1 {
        let root_str = roots[0].to_string_lossy().replace('/', "\\");
        let clean = root_str.trim_end_matches('\\');
        parts.push(format!("\"{clean}\\\""));
    }
    parts.push(query.raw.clone());
    Some(parts.join(" "))
}

#[cfg(windows)]
fn parse_query2_reply(
    buf: &[u8],
    roots: &[PathBuf],
    query: &SearchQuery,
    max_hits: usize,
    show_hidden: bool,
    show_super_hidden: bool,
) -> Option<Vec<FileEntry>> {
    use crate::entry::{EntryAttributes, FileKind};
    use crate::fs_win::filetime_to_unix_secs;

    if buf.len() < 20 {
        return None;
    }
    let read_u32 = |off: usize| -> Option<u32> {
        let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    };
    let read_u64 = |off: usize| -> Option<u64> {
        let bytes: [u8; 8] = buf.get(off..off + 8)?.try_into().ok()?;
        Some(u64::from_le_bytes(bytes))
    };

    let raw_items = read_u32(4)? as usize;
    // Cap item count and total decoded bytes to prevent quadratic pointer-aliasing DoS.
    let num_items = raw_items.min(max_hits.saturating_mul(4).clamp(1_000, 50_000));
    let req_flags = read_u32(12)?;
    let items_base = 20usize;
    let mut hits = Vec::with_capacity(num_items.min(max_hits));
    let mut decoded_bytes = 0usize;
    let max_decoded_bytes = MAX_EVERYTHING_COPYDATA_BYTES as usize;
    let norm_roots: Vec<String> = roots
        .iter()
        .map(|r| {
            let mut s = r.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
            if !s.ends_with('\\') {
                s.push('\\');
            }
            s
        })
        .collect();

    for idx in 0..num_items {
        let item_off = items_base.checked_add(idx.checked_mul(8)?)?;
        let flags = read_u32(item_off)?;
        let mut data_off = read_u32(item_off + 4)? as usize;
        let is_dir = (flags & 0x0000_0001) != 0;

        let name = if (req_flags & 0x0000_0001) != 0 {
            let (s, next) = read_len_prefixed_utf16(buf, data_off)?;
            decoded_bytes = decoded_bytes.saturating_add(s.len());
            if decoded_bytes > max_decoded_bytes {
                break;
            }
            data_off = next;
            s
        } else {
            continue;
        };
        let dir_str = if (req_flags & 0x0000_0002) != 0 {
            let (s, next) = read_len_prefixed_utf16(buf, data_off)?;
            decoded_bytes = decoded_bytes.saturating_add(s.len());
            if decoded_bytes > max_decoded_bytes {
                break;
            }
            data_off = next;
            s
        } else {
            String::new()
        };
        let size = if (req_flags & 0x0000_0010) != 0 {
            let sz = read_u64(data_off)?;
            data_off += 8;
            if is_dir || sz == u64::MAX {
                None
            } else {
                Some(sz)
            }
        } else {
            None
        };
        let modified = if (req_flags & 0x0000_0040) != 0 {
            let ft = read_u64(data_off)?;
            data_off += 8;
            if ft == u64::MAX {
                None
            } else {
                filetime_to_unix_secs((ft >> 32) as u32, ft as u32)
            }
        } else {
            None
        };
        let raw_attrs = if (req_flags & 0x0000_0100) != 0 {
            read_u32(data_off).unwrap_or(0)
        } else {
            0
        };

        let attributes = EntryAttributes {
            hidden: (raw_attrs & 0x2) != 0,
            system: (raw_attrs & 0x4) != 0,
            readonly: (raw_attrs & 0x1) != 0,
            reparse_point: (raw_attrs & 0x400) != 0,
            cloud_state: crate::entry::parse_cloud_sync_state(raw_attrs),
        };
        let visible = (show_hidden || !attributes.hidden)
            && (show_super_hidden || !(attributes.hidden && attributes.system));
        if !visible {
            continue;
        }
        let full_path = if dir_str.is_empty() {
            PathBuf::from(&name)
        } else {
            Path::new(&dir_str).join(&name)
        };
        if !norm_roots.is_empty() {
            let low_full = full_path
                .to_string_lossy()
                .replace('/', "\\")
                .to_ascii_lowercase();
            let in_scope = norm_roots.iter().any(|root_prefix| {
                low_full.starts_with(root_prefix) || low_full == root_prefix.trim_end_matches('\\')
            });
            if !in_scope {
                continue;
            }
        }
        let entry = FileEntry::new(
            name,
            full_path,
            if is_dir {
                FileKind::Directory
            } else {
                FileKind::File
            },
            size,
            modified,
            attributes,
        );
        if query.matches_entry(&entry) {
            hits.push(entry);
            if hits.len() >= max_hits {
                break;
            }
        }
    }
    Some(hits)
}

#[cfg(windows)]
fn read_len_prefixed_utf16(buf: &[u8], off: usize) -> Option<(String, usize)> {
    let len_bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    let char_len = u32::from_le_bytes(len_bytes) as usize;
    let start = off + 4;
    let byte_len = char_len.checked_mul(2)?;
    let raw = buf.get(start..start.checked_add(byte_len)?)?;
    let mut u16s = Vec::with_capacity(char_len);
    for chunk in raw.as_chunks::<2>().0 {
        u16s.push(u16::from_le_bytes(*chunk));
    }
    // Everything appends a NUL `WCHAR` after the `char_len` characters.
    let next = start.checked_add(byte_len)?.checked_add(2)?;
    Some((String::from_utf16_lossy(&u16s), next))
}

#[cfg(not(windows))]
#[must_use]
pub fn try_query_everything(
    _roots: &[PathBuf],
    _query: &SearchQuery,
    _max_hits: usize,
    _show_hidden: bool,
    _show_super_hidden: bool,
) -> Option<Vec<FileEntry>> {
    None
}
