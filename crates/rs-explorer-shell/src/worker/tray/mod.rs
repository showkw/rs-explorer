#[cfg(windows)]
mod win_tray;

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, unbounded};

static ACTIVE_TRAY_THREADS: AtomicUsize = AtomicUsize::new(0);
#[cfg(windows)]
static NEXT_UPDATE_TOKEN: AtomicUsize = AtomicUsize::new(0x5253_4558);

/// Localized tooltip and context-menu labels displayed by the native Windows System Tray icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    pub tooltip: String,
    pub open_window: String,
    pub open_this_pc: String,
    pub open_settings: String,
    pub quit: String,
}

/// User actions triggered from the Windows System Tray notification icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    ActivateOrOpen,
    OpenWindow,
    OpenThisPc,
    OpenSettings,
    Quit,
}

/// Native Windows 11 notification-area System Tray icon (`Shell_NotifyIconW`) running on a tiny
/// dedicated Win32 message thread with:
/// - Stack-owned `TrayWndState` (zero double-free / zero UAF across re-entrant menu loops),
/// - Process-internal `shutdown` flag + random-offset token blocking cross-process `WM_APP` spoofing,
/// - Confirmed `NIM_ADD` handshake before returning `Some`,
/// - Non-blocking `Drop` (never stalls the GPUI UI thread on `join()`).
pub struct SystemTrayHost {
    rx: Receiver<TrayEvent>,
    labels: Arc<Mutex<TrayLabels>>,
    shutdown: Arc<AtomicBool>,
    hwnd: Arc<AtomicIsize>,
    #[cfg(windows)]
    update_token: usize,
}

