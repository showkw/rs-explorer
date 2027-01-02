use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

static IN_FLIGHT_MUTATIONS: AtomicUsize = AtomicUsize::new(0);
static MUTATION_DONE_LOCK: Mutex<()> = Mutex::new(());
static MUTATION_DONE_CV: Condvar = Condvar::new();

/// Wait up to `timeout` after the last window closes for any already-started filesystem mutations
/// (`CreateFolder`, `Rename`, `Delete`, `Paste`, `CompressToZip`, `ExtractArchive`) to finish cleanly.
pub fn wait_for_in_flight_mutations(timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut guard = MUTATION_DONE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    while IN_FLIGHT_MUTATIONS.load(Ordering::Acquire) > 0 {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let (next_guard, res) = MUTATION_DONE_CV
            .wait_timeout(guard, remaining)
            .unwrap_or_else(|e| e.into_inner());
        guard = next_guard;
        if res.timed_out() {
            break;
        }
    }
}

pub(crate) struct MutationGuard;

impl MutationGuard {
    pub(crate) fn enter() -> Self {
        IN_FLIGHT_MUTATIONS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for MutationGuard {
    fn drop(&mut self) {
        if IN_FLIGHT_MUTATIONS.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _guard = MUTATION_DONE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            MUTATION_DONE_CV.notify_all();
        }
    }
}

pub(crate) fn is_mutating_request(req: &crate::worker::ShellRequest) -> bool {
    use crate::worker::ShellRequest;
    matches!(
        req,
        ShellRequest::CreateFolder { .. }
            | ShellRequest::CreateTextFile { .. }
            | ShellRequest::CreateBmpFile { .. }
            | ShellRequest::CreateEmptyZip { .. }
            | ShellRequest::CreateShellNew(_)
            | ShellRequest::CreateShortcut { .. }
            | ShellRequest::CreateShortcutInDir { .. }
            | ShellRequest::InvokeModernVerb { .. }
            | ShellRequest::PinQuickAccess { .. }
            | ShellRequest::CompressToZip { .. }
            | ShellRequest::ExtractArchive { .. }
            | ShellRequest::Rename { .. }
            | ShellRequest::Delete { .. }
            | ShellRequest::UndoRecycle { .. }
            | ShellRequest::RestoreRecycled { .. }
            | ShellRequest::RedoRecycle { .. }
            | ShellRequest::RedoCreate { .. }
            | ShellRequest::Paste { .. }
            | ShellRequest::ReconcileCutClipboard { .. }
    )
}

#[cfg(windows)]
pub(crate) struct ComStaGuard {
    initialized: bool,
}

#[cfg(windows)]
impl ComStaGuard {
    pub(crate) fn init() -> Self {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: Initialize single-threaded COM apartment once on this dedicated worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

#[cfg(windows)]
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.initialized {
            use windows::Win32::System::Com::CoUninitialize;
            // SAFETY: Matches `CoInitializeEx` on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}
