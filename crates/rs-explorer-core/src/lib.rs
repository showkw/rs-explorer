pub mod archive_fs;
pub mod config;
mod device_watch;
pub mod entry;
pub mod fs_win;
pub mod i18n;
pub mod ipc;
pub mod loader;
pub mod preview;
pub mod search;
pub mod search_mft;
pub mod skin;
pub mod sort;
pub mod transfer;
pub mod updater;
#[cfg(any(kani, test))]
mod verify;
pub mod watcher;
pub mod win_profile;

use std::path::PathBuf;
use thiserror::Error;

/// Core domain error for filesystem enumeration, validation, watching, and configuration.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("目录不存在或无法访问: {path} ({source})")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("无效的文件或文件夹名称: {0}")]
    InvalidName(String),
    #[error("监听目录失败: {0}")]
    Watch(String),
    #[error("配置文件读写失败: {0}")]
    Config(String),
}
