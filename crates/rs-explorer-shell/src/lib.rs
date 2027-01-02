pub mod archive;
pub mod context_menu;
pub mod explorer_cmd;
pub mod icon;
mod menu_bitmap;
pub mod native_menu;
pub mod ole_dnd;
pub mod ops;
pub mod shell_ext;
pub mod shellguard;
pub mod worker;
mod worker_guard;

use thiserror::Error;

pub use explorer_cmd::{
    ModernExplorerVerb, ModernVerbScope, discover_modern_explorer_verbs,
    invoke_modern_explorer_command, is_valid_braced_guid,
};
pub use icon::{
    IconKey, IconPixels, IconReady, IconWorker, extract_drive_icon, extract_entry_icon,
    extract_file_thumbnail,
};
pub use native_menu::NativeMenuItem;
pub use ole_dnd::{
    OleDropEffect, OleDropEvent, OleDropTargetGuard, complete_async_ole_drop, compute_drop_effect,
    start_ole_drag_files,
};
pub use ops::{
    ClipboardMode, TerminalLaunchPlan, build_terminal_launch_plan, resolve_system32_exe,
    resolve_windows_applet_path,
};
pub use shell_ext::{CreateShellNewArgs, apply_embedded_window_icon};
pub use shellguard::{
    SHELLGUARD_ARG, ShellGuardClient, ShellGuardRequest, ShellGuardResponse, run_shellguard_worker,
};
pub use worker::{
    JumpListEntry, RecycleDeleteOutcome, RecycledItem, RenameOrigin, RestoredRecycleItem,
    ShellEvent, ShellRequest, ShellWorker, UndoRecycleItem, delete_paths_capturing_recycled,
    escape_win32_jump_arg, restore_recycled_items, set_app_user_model_id,
    sibling_recycle_metadata_path, wait_for_in_flight_mutations,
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
