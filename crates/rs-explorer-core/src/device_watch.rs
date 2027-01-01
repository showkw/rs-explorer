#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
#[cfg(windows)]
use std::thread;

/// Spawn a zero-polling hidden Win32 `WM_DEVICECHANGE` listener thread that invokes `on_change`
/// whenever a USB drive, removable volume, or network drive arrives or is removed.
#[cfg(windows)]
pub(crate) fn spawn_device_change_watcher<F>(
    on_change: F,
    shutdown: Arc<AtomicBool>,
    hwnd_slot: Arc<AtomicIsize>,
) where
    F: Fn() + Send + 'static,
{
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
        PostQuitMessage, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE,
        WM_DEVICECHANGE, WNDCLASSW,
    };
    use windows::core::{PCWSTR, w};

    const DBT_DEVICEARRIVAL: usize = 0x8000;
    const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;

    let _ = thread::Builder::new()
        .name("rs-explorer-device-watch".to_string())
        .spawn(move || {
            thread_local! {
                static CB_SLOT: std::cell::RefCell<Option<Box<dyn Fn()>>> =
                    const { std::cell::RefCell::new(None) };
            }
            CB_SLOT.with(|c| *c.borrow_mut() = Some(Box::new(on_change)));

            unsafe extern "system" fn wnd_proc(
                hwnd: HWND,
                msg: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if msg == WM_CLOSE {
                    // SAFETY: Terminates this watcher thread's `GetMessageW` loop cleanly.
                    unsafe { PostQuitMessage(0) };
                    return LRESULT(0);
                }
                if msg == WM_DEVICECHANGE
                    && (wparam.0 == DBT_DEVICEARRIVAL || wparam.0 == DBT_DEVICEREMOVECOMPLETE)
                {
                    CB_SLOT.with(|c| {
                        if let Some(ref cb) = *c.borrow() {
                            cb();
                        }
                    });
                }
                // SAFETY: Standard Win32 default window procedure.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }

            let cls = w!("RsExplorerDeviceChangeWatcher");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                lpszClassName: cls,
                ..Default::default()
            };
            // SAFETY: Idempotent class registration on this background watcher thread.
            let _ = unsafe { RegisterClassW(&wc) };
            // SAFETY: Lightweight hidden top-level window receiving OS `WM_DEVICECHANGE` broadcasts.
            let Ok(hwnd) = (unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    cls,
                    PCWSTR::null(),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                )
            }) else {
                return;
            };
            hwnd_slot.store(hwnd.0 as isize, Ordering::Release);
            if shutdown.load(Ordering::Acquire) {
                hwnd_slot.store(0, Ordering::Release);
                // SAFETY: Destroys hidden watcher window immediately when already shutting down.
                let _ = unsafe { DestroyWindow(hwnd) };
                CB_SLOT.with(|c| *c.borrow_mut() = None);
                return;
            }
            let mut msg = MSG::default();
            while !shutdown.load(Ordering::Acquire) {
                // SAFETY: Blocks at 0% CPU until the OS posts `WM_DEVICECHANGE` or `WM_CLOSE`.
                let got_msg = unsafe { GetMessageW(&mut msg, Some(hwnd), 0, 0) };
                if !got_msg.as_bool() {
                    break;
                }
                // SAFETY: Standard Win32 message dispatch.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    let _ = DispatchMessageW(&msg);
                }
            }
            hwnd_slot.store(0, Ordering::Release);
            // SAFETY: Destroys hidden watcher window on exit.
            let _ = unsafe { DestroyWindow(hwnd) };
            CB_SLOT.with(|c| *c.borrow_mut() = None);
        });
}
