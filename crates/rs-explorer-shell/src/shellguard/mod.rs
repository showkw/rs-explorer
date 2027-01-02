pub mod protocol;
pub(crate) mod thumb_worker;

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};

use crate::icon::{IconPixels, extract_file_thumbnail};

pub use protocol::{
    MAX_FRAME_BYTES, SHELLGUARD_ARG, ShellGuardRequest, ShellGuardResponse, decode_request,
    decode_response, encode_request, encode_response, read_frame, read_request, read_response,
    write_frame, write_request, write_response,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Default timeout per out-of-process thumbnail extraction request.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(4);
/// Default number of consecutive worker crashes/timeouts before opening the circuit breaker.
pub const DEFAULT_MAX_CONSECUTIVE_CRASHES: u32 = 3;
/// Default cooldown duration while the circuit breaker is open.
pub const DEFAULT_CIRCUIT_COOLDOWN: Duration = Duration::from_secs(15);
const SHUTDOWN_GRACE: Duration = Duration::from_millis(250);

/// Entry point for the out-of-process `shellguard` child worker (`current_exe --shellguard`).
/// Initializes a COM STA apartment and serves binary-framed thumbnail requests over stdin/stdout
/// until `Shutdown` or parent EOF. Returns process exit code (`0` on clean exit).
#[must_use]
pub fn run_shellguard_worker() -> i32 {
    #[cfg(windows)]
    let _com = crate::worker_guard::ComStaGuard::init();

    let stdin = io::stdin();
    let stdout = io::stdout();
    run_shellguard_loop(stdin.lock(), stdout.lock(), extract_file_thumbnail)
}

/// Core worker request/response loop decoupled from stdio handles for deterministic unit testing.
pub fn run_shellguard_loop<R, W, F>(mut reader: R, mut writer: W, mut extractor: F) -> i32
where
    R: Read,
    W: Write,
    F: FnMut(&Path, i32) -> Option<IconPixels>,
{
    loop {
        let req = match read_request(&mut reader) {
            Ok(req) => req,
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return 0,
            Err(_) => return 2,
        };

        match req {
            ShellGuardRequest::Ping => {
                if write_response(&mut writer, &ShellGuardResponse::Pong).is_err() {
                    return 0;
                }
            }
            ShellGuardRequest::Shutdown => {
                let _ = write_response(&mut writer, &ShellGuardResponse::AckShutdown);
                return 0;
            }
            ShellGuardRequest::ExtractThumbnail { path, size_px } => {
                let resp = match extractor(&path, size_px) {
                    Some(IconPixels {
                        width,
                        height,
                        bgra,
                    }) => ShellGuardResponse::Thumbnail {
                        width,
                        height,
                        bgra,
                    },
                    None => ShellGuardResponse::NotAvailable,
                };
                let write_res = match encode_response(&resp) {
                    Ok(payload) => write_frame(&mut writer, &payload),
                    Err(_) => write_response(
                        &mut writer,
                        &ShellGuardResponse::Error(
                            "thumbnail exceeds 8 MiB frame limit".to_string(),
                        ),
                    ),
                };
                if write_res.is_err() {
                    return 0;
                }
            }
        }
    }
}

struct ActiveWorker {
    child: Child,
    stdin: ChildStdin,
    resp_rx: Receiver<io::Result<ShellGuardResponse>>,
    reader_thread: Option<JoinHandle<()>>,
    #[cfg(windows)]
    _job: Option<KillOnCloseJob>,
}

#[cfg(windows)]
struct KillOnCloseJob(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
// SAFETY: Win32 anonymous Job Object handles are process-wide kernel handles safely droppable from any thread.
unsafe impl Send for KillOnCloseJob {}

#[cfg(windows)]
impl KillOnCloseJob {
    fn attach_child(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        // SAFETY: Creates an unnamed anonymous Job Object owned by this process.
        let job = unsafe { CreateJobObjectW(None, None) }.ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: Sets `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so OS auto-kills child if parent dies.
        let set_ok = unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if set_ok.is_err() {
            // SAFETY: Close unused Job Object handle on configuration error.
            let _ = unsafe { CloseHandle(job) };
            return None;
        }
        let proc_handle = HANDLE(child.as_raw_handle());
        // SAFETY: `child` holds a valid live process handle while assigning to our Job Object.
        if unsafe { AssignProcessToJobObject(job, proc_handle) }.is_err() {
            // SAFETY: Close unused Job Object handle if assignment fails on restricted hosts.
            let _ = unsafe { CloseHandle(job) };
            return None;
        }
        Some(Self(job))
    }
}

#[cfg(windows)]
impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        // SAFETY: Releases owned Job Object handle; kernel terminates any live child on close.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// Resilient client managing a lazy, isolated `current_exe --shellguard` child worker with
/// per-request timeouts, automatic crash recovery, circuit-breaker backoff, and clean `Drop`.
pub struct ShellGuardClient {
    exe: PathBuf,
    args: Vec<String>,
    timeout: Duration,
    max_consecutive_crashes: u32,
    circuit_cooldown: Duration,
    consecutive_crashes: u32,
    circuit_open_until: Option<Instant>,
    worker: Option<ActiveWorker>,
}

impl ShellGuardClient {
    /// Create a client targeting the current executable invoked with `--shellguard`.
    pub fn new() -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        Ok(Self::with_command(
            exe,
            vec![SHELLGUARD_ARG.to_string()],
            DEFAULT_REQUEST_TIMEOUT,
        ))
    }

    /// Create a client with explicit executable, arguments, and per-request timeout.
    #[must_use]
    pub fn with_command(exe: PathBuf, args: Vec<String>, timeout: Duration) -> Self {
        Self {
            exe,
            args,
            timeout: timeout.max(Duration::from_millis(20)),
            max_consecutive_crashes: DEFAULT_MAX_CONSECUTIVE_CRASHES,
            circuit_cooldown: DEFAULT_CIRCUIT_COOLDOWN,
            consecutive_crashes: 0,
            circuit_open_until: None,
            worker: None,
        }
    }

    /// Override the circuit-breaker crash threshold and cooldown window.
    #[must_use]
    pub fn with_circuit_breaker(mut self, max_crashes: u32, cooldown: Duration) -> Self {
        self.max_consecutive_crashes = max_crashes.max(1);
        self.circuit_cooldown = cooldown;
        self
    }

    /// Returns `true` if a child worker process is currently tracked as active.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    /// Returns `true` if the circuit breaker is currently open due to consecutive worker crashes.
    #[must_use]
    pub fn is_circuit_open(&self) -> bool {
        self.circuit_open_until
            .is_some_and(|until| Instant::now() < until)
    }

    /// Current consecutive crash/timeout streak counter.
    #[must_use]
    pub fn consecutive_crashes(&self) -> u32 {
        self.consecutive_crashes
    }

    /// Send a lightweight liveness `Ping` to the child worker.
    pub fn ping(&mut self) -> io::Result<()> {
        match self.send_request(&ShellGuardRequest::Ping)? {
            ShellGuardResponse::Pong => Ok(()),
            other => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unexpected shellguard ping response: {other:?}"),
            )),
        }
    }

    /// Request thumbnail extraction for `path` at `size_px` inside the isolated sandbox child.
    pub fn extract_thumbnail(
        &mut self,
        path: &Path,
        size_px: i32,
    ) -> io::Result<Option<IconPixels>> {
        let req = ShellGuardRequest::ExtractThumbnail {
            path: path.to_path_buf(),
            size_px,
        };
        match self.send_request(&req)? {
            ShellGuardResponse::Thumbnail {
                width,
                height,
                bgra,
            } => Ok(Some(IconPixels {
                width,
                height,
                bgra,
            })),
            ShellGuardResponse::NotAvailable => Ok(None),
            ShellGuardResponse::Error(msg) => Err(io::Error::other(msg)),
            other => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unexpected shellguard response: {other:?}"),
            )),
        }
    }

    /// Send a raw protocol request with timeout protection and single transparent crash respawn.
    pub fn send_request(&mut self, req: &ShellGuardRequest) -> io::Result<ShellGuardResponse> {
        if matches!(req, ShellGuardRequest::Shutdown) {
            self.shutdown();
            return Ok(ShellGuardResponse::AckShutdown);
        }

        for attempt in 0..2 {
            self.ensure_worker()?;
            let write_res = {
                let worker = self.worker.as_mut().expect("worker spawned");
                write_request(&mut worker.stdin, req)
            };
            if let Err(err) = write_res {
                self.kill_and_reap_worker();
                self.record_crash();
                if attempt == 0 && !self.is_circuit_open() {
                    continue;
                }
                return Err(err);
            }

            let recv_res = {
                let worker = self.worker.as_ref().expect("worker active");
                worker.resp_rx.recv_timeout(self.timeout)
            };
            match recv_res {
                Ok(Ok(resp)) => {
                    self.consecutive_crashes = 0;
                    self.circuit_open_until = None;
                    return Ok(resp);
                }
                Ok(Err(err)) => {
                    self.kill_and_reap_worker();
                    self.record_crash();
                    if attempt == 0 && !self.is_circuit_open() {
                        continue;
                    }
                    return Err(err);
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.kill_and_reap_worker();
                    self.record_crash();
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "shellguard thumbnail worker timed out",
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.kill_and_reap_worker();
                    self.record_crash();
                    if attempt == 0 && !self.is_circuit_open() {
                        continue;
                    }
                    return Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "shellguard worker pipe disconnected",
                    ));
                }
            }
        }

        Err(io::Error::other("shellguard request failed after retry"))
    }

    /// Gracefully ask the worker to exit, closing stdin and falling back to forced termination
    /// after a short grace period so shutdown never blocks or leaks child processes.
    pub fn shutdown(&mut self) {
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        let _ = write_request(&mut worker.stdin, &ShellGuardRequest::Shutdown);
        drop(worker.stdin);

        let deadline = Instant::now() + SHUTDOWN_GRACE;
        let mut exited = false;
        while Instant::now() < deadline {
            match worker.child.try_wait() {
                Ok(Some(_)) => {
                    exited = true;
                    break;
                }
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(_) => break,
            }
        }
        if !exited {
            let _ = worker.child.kill();
            let _ = worker.child.wait();
        }
        // Drop receiver BEFORE joining reader thread so any pending send unblocks immediately.
        drop(worker.resp_rx);
        if let Some(handle) = worker.reader_thread.take() {
            let _ = handle.join();
        }
    }

    fn ensure_worker(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.as_mut() {
            match worker.child.try_wait() {
                Ok(None) => return Ok(()),
                Ok(Some(_)) | Err(_) => {
                    self.kill_and_reap_worker();
                    self.record_crash();
                }
            }
        }

        if let Some(until) = self.circuit_open_until {
            if Instant::now() < until {
                return Err(io::Error::other(
                    "shellguard circuit breaker open after consecutive crashes",
                ));
            }
            self.circuit_open_until = None;
            self.consecutive_crashes = 0;
        }

        let mut cmd = Command::new(&self.exe);
        cmd.args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn()?;
        #[cfg(windows)]
        let job = KillOnCloseJob::attach_child(&child);
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("shellguard child missing stdin"))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("shellguard child missing stdout"))?;

        let (tx, resp_rx) = bounded::<io::Result<ShellGuardResponse>>(1);
        let reader_thread = thread::Builder::new()
            .name("shellguard-reader".to_string())
            .spawn(move || {
                loop {
                    match read_response(&mut stdout) {
                        Ok(resp) => {
                            if tx.send(Ok(resp)).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(Err(err));
                            break;
                        }
                    }
                }
            })?;

        self.worker = Some(ActiveWorker {
            child,
            stdin,
            resp_rx,
            reader_thread: Some(reader_thread),
            #[cfg(windows)]
            _job: job,
        });
        Ok(())
    }

    fn kill_and_reap_worker(&mut self) {
        let Some(mut worker) = self.worker.take() else {
            return;
        };
        drop(worker.stdin);
        let _ = worker.child.kill();
        let _ = worker.child.wait();
        drop(worker.resp_rx);
        if let Some(handle) = worker.reader_thread.take() {
            let _ = handle.join();
        }
    }

    fn record_crash(&mut self) {
        self.consecutive_crashes = self.consecutive_crashes.saturating_add(1);
        if self.consecutive_crashes >= self.max_consecutive_crashes {
            self.circuit_open_until = Some(Instant::now() + self.circuit_cooldown);
        }
    }
}

impl Drop for ShellGuardClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
