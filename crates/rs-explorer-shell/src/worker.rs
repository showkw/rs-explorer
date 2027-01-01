use crossbeam_channel::{Receiver, Sender, unbounded};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};

use crate::context_menu::show_native_context_menu;
use crate::ops::{
    ClipboardMode, FileOpOutcome, create_folder, delete_paths, open_in_terminal, open_path,
    paste_clipboard_files, rename_path, show_properties, write_clipboard_files,
};

/// Requests executed on the dedicated Windows COM STA worker thread.
#[derive(Debug)]
pub enum ShellRequest {
    Open {
        hwnd: isize,
        path: PathBuf,
    },
    ShowProperties {
        hwnd: isize,
        path: PathBuf,
    },
    OpenTerminal {
        dir: PathBuf,
    },
    CreateFolder {
        dir: PathBuf,
        base_name: String,
    },
    Rename {
        src: PathBuf,
        new_name: String,
    },
    Delete {
        hwnd: isize,
        paths: Vec<PathBuf>,
        permanent: bool,
        refresh_dir: PathBuf,
    },
    ClipboardWrite {
        hwnd: isize,
        paths: Vec<PathBuf>,
        mode: ClipboardMode,
    },
    Paste {
        hwnd: isize,
        target_dir: PathBuf,
    },
    ContextMenu {
        hwnd: isize,
        paths: Vec<PathBuf>,
        screen_x: i32,
        screen_y: i32,
        refresh_dir: PathBuf,
    },
    Shutdown,
}

/// Asynchronous results emitted back to the UI thread.
#[derive(Debug, Clone)]
pub enum ShellEvent {
    Info {
        message: String,
        refresh_dir: Option<PathBuf>,
        select_path: Option<PathBuf>,
    },
    Error {
        message: String,
    },
}

/// Dedicated COM STA thread isolating all Windows Shell interactions from GPUI rendering.
pub struct ShellWorker {
    req_tx: Sender<ShellRequest>,
    evt_rx: Receiver<ShellEvent>,
    thread: Option<JoinHandle<()>>,
}

impl ShellWorker {
    #[must_use]
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = unbounded::<ShellRequest>();
        let (evt_tx, evt_rx) = unbounded::<ShellEvent>();

        let thread = thread::Builder::new()
            .name("rs-explorer-shell-sta".to_string())
            .spawn(move || run_sta_loop(req_rx, evt_tx))
            .ok();

        Self {
            req_tx,
            evt_rx,
            thread,
        }
    }

    pub fn send(&self, request: ShellRequest) {
        let _ = self.req_tx.send(request);
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<ShellEvent> {
        &self.evt_rx
    }
}

impl Drop for ShellWorker {
    fn drop(&mut self) {
        let _ = self.req_tx.send(ShellRequest::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn run_sta_loop(req_rx: Receiver<ShellRequest>, evt_tx: Sender<ShellEvent>) {
    #[cfg(windows)]
    let _com_guard = ComStaGuard::init();

    while let Ok(req) = req_rx.recv() {
        if matches!(req, ShellRequest::Shutdown) {
            break;
        }
        let event = handle_request(req);
        if let Some(evt) = event {
            let _ = evt_tx.send(evt);
        }
    }
}

fn handle_request(req: ShellRequest) -> Option<ShellEvent> {
    match req {
        ShellRequest::Shutdown => None,
        ShellRequest::Open { hwnd, path } => match open_path(hwnd, &path) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::ShowProperties { hwnd, path } => match show_properties(hwnd, &path) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::OpenTerminal { dir } => match open_in_terminal(&dir) {
            Ok(()) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::CreateFolder { dir, base_name } => match create_folder(&dir, &base_name) {
            Ok(created) => Some(ShellEvent::Info {
                message: format!(
                    "已创建文件夹 {}",
                    created.file_name().unwrap_or_default().to_string_lossy()
                ),
                refresh_dir: Some(dir),
                select_path: Some(created),
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::Rename { src, new_name } => {
            let parent = src.parent().map(PathBuf::from);
            match rename_path(&src, &new_name) {
                Ok(renamed) => Some(ShellEvent::Info {
                    message: format!("已重命名为 {new_name}"),
                    refresh_dir: parent,
                    select_path: Some(renamed),
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::Delete {
            hwnd,
            paths,
            permanent,
            refresh_dir,
        } => match delete_paths(hwnd, &paths, permanent) {
            Ok(FileOpOutcome::Completed(count)) => Some(ShellEvent::Info {
                message: if permanent {
                    format!("已永久删除 {count} 个项目")
                } else {
                    format!("已移入回收站 ({count} 项)")
                },
                refresh_dir: Some(refresh_dir),
                select_path: None,
            }),
            Ok(FileOpOutcome::Aborted) => Some(ShellEvent::Info {
                message: "删除操作已取消".to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: None,
            }),
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
        ShellRequest::ClipboardWrite { hwnd, paths, mode } => {
            let count = paths.len();
            match write_clipboard_files(hwnd, &paths, mode) {
                Ok(()) => Some(ShellEvent::Info {
                    message: match mode {
                        ClipboardMode::Copy => format!("已复制 {count} 个项目到系统剪贴板"),
                        ClipboardMode::Cut => format!("已剪切 {count} 个项目到系统剪贴板"),
                    },
                    refresh_dir: None,
                    select_path: None,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::Paste { hwnd, target_dir } => {
            match paste_clipboard_files(hwnd, &target_dir) {
                Ok(FileOpOutcome::Completed(0)) => Some(ShellEvent::Info {
                    message: "剪贴板中没有可粘贴的文件".to_string(),
                    refresh_dir: None,
                    select_path: None,
                }),
                Ok(FileOpOutcome::Completed(count)) => Some(ShellEvent::Info {
                    message: format!("已粘贴 {count} 个项目"),
                    refresh_dir: Some(target_dir),
                    select_path: None,
                }),
                Ok(FileOpOutcome::Aborted) => Some(ShellEvent::Info {
                    message: "粘贴操作已取消（已刷新当前目录）".to_string(),
                    refresh_dir: Some(target_dir),
                    select_path: None,
                }),
                Err(e) => Some(ShellEvent::Error {
                    message: e.to_string(),
                }),
            }
        }
        ShellRequest::ContextMenu {
            hwnd,
            paths,
            screen_x,
            screen_y,
            refresh_dir,
        } => match show_native_context_menu(hwnd, &paths, screen_x, screen_y) {
            Ok(true) => Some(ShellEvent::Info {
                message: "已执行系统右键命令".to_string(),
                refresh_dir: Some(refresh_dir),
                select_path: None,
            }),
            Ok(false) => None,
            Err(e) => Some(ShellEvent::Error {
                message: e.to_string(),
            }),
        },
    }
}

#[cfg(windows)]
struct ComStaGuard {
    initialized: bool,
}

#[cfg(windows)]
impl ComStaGuard {
    fn init() -> Self {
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
