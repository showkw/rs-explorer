use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::config::{AppConfig, save_config_to};
use crate::entry::{DriveInfo, FileEntry, QuickAccessItem, RecentFileItem};
use crate::fs_win::{list_drives, stream_directory_entries};
use crate::skin::{ThemeSkin, ensure_theme_template, load_all_skins};
use crate::win_profile::{
    OneDriveFolder, ShellNewEntry, WindowsLibrary, WslDistro, detect_onedrive_folders,
    list_child_subdirectories, read_windows_libraries, read_windows_links_favorites,
    read_windows_quick_access, read_windows_recent_files, read_windows_shell_new_entries,
    read_wsl_distros,
};

/// Process-wide monotonically increasing request ID shared by directory loading and deep search
/// so events from different engines can never collide on the same numeric generation.
static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[must_use]
pub fn next_request_id() -> u64 {
    NEXT_REQUEST_ID.fetch_add(1, Ordering::AcqRel)
}

/// Asynchronous events produced by the background filesystem / sidebar / skin workers.
#[derive(Debug)]
pub enum LoadEvent {
    Started {
        tab_id: u64,
        generation: u64,
        path: PathBuf,
        /// Background-verified `.zip` root when browsing inside an archive (`None` for regular dirs).
        zip_root: Option<PathBuf>,
    },
    Batch {
        tab_id: u64,
        generation: u64,
        entries: Vec<FileEntry>,
    },
    Finished {
        tab_id: u64,
        generation: u64,
        total_entries: usize,
        elapsed_ms: u64,
    },
    Failed {
        tab_id: u64,
        generation: u64,
        path: PathBuf,
        message: String,
    },
    /// Target path entered or clicked turned out to be an existing file (e.g. `.zip`/`.txt`),
    /// detected off the UI thread so the shell opens it instead of showing "Invalid directory".
    OpenFileInstead {
        tab_id: u64,
        generation: u64,
        path: PathBuf,
    },
    DrivesUpdated(Vec<DriveInfo>),
    QuickAccessUpdated(Vec<QuickAccessItem>),
    RecentFilesUpdated(Vec<RecentFileItem>),
    ShellNewUpdated(Vec<ShellNewEntry>),
    IndexDirResolved(Option<PathBuf>),
    WslDistrosUpdated(Vec<WslDistro>),
    OneDriveUpdated(Vec<OneDriveFolder>),
    LibrariesUpdated(Vec<WindowsLibrary>),
    NativeFavoritesUpdated(Vec<(PathBuf, bool)>),
    TreeChildrenLoaded {
        generation: u64,
        parent: PathBuf,
        children: Vec<(String, PathBuf)>,
    },
    SkinsUpdated(Vec<ThemeSkin>),
    HighContrastUpdated(Option<Box<ThemeSkin>>),
}

enum LoaderCommand {
    LoadDir {
        tab_id: u64,
        generation: u64,
        path: PathBuf,
    },
    ReloadSkins(PathBuf),
    Shutdown,
}

enum SidebarCommand {
    Refresh,
    RefreshHighContrast,
    LoadTreeChildren {
        generation: u64,
        parent: PathBuf,
        show_hidden: bool,
        show_super_hidden: bool,
    },
    Shutdown,
}

enum ConfigCommand {
    Save {
        path: PathBuf,
        config: Box<AppConfig>,
    },
    Shutdown,
}

/// Non-blocking directory, sidebar, skin, and config coordinator with **per-tab** generation
/// cancellation and dedicated worker isolation:
/// - `dir_worker`: streaming directory enumeration & skin reloads
/// - `sidebar_worker`: drives, Windows Quick Access & Recent Shell queries (isolated so slow drives
///   or Shell namespaces can never stall directory navigation or config persistence)
/// - `config_worker`: coalesced atomic `.tmp` -> `.bak` -> `MoveFileExW` saves
pub struct DirectoryLoader {
    cmd_tx: Sender<LoaderCommand>,
    sidebar_tx: Sender<SidebarCommand>,
    config_tx: Sender<ConfigCommand>,
    event_rx: Receiver<LoadEvent>,
    tab_generations: Arc<Mutex<HashMap<u64, u64>>>,
    shutdown: Arc<AtomicBool>,
    #[cfg(windows)]
    device_watch_hwnd: Arc<AtomicIsize>,
    config_worker: Option<JoinHandle<()>>,
}

