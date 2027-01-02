use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::CoreError;
use crate::sort::{GroupBy, SortColumn, SortDirection};

/// Remembered per-directory view, sort, and grouping preferences (ShellBags-style, local-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderViewPref {
    pub view_mode: ViewMode,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    #[serde(default)]
    pub group_by: GroupBy,
}

/// File view layout mode matching Windows 11 File Explorer View menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    ExtraLargeIcons,
    LargeIcons,
    MediumIcons,
    SmallIcons,
    List,
    #[default]
    Details,
    Tiles,
    Content,
}

/// Optional right-hand auxiliary pane mode (`Alt+P` / `Alt+Shift+P`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RightPaneMode {
    #[default]
    None,
    Preview,
    Details,
}

/// Theme preference persisted on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

/// Persistent user configuration written atomically with `.bak` recovery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub show_hidden: bool,
    pub show_super_hidden: bool,
    /// When `None`, stays synced with live Windows Registry `ShowSuperHidden`.
    pub show_super_hidden_override: Option<bool>,
    /// When `None`, automatically stays synced with the user's live Windows Explorer registry
    /// preference (`HKCU\...\Explorer\Advanced\Hidden`); `Some(v)` records an explicit override.
    pub show_hidden_override: Option<bool>,
    pub hide_file_ext: bool,
    /// When `None`, stays synced with live Windows Registry `HideFileExt`.
    pub hide_file_ext_override: Option<bool>,
    pub compact_mode: bool,
    /// When `None`, stays synced with live Windows Registry `UseCompactMode`.
    pub compact_mode_override: Option<bool>,
    pub launch_to_this_pc: bool,
    /// When `None`, stays synced with live Windows Registry `LaunchTo`.
    pub launch_to_this_pc_override: Option<bool>,
    /// Auto-expand sidebar navigation tree to the currently active folder.
    pub expand_to_current_folder: bool,
    /// When `None`, stays synced with live Windows Registry `NavPaneExpandToCurrentFolder`.
    pub expand_to_current_folder_override: Option<bool>,
    /// Show native Windows Libraries (`*.library-ms`) in the left navigation pane.
    pub show_libraries: bool,
    /// When `None`, stays synced with live Windows Registry `System.IsPinnedToNameSpaceTree`.
    pub show_libraries_override: Option<bool>,
    /// Optional Details-view extra column: Date Created (`ftCreationTime`).
    pub show_col_created: bool,
    /// Optional Details-view extra column: File Attributes (`R H S L`).
    pub show_col_attributes: bool,
    /// When `true`, restore `last_path` on startup instead of Home / This PC.
    pub startup_open_last_path: bool,
    /// When `true`, restore previously open folder tabs on startup.
    pub restore_tabs_on_startup: bool,
    /// Persisted list of open directory tabs for optional session restore.
    pub saved_tabs: Vec<PathBuf>,
    /// Explicit UI language tag (`"zh-CN"`, `"en-US"`, etc.); `None` follows Windows UI language.
    pub language: Option<String>,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub group_by: GroupBy,
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub window_maximized: bool,
    pub sidebar_width: f32,
    pub preview_pane_width: f32,
    /// Details-view column widths `[Name, Date modified, Type, Size]` matching Win11 defaults.
    pub col_widths: [f32; 4],
    pub last_path: Option<PathBuf>,
    pub theme: ThemePreference,
    pub skin_id: String,
    pub view_mode: ViewMode,
    pub item_checkboxes: bool,
    pub right_pane: RightPaneMode,
    pub favorites: Vec<PathBuf>,
    /// Bounded per-directory view/sort/group memory (max 128 normalized directory keys).
    pub folder_views: HashMap<String, FolderViewPref>,
    /// Recent deep search queries surfaced in the Search Query Studio (max 12 items).
    pub search_history: Vec<String>,
    /// Reuse existing window via local Named Pipe IPC when launched externally (default `true`).
    pub single_instance: bool,
    /// Release GPU memory and stay resident in the Windows System Tray when the last window closes.
    pub keep_in_tray: bool,
    /// Automatically check GitHub Releases once in the background after interactive startup (default `true`).
    pub auto_check_updates: bool,
    /// SemVer tag explicitly skipped by the user so update banners do not nag for that version.
    pub skipped_update_version: Option<String>,
    /// Total interactive desktop launches (used solely for the local non-intrusive Star prompt).
    pub launch_count: u32,
    /// User clicked Star or "Don't ask again" — permanently hides the non-intrusive Star bar.
    pub star_prompt_dismissed: bool,
    /// Earliest `launch_count` at which a snoozed Star bar may appear again.
    pub star_prompt_snooze_until: u32,
}

