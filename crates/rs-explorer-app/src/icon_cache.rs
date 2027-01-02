use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;

use crossbeam_channel::Receiver;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rs_explorer_core::entry::FileEntry;
use rs_explorer_shell::{IconKey, IconPixels, IconReady, IconWorker};
use smallvec::smallvec;

/// Maximum per-file/path cached icons retained before FIFO eviction (extension icons stay resident).
const MAX_PATH_ICONS: usize = 512;

/// 100% non-blocking Windows Shell icon & file-type cache backed by a dedicated COM STA [`IconWorker`].
///
/// The GPUI render thread NEVER invokes `SHGetFileInfoW` or GDI directly: cache misses enqueue
/// an async lookup and return `None` immediately so the UI draws an instant Fluent fallback glyph
/// until the real Windows Shell icon and OS-localized file type description arrive.
pub struct IconCache {
    worker: IconWorker,
    entries: HashMap<IconKey, Option<Arc<RenderImage>>>,
    type_names: HashMap<IconKey, String>,
    path_order: VecDeque<IconKey>,
    pending: HashSet<IconKey>,
    invalidation_gen: u64,
}

impl IconCache {
    #[must_use]
    pub fn new() -> Self {
        Self {
            worker: IconWorker::spawn(),
            entries: HashMap::new(),
            type_names: HashMap::new(),
            path_order: VecDeque::new(),
            pending: HashSet::new(),
            invalidation_gen: 1,
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<IconReady> {
        self.worker.receiver()
    }

    /// Upload a completed background icon and OS type description into the in-memory GPU cache,
    /// discarding stale pre-invalidation per-path results and enforcing bounded FIFO memory.
    pub fn insert_ready(&mut self, ready: IconReady) {
        let is_path_key = matches!(ready.key, IconKey::PathSmall(_) | IconKey::PathLarge(_));
        if is_path_key && ready.generation < self.invalidation_gen {
            return;
        }
        self.pending.remove(&ready.key);
        if is_path_key && !self.entries.contains_key(&ready.key) {
            self.path_order.push_back(ready.key.clone());
            while self.path_order.len() > MAX_PATH_ICONS {
                if let Some(evicted) = self.path_order.pop_front() {
                    self.entries.remove(&evicted);
                    self.type_names.remove(&evicted);
                }
            }
        }
        if let Some(name) = ready.type_name {
            self.type_names.insert(ready.key.clone(), name);
        }
        let image = ready.pixels.and_then(pixels_to_render_image);
        self.entries.insert(ready.key, image);
    }

    /// Invalidate cached per-file icons inside `dir` and advance `invalidation_gen` so any
    /// in-flight pre-refresh worker response cannot repopulate stale icons.
    pub fn invalidate_dir(&mut self, dir: &Path) {
        self.invalidation_gen = self.invalidation_gen.saturating_add(1);
        let should_drop = |key: &IconKey| match key {
            IconKey::PathSmall(p) | IconKey::PathLarge(p) => p.parent() == Some(dir),
            _ => false,
        };
        self.entries.retain(|k, _| !should_drop(k));
        self.type_names.retain(|k, _| !should_drop(k));
        self.pending.retain(|k| !should_drop(k));
        self.path_order.retain(|k| !should_drop(k));
    }

    /// Lookup small icon for a [`FileEntry`], honoring custom Windows `desktop.ini` folder icons
    /// (`FILE_ATTRIBUTE_READONLY` / `SYSTEM`) and per-executable icons while staying O(1) for
    /// ordinary folders and extensions.
    pub fn entry_icon_for_entry(&mut self, entry: &FileEntry) -> Option<Arc<RenderImage>> {
        if entry.has_custom_folder_icon()
            && rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(&entry.path).is_none()
        {
            return self.path_small_icon(&entry.path);
        }
        self.entry_icon_for_path(&entry.path, &entry.extension, entry.is_dir())
    }

    /// Lookup large icon for a [`FileEntry`], honoring custom `desktop.ini` folder icons.
    pub fn entry_large_icon_for_entry(&mut self, entry: &FileEntry) -> Option<Arc<RenderImage>> {
        if entry.has_custom_folder_icon()
            && rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(&entry.path).is_none()
        {
            return self.path_large_icon(&entry.path);
        }
        self.entry_large_icon_for_path(&entry.path, &entry.extension, entry.is_dir())
    }

    /// Lookup small icon for a filesystem entry, using per-file `PathSmall` extraction for
    /// executables, shortcuts, icons, and installers (`.exe`, `.lnk`, `.url`, `.ico`, `.msi`, etc.)
    /// so every app displays its authentic icon while keeping O(1) extension caching for all others.
    pub fn entry_icon_for_path(
        &mut self,
        path: &Path,
        extension: &str,
        is_dir: bool,
    ) -> Option<Arc<RenderImage>> {
        if !is_dir && needs_per_file_icon(extension) {
            return self.path_small_icon(path);
        }
        self.entry_icon(extension, is_dir)
    }

    /// Lookup large icon for a filesystem entry (used in Icon / Tile views).
    pub fn entry_large_icon_for_path(
        &mut self,
        path: &Path,
        extension: &str,
        is_dir: bool,
    ) -> Option<Arc<RenderImage>> {
        if !is_dir && needs_per_file_icon(extension) {
            return self.path_large_icon(path);
        }
        let key = if is_dir {
            IconKey::FolderLarge
        } else {
            IconKey::ExtensionLarge(extension.to_lowercase())
        };
        self.lookup_or_enqueue(key)
    }

    /// Lookup small icon for a file extension or folder (enqueues background fetch on miss).
    pub fn entry_icon(&mut self, extension: &str, is_dir: bool) -> Option<Arc<RenderImage>> {
        let key = if is_dir {
            IconKey::FolderSmall
        } else {
            IconKey::ExtensionSmall(extension.to_lowercase())
        };
        self.lookup_or_enqueue(key)
    }

    /// Lookup cached Windows Shell localized file type description (e.g. `应用程序扩展`, `快捷方式`).
    #[must_use]
    pub fn entry_type_name_for_path(
        &self,
        path: &Path,
        extension: &str,
        is_dir: bool,
    ) -> Option<&str> {
        if !is_dir && needs_per_file_icon(extension) {
            let path_key = IconKey::PathSmall(path.to_path_buf());
            if let Some(name) = self.type_names.get(&path_key) {
                return Some(name.as_str());
            }
        }
        self.entry_type_name(extension, is_dir)
    }

    /// Lookup cached Windows Shell localized file type description by extension.
    #[must_use]
    pub fn entry_type_name(&self, extension: &str, is_dir: bool) -> Option<&str> {
        let key = if is_dir {
            IconKey::FolderSmall
        } else {
            IconKey::ExtensionSmall(extension.to_lowercase())
        };
        self.type_names.get(&key).map(String::as_str)
    }

    /// Lookup small real Shell icon for a specific folder or drive path (e.g. Desktop, C:\).
    pub fn path_small_icon(&mut self, path: &Path) -> Option<Arc<RenderImage>> {
        self.lookup_or_enqueue(IconKey::PathSmall(path.to_path_buf()))
    }

    /// Lookup large (32x32) real Shell icon for Home / This PC cards.
    pub fn path_large_icon(&mut self, path: &Path) -> Option<Arc<RenderImage>> {
        self.lookup_or_enqueue(IconKey::PathLarge(path.to_path_buf()))
    }

    fn lookup_or_enqueue(&mut self, key: IconKey) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }
        if self.pending.insert(key.clone()) {
            self.worker
                .request_with_generation(key, self.invalidation_gen);
        }
        None
    }
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

fn needs_per_file_icon(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "exe" | "lnk" | "url" | "ico" | "cur" | "ani" | "msi" | "scr" | "appref-ms" | "website"
    )
}

pub fn pixels_to_render_image(pixels: IconPixels) -> Option<Arc<RenderImage>> {
    // GPUI `RenderImage` expects BGRA bytes inside `image::RgbaImage` buffer directly on Windows.
    let rgba = RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
    let frame = Frame::new(rgba);
    Some(Arc::new(RenderImage::new(smallvec![frame])))
}
