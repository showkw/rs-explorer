use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::{Receiver, unbounded};

use super::{
    IPC_ACK_FRAME, IpcCommand, MAX_IPC_FRAME_BYTES, decode_ipc_message, encode_ipc_message,
};

const CLIENT_IO_TIMEOUT_MS: u32 = 1500;
const SERVER_FRAME_TIMEOUT_MS: u32 = 2000;

/// Compute a deterministic, privacy-safe local Windows Named Pipe path derived from the process's
/// real Windows security token SID and Terminal Services session ID (never raw usernames or env).
#[must_use]
pub fn default_pipe_name() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let (sid_bytes, session_id) = current_token_sid_and_session();
    for b in sid_bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for b in session_id.to_le_bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!(r"\\.\pipe\rs-explorer-v1-{hash:016x}")
}

#[cfg(windows)]
struct WinHandle(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for WinHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closes owned Win32 kernel handle on scope exit.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
fn current_token_sid_and_session() -> (Vec<u8>, u32) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = HANDLE::default();
    // SAFETY: Opens current process token read-only for `TokenUser` SID & `TokenSessionId`.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return (Vec::new(), 0);
    }
    let guard = WinHandle(token);
    let sid = query_token_sid_bytes(guard.0);
    let session_id = query_token_session_id(guard.0).unwrap_or(0);
    (sid, session_id)
}

#[cfg(windows)]
fn query_token_session_id(token: windows::Win32::Foundation::HANDLE) -> Option<u32> {
    use windows::Win32::Security::{GetTokenInformation, TokenSessionId};

    let mut session_id = 0u32;
    let mut returned = 0u32;
    // SAFETY: Reads exact `DWORD` Terminal Services session ID from the security token.
    unsafe {
        GetTokenInformation(
            token,
            TokenSessionId,
            Some((&mut session_id as *mut u32).cast()),
            std::mem::size_of::<u32>() as u32,
            &mut returned,
        )
    }
    .ok()
    .map(|()| session_id)
}

#[cfg(windows)]
fn query_token_sid_bytes(token: windows::Win32::Foundation::HANDLE) -> Vec<u8> {
    use windows::Win32::Security::{GetLengthSid, GetTokenInformation, TOKEN_USER, TokenUser};

    let mut needed = 0u32;
    // SAFETY: First call queries required buffer size for `TOKEN_USER`.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
    if needed < std::mem::size_of::<TOKEN_USER>() as u32 || needed > 4096 {
        return Vec::new();
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: `buf` is sized to `needed` bytes for `GetTokenInformation`.
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
    }
    .is_err()
    {
        return Vec::new();
    }
    // SAFETY: Buffer starts with a valid `TOKEN_USER` written by `GetTokenInformation`.
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    if user.User.Sid.is_invalid() {
        return Vec::new();
    }
    // SAFETY: `user.User.Sid` is valid for the lifetime of `buf`.
    let sid_len = unsafe { GetLengthSid(user.User.Sid) } as usize;
    if sid_len == 0 || sid_len > 256 {
        return Vec::new();
    }
    // SAFETY: Copies raw SID bytes strictly within `sid_len`.
    unsafe { std::slice::from_raw_parts(user.User.Sid.0.cast::<u8>(), sid_len) }.to_vec()
}

#[cfg(not(windows))]
fn current_token_sid_and_session() -> (Vec<u8>, u32) {
    (Vec::new(), 0)
}

#[cfg(windows)]
fn await_overlapped(
    handle: windows::Win32::Foundation::HANDLE,
    ov: &windows::Win32::System::IO::OVERLAPPED,
    started: windows::core::Result<()>,
    io_ev: windows::Win32::Foundation::HANDLE,
    stop_ev: Option<windows::Win32::Foundation::HANDLE>,
    timeout_ms: u32,
) -> Option<u32> {
    use windows::Win32::Foundation::{ERROR_IO_PENDING, GetLastError, WAIT_OBJECT_0};
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult};
    use windows::Win32::System::Threading::{WaitForMultipleObjects, WaitForSingleObject};

    let mut transferred = 0u32;
    if started.is_ok() {
        // SAFETY: Retrieves byte count for synchronously completed overlapped op.
        return unsafe { GetOverlappedResult(handle, ov, &mut transferred, false) }
            .ok()
            .map(|()| transferred);
    }
    // SAFETY: Reads immediate Win32 error following overlapped API call.
    if unsafe { GetLastError() } != ERROR_IO_PENDING {
        return None;
    }
    let signaled = match stop_ev {
        Some(stop) => {
            let handles = [io_ev, stop];
            // SAFETY: Waits for either I/O completion or non-blocking shutdown event.
            let w = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
            w == WAIT_OBJECT_0
        }
        None => {
            // SAFETY: Waits up to `timeout_ms` for single overlapped I/O event.
            let w = unsafe { WaitForSingleObject(io_ev, timeout_ms) };
            w == WAIT_OBJECT_0
        }
    };
    if signaled {
        // SAFETY: Event signaled; retrieves completed transfer count without blocking.
        unsafe { GetOverlappedResult(handle, ov, &mut transferred, false) }
            .ok()
            .map(|()| transferred)
    } else {
        // SAFETY: Cancels timed-out/aborted overlapped I/O before caller drops stack `OVERLAPPED`.
        let _ = unsafe { CancelIoEx(handle, Some(ov)) };
        // SAFETY: Waits for kernel to release `ov` after cancellation.
        let _ = unsafe { GetOverlappedResult(handle, ov, &mut transferred, true) };
        None
    }
}