/// First interactive launch count at which the non-intrusive GitHub Star bar may appear.
pub const STAR_PROMPT_FIRST_LAUNCH: u32 = 3;

/// Number of additional interactive launches to wait after clicking "Later".
pub const STAR_PROMPT_SNOOZE_LAUNCHES: u32 = 15;

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            show_hidden: false,
            show_super_hidden: false,
            show_super_hidden_override: None,
            show_hidden_override: None,
            hide_file_ext: false,
            hide_file_ext_override: None,
            compact_mode: false,
            compact_mode_override: None,
            launch_to_this_pc: false,
            launch_to_this_pc_override: None,
            expand_to_current_folder: false,
            expand_to_current_folder_override: None,
            show_libraries: false,
            show_libraries_override: None,
            show_col_created: false,
            show_col_attributes: false,
            startup_open_last_path: false,
            restore_tabs_on_startup: false,
            saved_tabs: Vec::new(),
            language: None,
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Asc,
            group_by: GroupBy::None,
            window_width: 1220.0,
            window_height: 780.0,
            window_x: None,
            window_y: None,
            window_maximized: false,
            sidebar_width: 224.0,
            preview_pane_width: 340.0,
            col_widths: [280.0, 150.0, 132.0, 92.0],
            last_path: None,
            theme: ThemePreference::System,
            skin_id: crate::skin::DEFAULT_SKIN_ID.to_string(),
            view_mode: ViewMode::Details,
            item_checkboxes: false,
            right_pane: RightPaneMode::None,
            favorites: Vec::new(),
            folder_views: HashMap::new(),
            search_history: Vec::new(),
            single_instance: true,
            keep_in_tray: true,
            auto_check_updates: true,
            skipped_update_version: None,
            launch_count: 0,
            star_prompt_dismissed: false,
            star_prompt_snooze_until: 0,
        }
    }
}

impl AppConfig {
    /// Normalize a directory path into a case-insensitive key for per-folder view persistence.
    #[must_use]
    pub fn folder_view_key(dir: &Path) -> Option<String> {
        if crate::archive_fs::split_zip_virtual_path_lexical(dir).is_some() {
            return None;
        }
        let raw = dir.to_string_lossy();
        let trimmed = raw.trim().trim_end_matches(['\\', '/']);
        if trimmed.is_empty() {
            return None;
        }
        Some(trimmed.to_ascii_lowercase())
    }

    #[must_use]
    pub fn folder_view_for(&self, dir: &Path) -> Option<FolderViewPref> {
        let key = Self::folder_view_key(dir)?;
        self.folder_views.get(&key).copied()
    }

    pub fn record_folder_view(&mut self, dir: &Path, pref: FolderViewPref) {
        let Some(key) = Self::folder_view_key(dir) else {
            return;
        };
        if self.folder_views.len() >= 128
            && !self.folder_views.contains_key(&key)
            && let Some(evict) = self.folder_views.keys().next().cloned()
        {
            self.folder_views.remove(&evict);
        }
        self.folder_views.insert(key, pref);
    }

    pub fn push_search_history(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() || trimmed.len() > 256 {
            return;
        }
        self.search_history
            .retain(|existing| !existing.eq_ignore_ascii_case(trimmed));
        self.search_history.insert(0, trimmed.to_string());
        self.search_history.truncate(12);
    }

    /// Return `true` iff the non-intrusive GitHub Star bar is eligible to appear in this session.
    #[must_use]
    pub fn should_show_star_prompt(&self, interactive: bool) -> bool {
        interactive
            && !self.star_prompt_dismissed
            && self.launch_count >= STAR_PROMPT_FIRST_LAUNCH
            && self.launch_count >= self.star_prompt_snooze_until
    }

    /// Snooze the non-intrusive GitHub Star prompt for [`STAR_PROMPT_SNOOZE_LAUNCHES`] launches.
    pub fn snooze_star_prompt(&mut self) {
        self.star_prompt_snooze_until = self
            .launch_count
            .saturating_add(STAR_PROMPT_SNOOZE_LAUNCHES);
    }

    /// Permanently dismiss the non-intrusive GitHub Star prompt.
    pub fn dismiss_star_prompt(&mut self) {
        self.star_prompt_dismissed = true;
    }
}

/// Default config file location: `%APPDATA%\rs-explorer\config.json`.
#[must_use]
pub fn default_config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata)
            .join("rs-explorer")
            .join("config.json");
    }
    std::env::temp_dir().join("rs-explorer").join("config.json")
}

