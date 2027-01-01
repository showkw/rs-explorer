use crossbeam_channel::{Receiver, Sender, unbounded};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::CoreError;

/// Notification emitted when the currently watched directory changes on disk.
#[derive(Debug, Clone)]
pub struct WatchChange {
    pub directory: PathBuf,
}

enum WatchCmd {
    SwitchDir(PathBuf),
    FsEvent,
    Shutdown,
}

/// Non-blocking directory watcher backed by Win32 `ReadDirectoryChangesW`.
///
/// Both `watch()` registration and **trailing-edge** debouncing run on a dedicated background
/// thread so slow network drives never block the UI and the final event in a burst is never lost.
pub struct DirectoryWatcher {
    cmd_tx: Sender<WatchCmd>,
    change_rx: Receiver<WatchChange>,
    worker: Option<JoinHandle<()>>,
}

impl DirectoryWatcher {
    pub fn new(debounce: Duration) -> Result<Self, CoreError> {
        let (cmd_tx, cmd_rx) = unbounded::<WatchCmd>();
        let (change_tx, change_rx) = unbounded::<WatchChange>();
        let notify_tx = cmd_tx.clone();

        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let _ = notify_tx.send(WatchCmd::FsEvent);
        })
        .map_err(|e| CoreError::Watch(e.to_string()))?;

        let worker = thread::Builder::new()
            .name("rs-explorer-watcher".to_string())
            .spawn(move || run_watcher_loop(watcher, cmd_rx, change_tx, debounce))
            .map_err(|e| CoreError::Watch(e.to_string()))?;

        Ok(Self {
            cmd_tx,
            change_rx,
            worker: Some(worker),
        })
    }

    /// Asynchronously switch the watched directory off the UI thread (zero blocking).
    pub fn watch(&self, dir: PathBuf) {
        let _ = self.cmd_tx.send(WatchCmd::SwitchDir(dir));
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<WatchChange> {
        &self.change_rx
    }
}

impl Drop for DirectoryWatcher {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(WatchCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_watcher_loop(
    mut watcher: RecommendedWatcher,
    cmd_rx: Receiver<WatchCmd>,
    change_tx: Sender<WatchChange>,
    debounce: Duration,
) {
    let mut current_dir: Option<PathBuf> = None;
    let mut pending_deadline: Option<Instant> = None;

    loop {
        let next_cmd = if let Some(deadline) = pending_deadline {
            let now = Instant::now();
            if now >= deadline {
                pending_deadline = None;
                if let Some(ref dir) = current_dir {
                    let _ = change_tx.send(WatchChange {
                        directory: dir.clone(),
                    });
                }
                continue;
            }
            match cmd_rx.recv_timeout(deadline.saturating_duration_since(now)) {
                Ok(cmd) => Some(cmd),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            }
        };

        let Some(cmd) = next_cmd else {
            pending_deadline = None;
            if let Some(ref dir) = current_dir {
                let _ = change_tx.send(WatchChange {
                    directory: dir.clone(),
                });
            }
            continue;
        };

        match cmd {
            WatchCmd::Shutdown => break,
            WatchCmd::SwitchDir(new_dir) => {
                if current_dir.as_ref() == Some(&new_dir) {
                    continue;
                }
                if let Some(old) = current_dir.take() {
                    let _ = watcher.unwatch(&old);
                }
                pending_deadline = None;
                if watcher.watch(&new_dir, RecursiveMode::NonRecursive).is_ok() {
                    current_dir = Some(new_dir);
                }
            }
            WatchCmd::FsEvent => {
                if current_dir.is_some() {
                    // Trailing-edge debounce: coalesce bursts and always emit after quiet window.
                    pending_deadline = Some(Instant::now() + debounce);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn trailing_debounce_emits_after_burst_file_writes() {
        let dir = tempdir().expect("tempdir");
        let watcher = DirectoryWatcher::new(Duration::from_millis(60)).expect("watcher");
        watcher.watch(dir.path().to_path_buf());
        thread::sleep(Duration::from_millis(60));

        fs::write(dir.path().join("first.txt"), b"1").expect("write 1");
        thread::sleep(Duration::from_millis(20));
        fs::write(dir.path().join("second.txt"), b"2").expect("write 2");

        let evt = watcher
            .receiver()
            .recv_timeout(Duration::from_secs(3))
            .expect("should emit debounced change");
        assert_eq!(evt.directory, dir.path());
    }
}
