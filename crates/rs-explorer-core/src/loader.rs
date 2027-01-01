use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::config::{AppConfig, save_config_to};
use crate::entry::{DriveInfo, FileEntry, QuickAccessItem};
use crate::fs_win::{list_drives, list_known_folders, stream_directory_entries};
use crate::skin::{ThemeSkin, ensure_theme_template, load_all_skins};

/// Process-wide monotonically increasing request ID shared by directory loading and deep search
/// so events from different engines can never collide on the same numeric generation.
static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[must_use]
pub fn next_request_id() -> u64 {
    NEXT_REQUEST_ID.fetch_add(1, Ordering::AcqRel)
}

/// Asynchronous events produced by the background filesystem / config / skin worker.
#[derive(Debug)]
pub enum LoadEvent {
    Started {
        tab_id: u64,
        generation: u64,
        path: PathBuf,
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
    DrivesUpdated(Vec<DriveInfo>),
    QuickAccessUpdated(Vec<QuickAccessItem>),
    SkinsUpdated(Vec<ThemeSkin>),
}

enum LoaderCommand {
    LoadDir {
        tab_id: u64,
        generation: u64,
        path: PathBuf,
    },
    RefreshSidebar,
    ReloadSkins(PathBuf),
    SaveConfig {
        path: PathBuf,
        config: AppConfig,
    },
    Shutdown,
}

/// Non-blocking directory, sidebar, skin, and config worker with **per-tab** generation
/// cancellation (loading Tab B never cancels Tab A) and coalesced background config saves.
pub struct DirectoryLoader {
    cmd_tx: Sender<LoaderCommand>,
    event_rx: Receiver<LoadEvent>,
    tab_generations: Arc<Mutex<HashMap<u64, u64>>>,
    worker: Option<JoinHandle<()>>,
}

impl DirectoryLoader {
    #[must_use]
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<LoaderCommand>();
        let (event_tx, event_rx) = unbounded::<LoadEvent>();
        let tab_generations = Arc::new(Mutex::new(HashMap::new()));
        let worker_gens = Arc::clone(&tab_generations);

        let worker = thread::Builder::new()
            .name("rs-explorer-fs-loader".to_string())
            .spawn(move || run_loader_loop(cmd_rx, event_tx, worker_gens))
            .ok();

        Self {
            cmd_tx,
            event_rx,
            tab_generations,
            worker,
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

    /// Cancel any in-flight directory load for `tab_id` (e.g., when closing a tab or switching to search).
    pub fn cancel_tab(&self, tab_id: u64) {
        self.tab_generations
            .lock()
            .insert(tab_id, next_request_id());
    }

    /// Refresh logical drives and Windows Known Folders off the UI thread.
    pub fn request_sidebar_refresh(&self) {
        let _ = self.cmd_tx.send(LoaderCommand::RefreshSidebar);
    }

    /// Reload built-in and external skins off the UI thread.
    pub fn request_skins_reload(&self, themes_dir: PathBuf) {
        let _ = self.cmd_tx.send(LoaderCommand::ReloadSkins(themes_dir));
    }

    /// Enqueue an atomic config write off the UI thread (coalesced with any pending writes).
    pub fn request_save_config(&self, path: PathBuf, config: AppConfig) {
        let _ = self.cmd_tx.send(LoaderCommand::SaveConfig { path, config });
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<LoadEvent> {
        &self.event_rx
    }
}

impl Drop for DirectoryLoader {
    fn drop(&mut self) {
        self.tab_generations.lock().clear();
        let _ = self.cmd_tx.send(LoaderCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn is_tab_current(tab_gens: &Mutex<HashMap<u64, u64>>, tab_id: u64, generation: u64) -> bool {
    tab_gens.lock().get(&tab_id).copied() == Some(generation)
}

fn run_loader_loop(
    cmd_rx: Receiver<LoaderCommand>,
    event_tx: Sender<LoadEvent>,
    tab_gens: Arc<Mutex<HashMap<u64, u64>>>,
) {
    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            LoaderCommand::Shutdown => break,
            LoaderCommand::RefreshSidebar => {
                let quick = list_known_folders();
                let _ = event_tx.send(LoadEvent::QuickAccessUpdated(quick));
                let drives = list_drives();
                let _ = event_tx.send(LoadEvent::DrivesUpdated(drives));
            }
            LoaderCommand::ReloadSkins(dir) => {
                ensure_theme_template(&dir);
                let skins = load_all_skins(&dir);
                let _ = event_tx.send(LoadEvent::SkinsUpdated(skins));
            }
            LoaderCommand::SaveConfig { path, config } => {
                // Coalesce burst config saves so rapid navigation performs a single atomic flush.
                let mut latest = (path, config);
                let mut deferred = Vec::new();
                while let Ok(next) = cmd_rx.try_recv() {
                    match next {
                        LoaderCommand::SaveConfig { path, config } => latest = (path, config),
                        other => deferred.push(other),
                    }
                }
                if let Err(err) = save_config_to(&latest.0, &latest.1) {
                    log::warn!("后台保存配置失败: {err}");
                }
                for item in deferred {
                    if handle_deferred(item, &event_tx, &tab_gens) {
                        return;
                    }
                }
            }
            LoaderCommand::LoadDir {
                tab_id,
                generation,
                path,
            } => {
                run_load_dir(tab_id, generation, path, &event_tx, &tab_gens);
            }
        }
    }
}

fn handle_deferred(
    cmd: LoaderCommand,
    event_tx: &Sender<LoadEvent>,
    tab_gens: &Arc<Mutex<HashMap<u64, u64>>>,
) -> bool {
    match cmd {
        LoaderCommand::Shutdown => true,
        LoaderCommand::RefreshSidebar => {
            let _ = event_tx.send(LoadEvent::QuickAccessUpdated(list_known_folders()));
            let _ = event_tx.send(LoadEvent::DrivesUpdated(list_drives()));
            false
        }
        LoaderCommand::ReloadSkins(dir) => {
            ensure_theme_template(&dir);
            let _ = event_tx.send(LoadEvent::SkinsUpdated(load_all_skins(&dir)));
            false
        }
        LoaderCommand::SaveConfig { path, config } => {
            if let Err(err) = save_config_to(&path, &config) {
                log::warn!("后台保存配置失败: {err}");
            }
            false
        }
        LoaderCommand::LoadDir {
            tab_id,
            generation,
            path,
        } => {
            run_load_dir(tab_id, generation, path, event_tx, tab_gens);
            false
        }
    }
}

fn run_load_dir(
    tab_id: u64,
    generation: u64,
    path: PathBuf,
    event_tx: &Sender<LoadEvent>,
    tab_gens: &Arc<Mutex<HashMap<u64, u64>>>,
) {
    if !is_tab_current(tab_gens, tab_id, generation) {
        return;
    }
    let start = Instant::now();
    let _ = event_tx.send(LoadEvent::Started {
        tab_id,
        generation,
        path: path.clone(),
    });

    let outcome = stream_directory_entries(&path, |entries| {
        if !is_tab_current(tab_gens, tab_id, generation) {
            return false;
        }
        event_tx
            .send(LoadEvent::Batch {
                tab_id,
                generation,
                entries,
            })
            .is_ok()
    });

    if !is_tab_current(tab_gens, tab_id, generation) {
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
            let _ = event_tx.send(LoadEvent::Failed {
                tab_id,
                generation,
                path,
                message: err.to_string(),
            });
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