/// Forward `path` (or focus request) to an already-running primary `rs-explorer` instance.
/// Returns `true` ONLY after the primary instance decodes, enqueues, and ACKs the request.
#[must_use]
pub fn try_forward_to_running_instance(path: Option<&Path>) -> bool {
    let pipe = default_pipe_name();
    try_forward_to_pipe(&pipe, path)
}

#[cfg(windows)]
pub(crate) fn try_forward_to_pipe(pipe_name: &str, path: Option<&Path>) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
        OPEN_EXISTING, ReadFile, WriteFile,
    };
    use windows::Win32::System::IO::OVERLAPPED;
    use windows::Win32::System::Pipes::WaitNamedPipeW;
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent};
    use windows::core::PCWSTR;

    let Some(payload) = encode_ipc_message(path) else {
        return false;
    };
    let wide: Vec<u16> = std::ffi::OsStr::new(pipe_name)
        .encode_wide()
        .chain(Some(0))
        .collect();

    let mut opened = None;
    for _ in 0..3 {
        // SAFETY: Opens existing local Named Pipe with overlapped I/O for bounded timeouts.
        match unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        } {
            Ok(h) => {
                opened = Some(WinHandle(h));
                break;
            }
            Err(_) => {
                // SAFETY: Waits briefly if a primary server exists and is momentarily busy.
                if !unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 150) }.as_bool() {
                    break;
                }
            }
        }
    }
    let Some(pipe) = opened else {
        return false;
    };
    // SAFETY: Creates manual-reset Win32 event for bounded overlapped client I/O.
    let Ok(ev_raw) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
        return false;
    };
    let ev = WinHandle(ev_raw);

    let mut ov_w = OVERLAPPED {
        hEvent: ev.0,
        ..Default::default()
    };
    // SAFETY: `payload` and `ov_w` outlive `await_overlapped` (which cancels on timeout).
    let w_start = unsafe { WriteFile(pipe.0, Some(&payload), None, Some(&mut ov_w)) };
    if await_overlapped(pipe.0, &ov_w, w_start, ev.0, None, CLIENT_IO_TIMEOUT_MS)
        != Some(payload.len() as u32)
    {
        return false;
    }

    // SAFETY: Resets manual-reset event before waiting on server ACK frame.
    let _ = unsafe { ResetEvent(ev.0) };
    let mut ack_buf = [0u8; 16];
    let mut ov_r = OVERLAPPED {
        hEvent: ev.0,
        ..Default::default()
    };
    // SAFETY: `ack_buf` and `ov_r` outlive `await_overlapped`.
    let r_start = unsafe { ReadFile(pipe.0, Some(&mut ack_buf), None, Some(&mut ov_r)) };
    let Some(read) = await_overlapped(pipe.0, &ov_r, r_start, ev.0, None, CLIENT_IO_TIMEOUT_MS)
    else {
        return false;
    };
    &ack_buf[..(read as usize).min(ack_buf.len())] == IPC_ACK_FRAME
}

#[cfg(not(windows))]
pub(crate) fn try_forward_to_pipe(_pipe_name: &str, _path: Option<&Path>) -> bool {
    false
}

/// Zero-CPU background Named Pipe server delivering verified local open commands to the primary UI.
pub struct IpcServer {
    rx: Receiver<IpcCommand>,
    stop: Arc<AtomicBool>,
    #[cfg(windows)]
    stop_event: usize,
}

impl IpcServer {
    /// Atomically elect this process as the single primary IPC listener (`FILE_FLAG_FIRST_PIPE_INSTANCE`).
    #[must_use]
    pub fn start_default() -> Option<Self> {
        Self::start_named(default_pipe_name())
    }

