use std::path::PathBuf;

use crate::ops::ClipboardMode;
use crate::shell_ext::CreateShellNewArgs;
use crate::worker::jump_list::JumpListEntry;
use crate::worker::recycle::{RecycledItem, RestoredRecycleItem};
use crate::worker::undo::{RenameOrigin, UndoRecycleItem};

/// Requests executed on the dedicated Windows COM STA worker thread.
#[derive(Debug)]
pub enum ShellRequest {
    Open {
        hwnd: isize,
        path: PathBuf,
        tab_id: u64,
        expected_dir: Option<PathBuf>,
    },
    OpenZipMember {
        hwnd: isize,
        zip_path: PathBuf,
        member: String,
    },
    OpenTarget {
        hwnd: isize,
        target: String,
        work_dir: Option<PathBuf>,
    },
    OpenApplet {
        hwnd: isize,
        applet: String,
    },
    OpenWith {
        hwnd: isize,
        path: PathBuf,
    },
    RunAsAdmin {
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
    OpenNewWindow {
        exe: PathBuf,
        dir: Option<PathBuf>,
        virtual_loc: Option<String>,
        detach_tab_id: Option<u64>,
    },
    SyncJumpList {
        pinned_title: String,
        pinned: Vec<JumpListEntry>,
        frequent_title: String,
        frequent: Vec<JumpListEntry>,
    },
    SetWindowTaskbarIdentity {
        hwnd: isize,
        display_name: String,
    },
    UndoRecycle {
        op_id: u64,
        hwnd: isize,
        items: Vec<UndoRecycleItem>,
        refresh_dir: PathBuf,
    },
    RestoreRecycled {
        op_id: u64,
        items: Vec<RecycledItem>,
        refresh_dir: PathBuf,
    },
    RedoRecycle {
        op_id: u64,
        hwnd: isize,
        items: Vec<RestoredRecycleItem>,
        refresh_dir: PathBuf,
    },
    RedoCreate {
        op_id: u64,
        path: PathBuf,
        is_dir: bool,
        refresh_dir: PathBuf,
    },
    CreateFolder {
        dir: PathBuf,
        base_name: String,
    },
    CreateTextFile {
        dir: PathBuf,
        base_stem: String,
    },
    CreateBmpFile {
        dir: PathBuf,
        base_stem: String,
    },
    CreateEmptyZip {
        dir: PathBuf,
        base_stem: String,
    },
    CreateShellNew(CreateShellNewArgs),
    OpenNewShortcutWizard {
        dir: PathBuf,
    },
    OpenFolderOptions,
    MapNetworkDrive {
        connect: bool,
    },
    CreateShortcut {
        target: PathBuf,
    },
    CreateShortcutInDir {
        target: PathBuf,
        dest_dir: PathBuf,
    },
    InvokeModernVerb {
        clsid: String,
        paths: Vec<PathBuf>,
        refresh_dir: PathBuf,
    },
    PinQuickAccess {
        path: PathBuf,
        pin: bool,
    },
    CompressToZip {
        paths: Vec<PathBuf>,
        refresh_dir: PathBuf,
    },
    ExtractArchive {
        archive: PathBuf,
        refresh_dir: PathBuf,
    },
    Rename {
        src: PathBuf,
        new_name: String,
        origin: RenameOrigin,
    },
    Delete {
        hwnd: isize,
        paths: Vec<PathBuf>,
        permanent: bool,
        refresh_dir: PathBuf,
    },
    ClipboardWrite {
        write_id: u64,
        hwnd: isize,
        paths: Vec<PathBuf>,
        mode: ClipboardMode,
        expected_seq: Option<u32>,
    },
    Paste {
        hwnd: isize,
        target_dir: PathBuf,
    },
    ReadClipboardForPaste {
        hwnd: isize,
        target_dir: PathBuf,
        /// Optional `write_id` this queued Paste depends on; cancelled if that write failed.
        after_write_id: Option<u64>,
    },
    /// Reconcile (empty on full move, or trim moved items on partial move) the Windows clipboard
    /// only if `GetClipboardSequenceNumber()` still equals `expected_seq`, releasing the
    /// process-wide cut claim unconditionally.
    ReconcileCutClipboard {
        hwnd: isize,
        expected_seq: u32,
        full_consume: bool,
    },
    ContextMenu {
        hwnd: isize,
        paths: Vec<PathBuf>,
        screen_x: i32,
        screen_y: i32,
        refresh_dir: PathBuf,
    },
    PrepareContextMenu {
        session_id: u64,
        paths: Vec<PathBuf>,
        is_background: bool,
        refresh_dir: PathBuf,
    },
    InvokeContextMenu {
        session_id: u64,
        cmd_id: u32,
    },
    DismissContextMenu {
        session_id: u64,
    },
    Shutdown,
}
