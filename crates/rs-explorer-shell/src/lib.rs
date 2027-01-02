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
    IconKey, IconPixels, IconReady, IconRequestStatus, IconWorker, extract_drive_icon,
    extract_entry_icon, extract_file_thumbnail, is_unc_or_network_path,
};
pub use native_menu::NativeMenuItem;
pub use ole_dnd::{
    DropTargetLayout, OleDropEffect, OleDropEvent, OleDropTargetGuard, OleDropZone,
    complete_async_ole_drop, compute_drop_effect, is_valid_drop_destination,
    is_valid_drop_destination_strict, resolve_drop_target_dir, start_ole_drag_files,
};
pub use ops::{
    ClipboardClearOutcome, ClipboardMode, CutClipboardClaimToken, TerminalLaunchPlan,
    build_terminal_launch_plan, claim_cut_clipboard_seq, claim_cut_clipboard_seq_with_job_token,
    clear_clipboard_if_seq_matches, clipboard_has_files, clipboard_sequence_number,
    is_cut_clipboard_seq_claimed, paste_clipboard_files_if_matches, reconcile_cut_clipboard,
    release_cut_clipboard_seq, resolve_system32_exe, resolve_windows_applet_path,
};
pub use shell_ext::{CreateShellNewArgs, apply_embedded_window_icon};
pub use shellguard::{
    SHELLGUARD_ARG, ShellGuardClient, ShellGuardRequest, ShellGuardResponse, run_shellguard_worker,
};
pub use worker::{
    APP_USER_MODEL_ID, JumpListEntry, RecycleDeleteOutcome, RecycledItem, RenameOrigin,
    RestoredRecycleItem, ShellEvent, ShellRequest, ShellWorker, SystemTrayHost, TrayEvent,
    TrayLabels, UndoRecycleItem, apply_window_taskbar_identity, clear_window_taskbar_identity,
    delete_paths_capturing_recycled, escape_win32_jump_arg, format_relaunch_command,
    format_relaunch_icon_resource, restore_recycled_items, sanitize_taskbar_display_name,
    set_app_user_model_id, sibling_recycle_metadata_path, wait_for_in_flight_mutations,
    wait_for_tray_shutdown,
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