impl SystemTrayHost {
    /// Spawn the native system tray icon with localized `labels` and confirm `NIM_ADD` succeeded.
    /// Call OFF the GPUI UI thread (`background_executor` or pre-UI startup) so slow Explorer
    /// startup can never stall UI rendering.
    #[must_use]
    pub fn spawn(labels: TrayLabels) -> Option<Self> {
        #[cfg(windows)]
        {
            let (evt_tx, evt_rx) = unbounded::<TrayEvent>();
            let (ready_tx, ready_rx) = crossbeam_channel::bounded::<isize>(1);
            let shared_labels = Arc::new(Mutex::new(labels));
            let thread_labels = Arc::clone(&shared_labels);
            let shutdown = Arc::new(AtomicBool::new(false));
            let thread_shutdown = Arc::clone(&shutdown);
            let hwnd_slot = Arc::new(AtomicIsize::new(0));
            let thread_hwnd = Arc::clone(&hwnd_slot);
            let update_token = next_update_token();

            ACTIVE_TRAY_THREADS.fetch_add(1, Ordering::AcqRel);
            let spawned = std::thread::Builder::new()
                .name("rs-explorer-tray".to_string())
                .spawn(move || {
                    struct ActiveThreadGuard;
                    impl Drop for ActiveThreadGuard {
                        fn drop(&mut self) {
                            ACTIVE_TRAY_THREADS.fetch_sub(1, Ordering::AcqRel);
                        }
                    }
                    let _guard = ActiveThreadGuard;
                    win_tray::run_tray_loop(
                        evt_tx,
                        ready_tx,
                        thread_labels,
                        thread_shutdown,
                        thread_hwnd,
                        update_token,
                    );
                });
            if spawned.is_err() {
                ACTIVE_TRAY_THREADS.fetch_sub(1, Ordering::AcqRel);
                return None;
            }

            let hwnd = ready_rx.recv_timeout(Duration::from_secs(3)).unwrap_or(0);
            if hwnd == 0 {
                shutdown.store(true, Ordering::Release);
                let live_hwnd = hwnd_slot.load(Ordering::Acquire);
                if live_hwnd != 0 {
                    win_tray::post_tray_message(live_hwnd, win_tray::WM_TRAY_SHUTDOWN, 0);
                }
                return None;
            }

            Some(Self {
                rx: evt_rx,
                labels: shared_labels,
                shutdown,
                hwnd: hwnd_slot,
                update_token,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = labels;
            None
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<TrayEvent> {
        &self.rx
    }

    /// Hot-update tooltip and context-menu labels immediately when UI language changes.
    pub fn update_labels(&self, new_labels: TrayLabels) {
        *self.labels.lock().unwrap_or_else(|e| e.into_inner()) = new_labels;
        #[cfg(windows)]
        win_tray::post_tray_message(
            self.hwnd.load(Ordering::Acquire),
            win_tray::WM_TRAY_UPDATE_LABELS,
            self.update_token,
        );
    }
}

impl Drop for SystemTrayHost {
    fn drop(&mut self) {
        // Strictly non-blocking on drop so toggling tray off from the UI thread never freezes.
        self.shutdown.store(true, Ordering::Release);
        #[cfg(windows)]
        win_tray::post_tray_message(
            self.hwnd.load(Ordering::Acquire),
            win_tray::WM_TRAY_SHUTDOWN,
            0,
        );
    }
}

/// Wait up to `timeout` after GPUI exits for tray icon `NIM_DELETE` cleanup to complete cleanly.
pub fn wait_for_tray_shutdown(timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while ACTIVE_TRAY_THREADS.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(windows)]
fn next_update_token() -> usize {
    let seq = NEXT_UPDATE_TOKEN.fetch_add(0x9E37_79B9, Ordering::Relaxed);
    let pid = std::process::id() as usize;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos() as usize);
    (seq ^ pid.wrapping_mul(0x045D_9F3B) ^ nanos.rotate_left(7)).max(1)
}

/// Encode `text` into a NUL-terminated fixed UTF-16 buffer (e.g. `NOTIFYICONDATAW::szTip`) without
/// ever splitting a UTF-16 surrogate pair or overflowing the target array.
pub(crate) fn copy_utf16_truncated<const N: usize>(text: &str, dest: &mut [u16; N]) {
    dest.fill(0);
    if N <= 1 {
        return;
    }
    let max_units = N - 1;
    let mut pos = 0usize;
    let mut buf = [0u16; 2];
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        let encoded = ch.encode_utf16(&mut buf);
        if pos + encoded.len() > max_units {
            break;
        }
        dest[pos..pos + encoded.len()].copy_from_slice(encoded);
        pos += encoded.len();
    }
    dest[pos] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_utf16_truncated_preserves_nul_and_never_splits_surrogates() {
        let mut small = [0xFFFFu16; 4];
        copy_utf16_truncated("A📁📁", &mut small);
        assert_eq!(small[0], 'A' as u16);
        assert_eq!(small[3], 0);
        let decoded = String::from_utf16(&small[..3]).expect("valid UTF-16");
        assert_eq!(decoded, "A📁");

        let mut buf = [0u16; 32];
        copy_utf16_truncated("RS\n文件\0管理器", &mut buf);
        let nul = buf.iter().position(|&c| c == 0).unwrap();
        assert_eq!(String::from_utf16(&buf[..nul]).unwrap(), "RS文件管理器");
    }

    #[cfg(windows)]
    #[test]
    fn system_tray_host_spawns_rejects_spoofed_shutdown_and_cleans_up_on_drop() {
        let host = SystemTrayHost::spawn(TrayLabels {
            tooltip: "RS 文件资源管理器".to_string(),
            open_window: "打开新窗口".to_string(),
            open_this_pc: "打开此电脑".to_string(),
            open_settings: "设置".to_string(),
            quit: "退出".to_string(),
        })
        .expect("tray host should spawn cleanly on Windows");

        // Spoofed external `WM_TRAY_SHUTDOWN` without `shutdown` flag MUST be ignored!
        let hwnd = host.hwnd.load(Ordering::Acquire);
        assert_ne!(hwnd, 0);
        win_tray::post_tray_message(hwnd, win_tray::WM_TRAY_SHUTDOWN, 0);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(host.hwnd.load(Ordering::Acquire), hwnd);

        host.update_labels(TrayLabels {
            tooltip: "RS File Explorer".to_string(),
            open_window: "Open new window".to_string(),
            open_this_pc: "Open This PC".to_string(),
            open_settings: "Settings".to_string(),
            quit: "Quit".to_string(),
        });
        drop(host);
        wait_for_tray_shutdown(Duration::from_secs(2));
        assert_eq!(ACTIVE_TRAY_THREADS.load(Ordering::Acquire), 0);
    }
}
