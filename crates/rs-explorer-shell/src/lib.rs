pub mod context_menu;
pub mod icon;
pub mod native_menu;
pub mod ops;
pub mod worker;

use thiserror::Error;

pub use icon::{
    IconKey, IconPixels, IconReady, IconWorker, extract_drive_icon, extract_entry_icon,
};
pub use native_menu::NativeMenuItem;
pub use ops::ClipboardMode;
pub use worker::{ShellEvent, ShellRequest, ShellWorker, wait_for_in_flight_mutations};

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