/// Load configuration from `path` (or `.bak`) while faithfully synchronizing live native
/// Windows Explorer settings (hidden files, extensions, compact mode, launch target) unless
/// explicitly overridden by the user inside `rs-explorer`.
#[must_use]
pub fn load_or_inherit_config_from(path: &Path) -> AppConfig {
    let prefs = crate::win_profile::read_windows_explorer_prefs();
    let mut cfg = if let Some(c) = try_read_json(path) {
        c
    } else if let Some(c) = try_read_json(&backup_path(path)) {
        log::warn!("主配置文件损坏或缺失，已从备份恢复");
        c
    } else {
        AppConfig::default()
    };

    cfg.show_hidden = cfg.show_hidden_override.unwrap_or(prefs.show_hidden);
    cfg.show_super_hidden = cfg
        .show_super_hidden_override
        .unwrap_or(prefs.show_super_hidden);
    cfg.hide_file_ext = cfg.hide_file_ext_override.unwrap_or(prefs.hide_file_ext);
    cfg.compact_mode = cfg.compact_mode_override.unwrap_or(prefs.compact_mode);
    cfg.launch_to_this_pc = cfg
        .launch_to_this_pc_override
        .unwrap_or(prefs.launch_to_this_pc);
    cfg.expand_to_current_folder = cfg
        .expand_to_current_folder_override
        .unwrap_or(prefs.expand_to_current_folder);
    cfg.show_libraries = cfg.show_libraries_override.unwrap_or(prefs.show_libraries);
    cfg
}

/// Load deterministic configuration from `path` (or `.bak`), falling back to `AppConfig::default()`.
#[must_use]
pub fn load_config_from(path: &Path) -> AppConfig {
    if let Some(cfg) = try_read_json(path) {
        return cfg;
    }
    let backup = backup_path(path);
    if let Some(cfg) = try_read_json(&backup) {
        log::warn!("主配置文件损坏或缺失，已从备份恢复: {}", backup.display());
        return cfg;
    }
    AppConfig::default()
}

/// Persist configuration atomically: serialized across threads in this process with a unique
/// `.tmp` filename -> flush & `sync_all` -> preserve `.bak` -> atomic replace.
pub fn save_config_to(path: &Path, config: &AppConfig) -> Result<(), CoreError> {
    static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| CoreError::Config(format!("创建配置目录失败: {e}")))?;
    }

    let serialized = serde_json::to_vec_pretty(config)
        .map_err(|e| CoreError::Config(format!("序列化配置失败: {e}")))?;

    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = unique_temp_path(path, seq);
    let write_res = (|| -> Result<(), CoreError> {
        let mut file = File::create(&tmp)
            .map_err(|e| CoreError::Config(format!("创建临时配置文件失败: {e}")))?;
        file.write_all(&serialized)
            .map_err(|e| CoreError::Config(format!("写入临时配置文件失败: {e}")))?;
        file.sync_all()
            .map_err(|e| CoreError::Config(format!("刷盘临时配置文件失败: {e}")))?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    let bak = backup_path(path);
    if path.exists() {
        let _ = fs::copy(path, &bak);
    }

    // On Windows `fs::rename` fails when target exists unless replaced via MoveFileExW;
    // handle replacement safely while keeping `.bak` intact as recovery copy.
    #[cfg(windows)]
    {
        if let Err(e) = replace_file_windows(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Config(format!("原子替换配置文件失败: {e}")));
        }
    }

    #[cfg(not(windows))]
    {
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Config(format!("原子替换配置文件失败: {e}")));
        }
    }

    Ok(())
}

enum GlobalConfigCmd {
    Save {
        path: PathBuf,
        config: Box<AppConfig>,
    },
    Flush(crossbeam_channel::Sender<()>),
}

fn global_config_writer() -> &'static crossbeam_channel::Sender<GlobalConfigCmd> {
    static TX: std::sync::OnceLock<crossbeam_channel::Sender<GlobalConfigCmd>> =
        std::sync::OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = crossbeam_channel::unbounded::<GlobalConfigCmd>();
        let _ = std::thread::Builder::new()
            .name("rs-explorer-config-io".to_string())
            .spawn(move || run_global_config_loop(rx));
        tx
    })
}

