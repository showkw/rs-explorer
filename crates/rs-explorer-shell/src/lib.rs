pub mod archive;
pub mod context_menu;
pub mod icon;
mod menu_bitmap;
pub mod native_menu;
pub mod ops;
pub mod shell_ext;
pub mod shellguard;
pub mod worker;
mod worker_guard;

use thiserror::Error;

pub use icon::{
    IconKey, IconPixels, IconReady, IconWorker, extract_drive_icon, extract_entry_icon,
    extract_file_thumbnail,
};
pub use native_menu::NativeMenuItem;
pub use ops::ClipboardMode;
pub use shell_ext::{CreateShellNewArgs, apply_embedded_window_icon};
pub use shellguard::{
    SHELLGUARD_ARG, ShellGuardClient, ShellGuardRequest, ShellGuardResponse, run_shellguard_worker,
};
pub use worker::{
    RenameOrigin, ShellEvent, ShellRequest, ShellWorker, wait_for_in_flight_mutations,
};

/// Errors emitted by Windows Shell integration operations.
#[derive(Debug, Error)]
pub enum ShellError {
    #[error("文件系统校验失败: {0}")]
    Validation(String),
    #[error("Windows Shell 操作失败: {0}")]
    Windows(String),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
}