impl DirectoryLoader {
    #[must_use]
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<LoaderCommand>();
        let (sidebar_tx, sidebar_rx) = unbounded::<SidebarCommand>();
        let (config_tx, config_rx) = unbounded::<ConfigCommand>();
        let (event_tx, event_rx) = unbounded::<LoadEvent>();
        let tab_generations = Arc::new(Mutex::new(HashMap::new()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let dir_gens = Arc::clone(&tab_generations);
        let dir_tx = event_tx.clone();
        let dir_shut = Arc::clone(&shutdown);
        // Detached directory worker checks `shutdown` between batches so an unresponsive network
        // path in `FindFirstFileExW` never stalls GPUI window teardown.
        let _ = thread::Builder::new()
            .name("rs-explorer-fs-loader".to_string())
            .spawn(move || run_dir_loop(cmd_rx, dir_tx, dir_gens, dir_shut));

        let side_tx = event_tx;
        let side_shut = Arc::clone(&shutdown);
        // Detached sidebar worker so an unresponsive offline drive never blocks window teardown.
        let _ = thread::Builder::new()
            .name("rs-explorer-sidebar-sta".to_string())
            .spawn(move || run_sidebar_loop(sidebar_rx, side_tx, side_shut));

        #[cfg(windows)]
        let device_watch_hwnd = Arc::new(AtomicIsize::new(0));
        #[cfg(windows)]
        {
            let dev_tx = sidebar_tx.clone();
            crate::device_watch::spawn_device_change_watcher(
                move |kind| match kind {
                    crate::device_watch::OsBroadcastKind::DeviceChange => {
                        let _ = dev_tx.send(SidebarCommand::Refresh);
                    }
                    crate::device_watch::OsBroadcastKind::SystemColors => {
                        let _ = dev_tx.send(SidebarCommand::RefreshHighContrast);
                    }
                },
                Arc::clone(&shutdown),
                Arc::clone(&device_watch_hwnd),
            );
        }

        let config_worker = thread::Builder::new()
            .name("rs-explorer-config-io".to_string())
            .spawn(move || run_config_loop(config_rx))
            .ok();

        Self {
            cmd_tx,
            sidebar_tx,
            config_tx,
            event_rx,
            tab_generations,
            shutdown,
            #[cfg(windows)]
            device_watch_hwnd,
            config_worker,
        }
    }

    /// Request an asynchronous directory listing for `tab_id`, cancelling only older listings
    /// belonging to the same tab.
    #[must_use]
    pub fn request_load(&self, tab_id: u64, path: PathBuf) -> u64 {
        let gen_id = next_request_id();
        self.tab_generations.lock().insert(tab_id, gen_id);
        let _ = self.cmd_tx.send(LoaderCommand::LoadDir {
            tab_id,
            generation: gen_id,
            path,
        });
        gen_id
    }

    /// Cancel any in-flight directory load for `tab_id`.
    pub fn cancel_tab(&self, tab_id: u64) {
        self.tab_generations
            .lock()
            .insert(tab_id, next_request_id());
    }

    /// Refresh logical drives, Windows Quick Access, Recent Files, OneDrive & WSL on sidebar thread.
    pub fn request_sidebar_refresh(&self) {
        let _ = self.sidebar_tx.send(SidebarCommand::Refresh);
    }

    /// Asynchronously enumerate child subdirectories for an expanded left-sidebar tree node.
    pub fn request_tree_children(
        &self,
        generation: u64,
        parent: PathBuf,
        show_hidden: bool,
        show_super_hidden: bool,
    ) {
        let _ = self.sidebar_tx.send(SidebarCommand::LoadTreeChildren {
            generation,
            parent,
            show_hidden,
            show_super_hidden,
        });
    }

    /// Reload built-in and external skins off the UI thread.
    pub fn request_skins_reload(&self, themes_dir: PathBuf) {
        let _ = self.cmd_tx.send(LoaderCommand::ReloadSkins(themes_dir));
    }

    /// Enqueue an atomic config write on the dedicated config I/O thread (coalesced).
    pub fn request_save_config(&self, path: PathBuf, config: AppConfig) {
        let _ = self.config_tx.send(ConfigCommand::Save {
            path,
            config: Box::new(config),
        });
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<LoadEvent> {
        &self.event_rx
    }
}

impl Drop for DirectoryLoader {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        #[cfg(windows)]
        {
            let raw = self.device_watch_hwnd.swap(0, Ordering::AcqRel);
            if raw != 0 {
                use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
                // SAFETY: Posts `WM_CLOSE` to our watcher window so `GetMessageW` exits promptly.
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(raw as *mut std::ffi::c_void)),
                        WM_CLOSE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
        }
        self.tab_generations.lock().clear();
        let _ = self.cmd_tx.send(LoaderCommand::Shutdown);
        let _ = self.sidebar_tx.send(SidebarCommand::Shutdown);
        let _ = self.config_tx.send(ConfigCommand::Shutdown);
        // Ensure pending atomic config flushes finish before process exit.
        if let Some(handle) = self.config_worker.take() {
            let _ = handle.join();
        }
    }
}

fn is_tab_current(
    tab_gens: &Mutex<HashMap<u64, u64>>,
    shutdown: &AtomicBool,
    tab_id: u64,
    generation: u64,
) -> bool {
    !shutdown.load(Ordering::Acquire) && tab_gens.lock().get(&tab_id).copied() == Some(generation)
}

fn run_dir_loop(
    cmd_rx: Receiver<LoaderCommand>,
    event_tx: Sender<LoadEvent>,
    tab_gens: Arc<Mutex<HashMap<u64, u64>>>,
    shutdown: Arc<AtomicBool>,
) {
    while let Ok(cmd) = cmd_rx.recv() {
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        match cmd {
            LoaderCommand::Shutdown => break,
            LoaderCommand::ReloadSkins(dir) => {
                ensure_theme_template(&dir);
                let skins = load_all_skins(&dir);
                let _ = event_tx.send(LoadEvent::SkinsUpdated(skins));
            }
            LoaderCommand::LoadDir {
                tab_id,
                generation,
                path,
            } => {
                run_load_dir(tab_id, generation, path, &event_tx, &tab_gens, &shutdown);
            }
        }
    }
}

fn run_sidebar_loop(
    rx: Receiver<SidebarCommand>,
    event_tx: Sender<LoadEvent>,
    shutdown: Arc<AtomicBool>,
) {
    while let Ok(cmd) = rx.recv() {
        if shutdown.load(Ordering::Acquire) || matches!(cmd, SidebarCommand::Shutdown) {
            break;
        }
        match cmd {
            SidebarCommand::Shutdown => break,
            SidebarCommand::LoadTreeChildren {
                generation,
                parent,
                show_hidden,
                show_super_hidden,
            } => {
                let children =
                    list_child_subdirectories(&parent, show_hidden, show_super_hidden, 2_000);
                if event_tx
                    .send(LoadEvent::TreeChildrenLoaded {
                        generation,
                        parent,
                        children,
                    })
                    .is_err()
                {
                    break;
                }
            }
            SidebarCommand::RefreshHighContrast => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let hc = crate::skin::high_contrast::system_high_contrast_skin().map(Box::new);
                if event_tx.send(LoadEvent::HighContrastUpdated(hc)).is_err() {
                    break;
                }
            }
            SidebarCommand::Refresh => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let drives = list_drives();
                if event_tx
                    .send(LoadEvent::DrivesUpdated(drives.clone()))
                    .is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let onedrives = detect_onedrive_folders();
                if event_tx
                    .send(LoadEvent::OneDriveUpdated(onedrives))
                    .is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let wsl = read_wsl_distros();
                if event_tx.send(LoadEvent::WslDistrosUpdated(wsl)).is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let quick = read_windows_quick_access(&drives);
                if event_tx.send(LoadEvent::QuickAccessUpdated(quick)).is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let recent = read_windows_recent_files(&drives, 20);
                if event_tx
                    .send(LoadEvent::RecentFilesUpdated(recent))
                    .is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let shell_new = read_windows_shell_new_entries(12);
                if event_tx
                    .send(LoadEvent::ShellNewUpdated(shell_new))
                    .is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let libs = read_windows_libraries();
                if event_tx.send(LoadEvent::LibrariesUpdated(libs)).is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let native_favs = read_windows_links_favorites();
                if event_tx
                    .send(LoadEvent::NativeFavoritesUpdated(native_favs))
                    .is_err()
                    || shutdown.load(Ordering::Acquire)
                {
                    break;
                }
                let idx_dir = crate::search::preferred_index_dir();
                if event_tx.send(LoadEvent::IndexDirResolved(idx_dir)).is_err() {
                    break;
                }
            }
        }
    }
}