    #[must_use]
    pub fn start_named(pipe_name: String) -> Option<Self> {
        #[cfg(windows)]
        {
            start_windows_pipe_server(&pipe_name)
        }
        #[cfg(not(windows))]
        {
            let _ = pipe_name;
            None
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<IpcCommand> {
        &self.rx
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        #[cfg(windows)]
        {
            use std::ffi::c_void;
            use windows::Win32::Foundation::{CloseHandle, HANDLE};
            use windows::Win32::System::Threading::SetEvent;
            let h = HANDLE(self.stop_event as *mut c_void);
            if !h.is_invalid() {
                // SAFETY: Non-blocking wakeup of overlapped `WaitForMultipleObjects`.
                let _ = unsafe { SetEvent(h) };
                // SAFETY: Releases owner's duplicate event handle.
                let _ = unsafe { CloseHandle(h) };
            }
        }
    }
}

#[cfg(windows)]
fn start_windows_pipe_server(pipe_name: &str) -> Option<IpcServer> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
    };
    use windows::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess};
    use windows::core::PCWSTR;

    let wide: Vec<u16> = std::ffi::OsStr::new(pipe_name)
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: Local-only exclusive first-instance pipe with overlapped I/O & 32 KiB buffer.
    let pipe_raw = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            256,
            MAX_IPC_FRAME_BYTES as u32,
            SERVER_FRAME_TIMEOUT_MS,
            None,
        )
    };
    if pipe_raw.is_invalid() {
        return None;
    }
    let pipe = WinHandle(pipe_raw);
    // SAFETY: Manual-reset Win32 event for instant non-blocking shutdown signal.
    let stop_ev_thread =
        WinHandle(unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?);
    let mut stop_ev_owner = HANDLE::default();
    // SAFETY: Duplicates stop event so `Drop` and worker thread own independent handles.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            stop_ev_thread.0,
            GetCurrentProcess(),
            &mut stop_ev_owner,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .ok()?;
    let owner_guard = WinHandle(stop_ev_owner);

    let (my_sid, my_session) = current_token_sid_and_session();
    let (tx, rx) = unbounded();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let pipe_addr = pipe.0.0 as usize;
    let stop_addr = stop_ev_thread.0.0 as usize;

    let spawned = thread::Builder::new()
        .name("rs-explorer-ipc".to_string())
        .spawn(move || {
            run_pipe_server(pipe_addr, stop_addr, &thread_stop, &my_sid, my_session, &tx);
        })
        .is_ok();
    if !spawned {
        return None;
    }
    // Ownership of `pipe` and `stop_ev_thread` transferred to the spawned thread; `owner_guard` to `IpcServer`.
    std::mem::forget(pipe);
    std::mem::forget(stop_ev_thread);
    let stop_event = owner_guard.0.0 as usize;
    std::mem::forget(owner_guard);

    Some(IpcServer {
        rx,
        stop,
        stop_event,
    })
}

#[cfg(windows)]
fn verify_pipe_client_peer(
    pipe: windows::Win32::Foundation::HANDLE,
    my_sid: &[u8],
    my_session: u32,
) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Pipes::GetNamedPipeClientProcessId;
    use windows::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut client_pid = 0u32;
    // SAFETY: Queries client PID connected to our local Named Pipe.
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut client_pid) }.is_err() || client_pid == 0 {
        return false;
    }
    // SAFETY: Opens client process solely for limited token SID & session verification.
    let Ok(proc_raw) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, client_pid) })
    else {
        return false;
    };
    let proc_guard = WinHandle(proc_raw);
    let mut tok = HANDLE::default();
    // SAFETY: Opens client token read-only to confirm identical user SID and login session ID.
    if unsafe { OpenProcessToken(proc_guard.0, TOKEN_QUERY, &mut tok) }.is_err() {
        return false;
    }
    let tok_guard = WinHandle(tok);
    let peer_sid = query_token_sid_bytes(tok_guard.0);
    let peer_session = query_token_session_id(tok_guard.0);
    peer_session == Some(my_session) && (my_sid.is_empty() || peer_sid == my_sid)
}

