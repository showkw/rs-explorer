use std::cell::Cell;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::Sender;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR,
    LR_SHARED, LoadIconW, LoadImageW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow,
    SetMenuDefaultItem, SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, WM_APP, WM_CANCELMODE,
    WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCCREATE, WM_NCDESTROY, WM_NULL,
    WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::PCWSTR;

use super::{TrayEvent, TrayLabels, copy_utf16_truncated};

const WM_TRAY_ICON: u32 = WM_APP + 1;
pub(super) const WM_TRAY_UPDATE_LABELS: u32 = WM_APP + 2;
pub(super) const WM_TRAY_SHUTDOWN: u32 = WM_APP + 3;
const TRAY_ICON_UID: u32 = 1;

const IDM_OPEN: u32 = 1001;
const IDM_THIS_PC: u32 = 1002;
const IDM_SETTINGS: u32 = 1003;
const IDM_QUIT: u32 = 1004;

/// Owned exclusively on `run_tray_loop`'s stack for the entire lifetime of the Win32 message
/// loop; accessed ONLY via shared `&TrayWndState` + `Cell` in `tray_wnd_proc` so re-entrant
/// Win32 messages during `TrackPopupMenuEx` can never alias `&mut` or cause UAF/double-free.
struct TrayWndState {
    evt_tx: Sender<TrayEvent>,
    labels: Arc<Mutex<TrayLabels>>,
    shutdown: Arc<AtomicBool>,
    update_token: usize,
    hicon: HICON,
    taskbar_created_msg: u32,
    icon_added: Cell<bool>,
    in_menu: Cell<bool>,
    pending_shutdown: Cell<bool>,
}