fn run_global_config_loop(rx: crossbeam_channel::Receiver<GlobalConfigCmd>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            GlobalConfigCmd::Flush(ack) => {
                let _ = ack.send(());
            }
            GlobalConfigCmd::Save { path, config } => {
                let mut latest = (path, config);
                let mut flush_acks = Vec::new();
                while let Ok(next) = rx.try_recv() {
                    match next {
                        GlobalConfigCmd::Save { path, config } => latest = (path, config),
                        GlobalConfigCmd::Flush(ack) => flush_acks.push(ack),
                    }
                }
                if let Err(err) = save_config_to(&latest.0, &latest.1) {
                    log::warn!("后台保存配置失败: {err}");
                }
                for ack in flush_acks {
                    let _ = ack.send(());
                }
            }
        }
    }
}

/// Enqueue a coalesced atomic config write on the single process-wide background config thread.
/// Closing individual windows never blocks the GPUI UI thread waiting for disk I/O.
pub fn enqueue_config_save(path: PathBuf, config: AppConfig) {
    let _ = global_config_writer().send(GlobalConfigCmd::Save {
        path,
        config: Box::new(config),
    });
}

/// Wait up to `timeout` on process exit for all coalesced background config writes to finish.
pub fn flush_pending_config_saves(timeout: std::time::Duration) {
    let (ack_tx, ack_rx) = crossbeam_channel::bounded(1);
    if global_config_writer()
        .send(GlobalConfigCmd::Flush(ack_tx))
        .is_ok()
    {
        let _ = ack_rx.recv_timeout(timeout);
    }
}

fn try_read_json(path: &Path) -> Option<AppConfig> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn unique_temp_path(path: &Path, seq: u64) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".{}.{seq}.tmp", std::process::id()));
    PathBuf::from(os)
}

fn backup_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

#[cfg(windows)]
fn replace_file_windows(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();

    // SAFETY: `src_w` and `dst_w` are NUL-terminated UTF-16 buffers kept alive across the call.
    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn atomic_save_and_backup_recovery_work() {
        let dir = tempdir().expect("create tempdir");
        let path = dir.path().join("config.json");

        let cfg = AppConfig {
            show_hidden: true,
            sidebar_width: 260.0,
            ..Default::default()
        };
        save_config_to(&path, &cfg).expect("initial save");

        let mut updated = cfg;
        updated.window_width = 1440.0;
        save_config_to(&path, &updated).expect("second save creates backup");

        let loaded = load_config_from(&path);
        assert_eq!(loaded.window_width, 1440.0);

        // Simulate corrupted primary config after BSOD / sudden power loss.
        fs::write(&path, b"{truncated json").expect("corrupt primary");
        let recovered = load_config_from(&path);
        assert!(recovered.show_hidden);
        assert_eq!(recovered.sidebar_width, 260.0);
    }

    #[test]
    fn folder_view_memory_and_search_history_deduplicate_and_cap() {
        let mut cfg = AppConfig::default();
        let pref = FolderViewPref {
            view_mode: ViewMode::LargeIcons,
            sort_column: SortColumn::Modified,
            sort_direction: SortDirection::Desc,
            group_by: GroupBy::Modified,
        };
        cfg.record_folder_view(Path::new(r"D:\Photos\"), pref);
        assert_eq!(cfg.folder_view_for(Path::new(r"d:\photos")), Some(pref));

        for i in 0..16 {
            cfg.push_search_history(&format!("query-{i}"));
        }
        assert_eq!(cfg.search_history.len(), 12);
        assert_eq!(cfg.search_history[0], "query-15");
        cfg.push_search_history("QUERY-10");
        assert_eq!(cfg.search_history[0], "QUERY-10");
        assert_eq!(cfg.search_history.len(), 12);
    }

    #[test]
    fn star_prompt_schedule_snooze_and_permanent_dismiss_work() {
        let mut cfg = AppConfig::default();
        assert!(cfg.auto_check_updates);
        assert!(!cfg.should_show_star_prompt(true));
        cfg.launch_count = 2;
        assert!(!cfg.should_show_star_prompt(true));
        cfg.launch_count = STAR_PROMPT_FIRST_LAUNCH;
        assert!(!cfg.should_show_star_prompt(false));
        assert!(cfg.should_show_star_prompt(true));

        cfg.snooze_star_prompt();
        assert!(!cfg.should_show_star_prompt(true));
        cfg.launch_count = STAR_PROMPT_FIRST_LAUNCH + STAR_PROMPT_SNOOZE_LAUNCHES - 1;
        assert!(!cfg.should_show_star_prompt(true));
        cfg.launch_count = STAR_PROMPT_FIRST_LAUNCH + STAR_PROMPT_SNOOZE_LAUNCHES;
        assert!(cfg.should_show_star_prompt(true));

        cfg.dismiss_star_prompt();
        assert!(!cfg.should_show_star_prompt(true));
    }
}