fn run_config_loop(rx: Receiver<ConfigCommand>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            ConfigCommand::Shutdown => break,
            ConfigCommand::Save { path, config } => {
                let mut latest = (path, config);
                let mut stop_after = false;
                while let Ok(next) = rx.try_recv() {
                    match next {
                        ConfigCommand::Save { path, config } => latest = (path, config),
                        ConfigCommand::Shutdown => {
                            stop_after = true;
                            break;
                        }
                    }
                }
                if let Err(err) = save_config_to(&latest.0, &latest.1) {
                    log::warn!("后台保存配置失败: {err}");
                }
                if stop_after {
                    break;
                }
            }
        }
    }
}

fn run_load_dir(
    tab_id: u64,
    generation: u64,
    path: PathBuf,
    event_tx: &Sender<LoadEvent>,
    tab_gens: &Arc<Mutex<HashMap<u64, u64>>>,
    shutdown: &Arc<AtomicBool>,
) {
    if !is_tab_current(tab_gens, shutdown, tab_id, generation) {
        return;
    }
    let start = Instant::now();
    let zip_split = crate::archive_fs::split_zip_virtual_path(&path);
    let is_zip_target = zip_split.is_some();
    let _ = event_tx.send(LoadEvent::Started {
        tab_id,
        generation,
        path: path.clone(),
        zip_root: zip_split.as_ref().map(|(z, _)| z.clone()),
    });

    let outcome = if let Some((zip_path, inner)) = zip_split {
        crate::archive_fs::stream_zip_directory(
            &zip_path,
            &inner,
            |entries| {
                if !is_tab_current(tab_gens, shutdown, tab_id, generation) {
                    return false;
                }
                event_tx
                    .send(LoadEvent::Batch {
                        tab_id,
                        generation,
                        entries,
                    })
                    .is_ok()
            },
            || !is_tab_current(tab_gens, shutdown, tab_id, generation),
        )
    } else {
        stream_directory_entries(&path, |entries| {
            if !is_tab_current(tab_gens, shutdown, tab_id, generation) {
                return false;
            }
            event_tx
                .send(LoadEvent::Batch {
                    tab_id,
                    generation,
                    entries,
                })
                .is_ok()
        })
    };

    if !is_tab_current(tab_gens, shutdown, tab_id, generation) {
        return;
    }

    match outcome {
        Ok(total_entries) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            let _ = event_tx.send(LoadEvent::Finished {
                tab_id,
                generation,
                total_entries,
                elapsed_ms,
            });
        }
        Err(err) => {
            if !is_zip_target && path.is_file() {
                let _ = event_tx.send(LoadEvent::OpenFileInstead {
                    tab_id,
                    generation,
                    path,
                });
            } else {
                let _ = event_tx.send(LoadEvent::Failed {
                    tab_id,
                    generation,
                    path,
                    message: err.to_string(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;
    use tempfile::tempdir;

    #[test]
    fn loader_streams_multiple_tabs_independently_without_cancelling_each_other() {
        let dir_a = tempdir().expect("tempdir A");
        let dir_b = tempdir().expect("tempdir B");
        fs::write(dir_a.path().join("a.txt"), b"a").expect("write a");
        fs::write(dir_b.path().join("b.txt"), b"b").expect("write b");

        let loader = DirectoryLoader::spawn();
        let gen_a = loader.request_load(1, dir_a.path().to_path_buf());
        let gen_b = loader.request_load(2, dir_b.path().to_path_buf());
        assert_ne!(gen_a, gen_b);

        let (mut done_a, mut done_b) = (false, false);
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !(done_a && done_b) {
            if let Ok(evt) = loader.receiver().recv_timeout(Duration::from_millis(200))
                && let LoadEvent::Finished {
                    tab_id, generation, ..
                } = evt
            {
                if tab_id == 1 && generation == gen_a {
                    done_a = true;
                }
                if tab_id == 2 && generation == gen_b {
                    done_b = true;
                }
            }
        }

        assert!(done_a, "Tab A load must not be cancelled by Tab B");
        assert!(done_b, "Tab B load must complete");
    }
}