pub(super) fn post_tray_message(hwnd_raw: isize, msg: u32, wparam: usize) {
    if hwnd_raw == 0 {
        return;
    }
    // SAFETY: `hwnd_raw` is our thread-owned tray host window; `PostMessageW` safely ignores
    // an already-destroyed window.
    let _ = unsafe {
        PostMessageW(
            Some(HWND(hwnd_raw as *mut c_void)),
            msg,
            WPARAM(wparam),
            LPARAM(0),
        )
    };
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

fn load_tray_icon(hinst: HINSTANCE) -> HICON {
    let res_id = PCWSTR::from_raw(std::ptr::without_provenance::<u16>(1));
    // SAFETY: Queries standard system small icon metrics and loads shared app icon resource ID 1
    // (`LR_SHARED` does not require `DestroyIcon`).
    unsafe {
        let cx = GetSystemMetrics(SM_CXSMICON).max(16);
        let cy = GetSystemMetrics(SM_CYSMICON).max(16);
        if let Ok(h) = LoadImageW(
            Some(hinst),
            res_id,
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) {
            return HICON(h.0);
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

fn build_nid(hwnd: HWND, hicon: HICON, tooltip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_UID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_ICON,
        hIcon: hicon,
        ..Default::default()
    };
    copy_utf16_truncated(tooltip, &mut nid.szTip);
    nid
}

fn add_or_modify_icon(hwnd: HWND, state: &TrayWndState, modify_only: bool) -> bool {
    let tip = state
        .labels
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .tooltip
        .clone();
    let nid = build_nid(hwnd, state.hicon, &tip);
    let op = if modify_only && state.icon_added.get() {
        NIM_MODIFY
    } else {
        NIM_ADD
    };
    // SAFETY: `nid` has exact `cbSize`, valid `hwnd`, shared `hicon`, and NUL-terminated `szTip`.
    if unsafe { Shell_NotifyIconW(op, &nid) }.as_bool() {
        state.icon_added.set(true);
        true
    } else {
        false
    }
}

fn remove_icon(hwnd: HWND, state: &TrayWndState) {
    if !state.icon_added.get() {
        return;
    }
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_UID,
        ..Default::default()
    };
    // SAFETY: Removes our previously added tray icon identified by `(hwnd, uID)`.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    state.icon_added.set(false);
}

fn show_tray_context_menu(hwnd: HWND, labels: &TrayLabels, evt_tx: &Sender<TrayEvent>) {
    // SAFETY: Creates a temporary Win32 popup menu destroyed before returning.
    let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    struct MenuGuard(windows::Win32::UI::WindowsAndMessaging::HMENU);
    impl Drop for MenuGuard {
        fn drop(&mut self) {
            // SAFETY: Releases `HMENU` created by `CreatePopupMenu`.
            let _ = unsafe { DestroyMenu(self.0) };
        }
    }
    let _menu_guard = MenuGuard(hmenu);

    let open_w = to_wide(&labels.open_window);
    let pc_w = to_wide(&labels.open_this_pc);
    let set_w = to_wide(&labels.open_settings);
    let quit_w = to_wide(&labels.quit);

    // SAFETY: Appends NUL-terminated menu items, shows popup at cursor, and returns chosen ID.
    let chosen = unsafe {
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_OPEN as usize, PCWSTR(open_w.as_ptr()));
        let _ = SetMenuDefaultItem(hmenu, IDM_OPEN, 0);
        let _ = AppendMenuW(
            hmenu,
            MF_STRING,
            IDM_THIS_PC as usize,
            PCWSTR(pc_w.as_ptr()),
        );
        let _ = AppendMenuW(
            hmenu,
            MF_STRING,
            IDM_SETTINGS as usize,
            PCWSTR(set_w.as_ptr()),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_QUIT as usize, PCWSTR(quit_w.as_ptr()));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let flags =
            (TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_BOTTOMALIGN).0;
        let cmd = TrackPopupMenuEx(hmenu, flags, pt.x, pt.y, hwnd, None).0 as u32;
        // Per MSDN `TrackPopupMenuEx` remarks, posting `WM_NULL` ensures menu dismissal.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        cmd
    };

    let event = match chosen {
        IDM_OPEN => Some(TrayEvent::OpenWindow),
        IDM_THIS_PC => Some(TrayEvent::OpenThisPc),
        IDM_SETTINGS => Some(TrayEvent::OpenSettings),
        IDM_QUIT => Some(TrayEvent::Quit),
        _ => None,
    };
    if let Some(evt) = event {
        let _ = evt_tx.send(evt);
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: `lparam` points to `CREATESTRUCTW` supplied by `CreateWindowExW`.
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        // SAFETY: Stores borrowed pointer to `run_tray_loop`'s stack-owned `Box<TrayWndState>`.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
        // SAFETY: Standard default non-client creation handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: Reads pointer stored in `GWLP_USERDATA` for this window.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const TrayWndState;
    if ptr.is_null() {
        // SAFETY: Standard default window procedure when no user state is attached.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: `TrayWndState` is owned on `run_tray_loop`'s stack until after `GetMessageW`
    // exits and is ONLY ever accessed via immutable `&TrayWndState` (interior `Cell`/`Mutex`).
    let state = unsafe { &*ptr };

    if msg == WM_NCDESTROY {
        remove_icon(hwnd, state);
        // SAFETY: Detaches pointer before `PostQuitMessage`; `run_tray_loop` owns deallocation.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            PostQuitMessage(0);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
        state.icon_added.set(false);
        if !add_or_modify_icon(hwnd, state, false) {
            // SAFETY: Re-registering after Explorer restart failed; destroy our own window so
            // the host exits tray mode instead of stranding a windowless background process.
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        return LRESULT(0);
    }

    match msg {
        WM_TRAY_ICON => {
            let mouse_msg = (lparam.0 as u32) & 0xFFFF;
            match mouse_msg {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    let _ = state.evt_tx.send(TrayEvent::ActivateOrOpen);
                }
                WM_RBUTTONUP | WM_CONTEXTMENU if !state.in_menu.get() => {
                    let labels = state
                        .labels
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    let tx = state.evt_tx.clone();
                    state.in_menu.set(true);
                    show_tray_context_menu(hwnd, &labels, &tx);
                    state.in_menu.set(false);
                    if state.pending_shutdown.get() || state.shutdown.load(Ordering::Acquire) {
                        remove_icon(hwnd, state);
                        // SAFETY: Deferred shutdown after nested menu loop unwound cleanly.
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAY_UPDATE_LABELS => {
            // Reject spoofed cross-process `WM_APP+2` messages lacking our process-local token.
            if wparam.0 == state.update_token {
                let _ = add_or_modify_icon(hwnd, state, true);
            }
            LRESULT(0)
        }
        WM_TRAY_SHUTDOWN => {
            // Reject spoofed cross-process `WM_APP+3` messages unless our own host set `shutdown`.
            if !state.shutdown.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            if state.in_menu.get() {
                state.pending_shutdown.set(true);
                // SAFETY: Cancels open popup menu cleanly so `TrackPopupMenuEx` returns.
                let _ = unsafe { PostMessageW(Some(hwnd), WM_CANCELMODE, WPARAM(0), LPARAM(0)) };
                return LRESULT(0);
            }
            remove_icon(hwnd, state);
            // SAFETY: Destroys our own tray host window, triggering `WM_NCDESTROY` -> `WM_QUIT`.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        _ => {
            // SAFETY: Standard default Win32 message dispatch.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

pub(super) fn run_tray_loop(
    evt_tx: Sender<TrayEvent>,
    ready_tx: Sender<isize>,
    labels: Arc<Mutex<TrayLabels>>,
    shutdown: Arc<AtomicBool>,
    hwnd_slot: Arc<AtomicIsize>,
    update_token: usize,
) {
    // SAFETY: Queries current module handle for window class and icon loading.
    let Ok(hmod) = (unsafe { GetModuleHandleW(None) }) else {
        let _ = ready_tx.send(0);
        return;
    };
    let hinst = HINSTANCE(hmod.0);
    let class_name = to_wide("RsExplorerSystemTrayHostV1");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    // SAFETY: Registers window class (tolerating already-registered class across toggle cycles).
    let _ = unsafe { RegisterClassExW(&wc) };

    let tc_name = to_wide("TaskbarCreated");
    // SAFETY: Registers standard Windows Explorer restart broadcast message ID.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(PCWSTR(tc_name.as_ptr())) };
    let hicon = load_tray_icon(hinst);

    // Owned strictly by this stack frame until AFTER `GetMessageW` exits -> zero double-free!
    let state = Box::new(TrayWndState {
        evt_tx,
        labels,
        shutdown: Arc::clone(&shutdown),
        update_token,
        hicon,
        taskbar_created_msg,
        icon_added: Cell::new(false),
        in_menu: Cell::new(false),
        pending_shutdown: Cell::new(false),
    });
    let state_ptr = (&*state as *const TrayWndState) as *const c_void;

    let title_w = to_wide("RSExplorerTrayHost");
    // SAFETY: Creates hidden top-level tool window (non-`HWND_MESSAGE` so it receives
    // `TaskbarCreated` broadcasts, never shown on taskbar or Alt+Tab).
    let created = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(hinst),
            Some(state_ptr),
        )
    };
    let Ok(hwnd) = created else {
        let _ = ready_tx.send(0);
        return;
    };

    // Confirm `NIM_ADD` actually succeeded (brief retry for Windows sign-in taskbar boot race)
    // BEFORE advertising readiness; otherwise destroy cleanly and report failure.
    let mut mounted = add_or_modify_icon(hwnd, &state, false);
    if !mounted {
        for _ in 0..2 {
            if shutdown.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
            if add_or_modify_icon(hwnd, &state, false) {
                mounted = true;
                break;
            }
        }
    }
    if !mounted {
        // SAFETY: Tear down unused tray window; `state` drops cleanly after function returns.
        let _ = unsafe { DestroyWindow(hwnd) };
        let _ = ready_tx.send(0);
        return;
    }

    hwnd_slot.store(hwnd.0 as isize, Ordering::Release);
    let _ = ready_tx.send(hwnd.0 as isize);

    if shutdown.load(Ordering::Acquire) {
        post_tray_message(hwnd.0 as isize, WM_TRAY_SHUTDOWN, 0);
    }

    let mut msg = MSG::default();
    // SAFETY: Standard Win32 message pump terminating on `WM_QUIT`.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    remove_icon(hwnd, &state);
    hwnd_slot.store(0, Ordering::Release);
    drop(state);
}
