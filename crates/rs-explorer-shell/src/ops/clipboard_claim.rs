use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn claimed_cut_seqs() -> &'static Mutex<HashMap<u32, usize>> {
    static CLAIMED: OnceLock<Mutex<HashMap<u32, usize>>> = OnceLock::new();
    CLAIMED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// RAII token holding one reference to a process-wide Cut clipboard sequence claim.
/// Passed into `TransferJob` so closing a window mid-transfer never releases the claim while
/// the background transfer worker thread is still moving files.
#[derive(Debug)]
pub struct CutClipboardClaimToken(u32);

impl Drop for CutClipboardClaimToken {
    fn drop(&mut self) {
        release_cut_clipboard_seq(self.0);
    }
}

/// Atomically claim process-wide ownership of a Cut clipboard sequence number (single ref).
#[must_use]
pub fn claim_cut_clipboard_seq(seq: u32) -> bool {
    let mut guard = claimed_cut_seqs().lock().unwrap_or_else(|e| e.into_inner());
    if guard.contains_key(&seq) {
        return false;
    }
    guard.insert(seq, 1);
    true
}

/// Atomically claim process-wide ownership of a Cut clipboard sequence number with **two**
/// reference counts: one owned by the returned [`CutClipboardClaimToken`] (for the background
/// `TransferJob` lifetime) and one owned by the caller / `ReconcileCutClipboard`.
#[must_use]
pub fn claim_cut_clipboard_seq_with_job_token(seq: u32) -> Option<CutClipboardClaimToken> {
    let mut guard = claimed_cut_seqs().lock().unwrap_or_else(|e| e.into_inner());
    if guard.contains_key(&seq) {
        return None;
    }
    guard.insert(seq, 2);
    Some(CutClipboardClaimToken(seq))
}

/// Decrement one reference on a claimed Cut clipboard sequence number, removing it when zero.
pub fn release_cut_clipboard_seq(seq: u32) {
    let mut guard = claimed_cut_seqs().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(refs) = guard.get_mut(&seq) {
        if *refs <= 1 {
            guard.remove(&seq);
        } else {
            *refs -= 1;
        }
    }
}

/// Returns `true` if any window or active background job in this process owns `seq`.
#[must_use]
pub fn is_cut_clipboard_seq_claimed(seq: u32) -> bool {
    let guard = claimed_cut_seqs().lock().unwrap_or_else(|e| e.into_inner());
    guard.contains_key(&seq)
}

pub(super) struct ClaimReleaseGuard(pub(super) u32);

impl Drop for ClaimReleaseGuard {
    fn drop(&mut self) {
        release_cut_clipboard_seq(self.0);
    }
}