#[cfg(windows)]
fn run_pipe_server(
    pipe_raw: usize,
    stop_raw: usize,
    stop: &AtomicBool,
    my_sid: &[u8],
    my_session: u32,
    tx: &crossbeam_channel::Sender<IpcCommand>,
) {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, HANDLE};
    use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
    use windows::Win32::System::IO::OVERLAPPED;
    use windows::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe};
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, ResetEvent};
    use windows::core::PCWSTR;

    let pipe = WinHandle(HANDLE(pipe_raw as *mut c_void));
    let stop_ev = WinHandle(HANDLE(stop_raw as *mut c_void));
    // SAFETY: Manual-reset Win32 event for overlapped pipe I/O.
    let Ok(io_raw) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
        return;
    };
    let io_ev = WinHandle(io_raw);

    let mut buf = vec![0u8; MAX_IPC_FRAME_BYTES];
    while !stop.load(Ordering::Acquire) {
        // SAFETY: Resets I/O event before starting overlapped `ConnectNamedPipe`.
        let _ = unsafe { ResetEvent(io_ev.0) };
        let mut ov = OVERLAPPED {
            hEvent: io_ev.0,
            ..Default::default()
        };
        // SAFETY: Overlapped connect; `await_overlapped` cancels cleanly on `stop_ev`.
        let start = unsafe { ConnectNamedPipe(pipe.0, Some(&mut ov)) };
        let connected = if start.is_ok() {
            true
        } else {
            // SAFETY: Checks whether client was already connected before `ConnectNamedPipe`.
            if unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
                true
            } else {
                await_overlapped(pipe.0, &ov, start, io_ev.0, Some(stop_ev.0), INFINITE).is_some()
            }
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        if !connected {
            continue;
        }

        if verify_pipe_client_peer(pipe.0, my_sid, my_session) {
            let mut total = 0usize;
            let deadline = std::time::Instant::now()
                + std::time::Duration::from_millis(u64::from(SERVER_FRAME_TIMEOUT_MS));
            while total < buf.len() && !stop.load(Ordering::Acquire) {
                let rem_ms = deadline
                    .checked_duration_since(std::time::Instant::now())
                    .map_or(0, |d| {
                        d.as_millis().min(u128::from(SERVER_FRAME_TIMEOUT_MS)) as u32
                    });
                if rem_ms == 0 {
                    break;
                }
                // SAFETY: Resets event before overlapped read.
                let _ = unsafe { ResetEvent(io_ev.0) };
                let mut ov_r = OVERLAPPED {
                    hEvent: io_ev.0,
                    ..Default::default()
                };
                // SAFETY: Reads bounded slice via overlapped I/O with strict deadline.
                let r_start =
                    unsafe { ReadFile(pipe.0, Some(&mut buf[total..]), None, Some(&mut ov_r)) };
                let Some(read) =
                    await_overlapped(pipe.0, &ov_r, r_start, io_ev.0, Some(stop_ev.0), rem_ms)
                else {
                    break;
                };
                if read == 0 {
                    break;
                }
                total += read as usize;
                if buf[..total].contains(&b'\n') {
                    break;
                }
            }

            if total > 0
                && let Some(cmd) = decode_ipc_message(&buf[..total])
                && tx.send(cmd).is_ok()
            {
                // SAFETY: Resets event before bounded overlapped ACK write.
                let _ = unsafe { ResetEvent(io_ev.0) };
                let mut ov_w = OVERLAPPED {
                    hEvent: io_ev.0,
                    ..Default::default()
                };
                // SAFETY: Sends short ACK confirming command was decoded and enqueued.
                let w_start =
                    unsafe { WriteFile(pipe.0, Some(IPC_ACK_FRAME), None, Some(&mut ov_w)) };
                if await_overlapped(pipe.0, &ov_w, w_start, io_ev.0, Some(stop_ev.0), 500).is_some()
                {
                    // Wait briefly for the client to consume the ACK and close its end (`EOF`)
                    // before calling `DisconnectNamedPipe` so buffered ACK bytes are never discarded.
                    // SAFETY: Resets event before bounded EOF wait.
                    let _ = unsafe { ResetEvent(io_ev.0) };
                    let mut eof_buf = [0u8; 8];
                    let mut ov_eof = OVERLAPPED {
                        hEvent: io_ev.0,
                        ..Default::default()
                    };
                    // SAFETY: Bounded read waiting only for client disconnect after ACK consumption.
                    let e_start =
                        unsafe { ReadFile(pipe.0, Some(&mut eof_buf), None, Some(&mut ov_eof)) };
                    let _ =
                        await_overlapped(pipe.0, &ov_eof, e_start, io_ev.0, Some(stop_ev.0), 500);
                }
            }
        }
        // SAFETY: Disconnects current client while keeping primary pipe instance alive.
        let _ = unsafe { DisconnectNamedPipe(pipe.0) };
    }
    // SAFETY: Ensures pipe is disconnected before RAII `WinHandle` closes handles.
    let _ = unsafe { DisconnectNamedPipe(pipe.0) };
}
