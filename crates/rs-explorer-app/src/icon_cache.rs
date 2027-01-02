use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rs_explorer_core::entry::{CloudSyncState, FileEntry, FileKind};
use rs_explorer_shell::{
    IconKey, IconPixels, IconReady, IconRequestStatus, IconWorker, is_unc_or_network_path,
};
use smallvec::smallvec;

/// Maximum per-file/path cached icons retained before FIFO eviction.
const MAX_PATH_ICONS: usize = 512;
/// Maximum unique extension icons retained before FIFO eviction (prevents random-ext VRAM DoS).
const MAX_EXT_ICONS: usize = 512;
/// Maximum cached image/media thumbnails retained in GPU memory (~37 MB upper bound at 192px).
const MAX_THUMBNAILS: usize = 256;
/// Cooldown after transient `--shellguard` timeout/circuit-breaker failure before retrying.
const TRANSIENT_THUMB_BACKOFF: Duration = Duration::from_secs(15);
const MAX_BACKOFF_ENTRIES: usize = 128;

/// 100% non-blocking Windows Shell icon, thumbnail & file-type cache backed by [`IconWorker`].
///
/// The GPUI render thread NEVER invokes `SHGetFileInfoW`, `IShellItemImageFactory`, or GDI directly:
/// cache misses enqueue an async lookup (with thumbnails isolated inside `--shellguard`) and return
/// `None` / extension-icon fallback immediately so rendering never stalls.
pub struct IconCache {
    worker: IconWorker,
    entries: HashMap<IconKey, Option<Arc<RenderImage>>>,
    type_names: HashMap<IconKey, String>,
    path_order: VecDeque<IconKey>,
    ext_order: VecDeque<IconKey>,
    thumb_order: VecDeque<IconKey>,
    /// Tracks `(key -> requested_generation)` so stale cancelled receipts never drop newer loads.
    pending: HashMap<IconKey, u64>,
    transient_backoff: HashMap<IconKey, Instant>,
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
            ext_order: VecDeque::new(),
            thumb_order: VecDeque::new(),
            pending: HashMap::new(),
            transient_backoff: HashMap::new(),
            invalidation_gen: 1,
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<IconReady> {
        self.worker.receiver()
    }

    /// Upload a completed background icon, thumbnail, or OS type description into the GPU cache,
    /// clearing `pending` only when generations match and enforcing bounded FIFO memory across all
    /// key classes (`Thumbnail`, `Path*`, `Extension*`).
    pub fn insert_ready(&mut self, ready: IconReady) {
        if self.pending.get(&ready.key).copied() == Some(ready.generation) {
            self.pending.remove(&ready.key);
        }
        if ready.cancelled {
            return;
        }
        let is_thumb = matches!(ready.key, IconKey::Thumbnail(_));
        let is_path_key = matches!(ready.key, IconKey::PathSmall(_) | IconKey::PathLarge(_));
        let is_ext_key = matches!(
            ready.key,
            IconKey::ExtensionSmall(_) | IconKey::ExtensionLarge(_)
        );
        if (is_path_key || is_thumb) && ready.generation < self.invalidation_gen {
            return;
        }
        if ready.transient_error {
            if self.transient_backoff.len() >= MAX_BACKOFF_ENTRIES {
                let now = Instant::now();
                self.transient_backoff.retain(|_, until| *until > now);
                if self.transient_backoff.len() >= MAX_BACKOFF_ENTRIES
                    && let Some(oldest) = self
                        .transient_backoff
                        .iter()
                        .min_by_key(|(_, until)| **until)
                        .map(|(k, _)| k.clone())
                {
                    self.transient_backoff.remove(&oldest);
                }
            }
            self.transient_backoff
                .insert(ready.key, Instant::now() + TRANSIENT_THUMB_BACKOFF);
            return;
        }
        self.transient_backoff.remove(&ready.key);
        if is_thumb && !self.entries.contains_key(&ready.key) {
            self.thumb_order.push_back(ready.key.clone());
            while self.thumb_order.len() > MAX_THUMBNAILS {
                if let Some(evicted) = self.thumb_order.pop_front() {
                    self.entries.remove(&evicted);
                }
            }
        } else if is_path_key && !self.entries.contains_key(&ready.key) {
            self.path_order.push_back(ready.key.clone());
            while self.path_order.len() > MAX_PATH_ICONS {
                if let Some(evicted) = self.path_order.pop_front() {
                    self.entries.remove(&evicted);
                    self.type_names.remove(&evicted);
                }
            }
        } else if is_ext_key && !self.entries.contains_key(&ready.key) {
            self.ext_order.push_back(ready.key.clone());
            while self.ext_order.len() > MAX_EXT_ICONS {
                if let Some(evicted) = self.ext_order.pop_front() {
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

    /// Cancel queued off-screen thumbnail decodes on folder/tab switches without evicting cached ones.
    pub fn cancel_pending_thumbnails(&mut self) {
        self.invalidation_gen = self.invalidation_gen.saturating_add(1);
        self.pending
            .retain(|k, _| !matches!(k, IconKey::Thumbnail(_)));
        self.worker.cancel_thumbnails_before(self.invalidation_gen);
    }

    /// Invalidate cached per-file icons and thumbnails inside `dir` and advance `invalidation_gen`.
    pub fn invalidate_dir(&mut self, dir: &Path) {
        self.invalidation_gen = self.invalidation_gen.saturating_add(1);
        self.worker.cancel_thumbnails_before(self.invalidation_gen);
        let should_drop = |key: &IconKey| match key {
            IconKey::PathSmall(p) | IconKey::PathLarge(p) | IconKey::Thumbnail(p) => {
                p.parent() == Some(dir)
            }
            _ => false,
        };
        self.entries.retain(|k, _| !should_drop(k));
        self.type_names.retain(|k, _| !should_drop(k));
        let cur_gen = self.invalidation_gen;
        self.pending.retain(|k, g| {
            !should_drop(k) && !(matches!(k, IconKey::Thumbnail(_)) && *g < cur_gen)
        });
        self.transient_backoff.retain(|k, _| !should_drop(k));
        self.path_order.retain(|k| !should_drop(k));
        self.thumb_order.retain(|k| !should_drop(k));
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

    /// Lookup large icon or live media thumbnail for a [`FileEntry`], honoring custom `desktop.ini`
    /// folder icons and automatically showing real Windows thumbnails for local images/videos/PDFs.
    ///
    /// Strictly skips `CloudOnly` OneDrive placeholders, symlinks/reparse points, archive virtual
    /// entries, and UNC network paths to prevent forced cloud downloads or NTLMv2 credential leaks.
    pub fn entry_large_icon_for_entry(&mut self, entry: &FileEntry) -> Option<Arc<RenderImage>> {
        let is_real_fs =
            rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(&entry.path).is_none();
        if entry.has_custom_folder_icon() && is_real_fs {
            return self.path_large_icon(&entry.path);
        }
        let safe_local_media = !entry.is_dir()
            && is_real_fs
            && entry.size != Some(0)
            && entry.attributes.cloud_state != CloudSyncState::CloudOnly
            && !entry.attributes.reparse_point
            && !matches!(entry.kind, FileKind::SymlinkFile | FileKind::SymlinkDir)
            && !is_unc_or_network_path(&entry.path)
            && supports_grid_thumbnail(&entry.extension);

        if safe_local_media {
            let key = IconKey::Thumbnail(entry.path.clone());
            if let Some(cached) = self.entries.get(&key) {
                if let Some(img) = cached.clone() {
                    return Some(img);
                }
            } else {
                let backed_off = self
                    .transient_backoff
                    .get(&key)
                    .is_some_and(|until| Instant::now() < *until);
                if !backed_off {
                    self.enqueue_key(key);
                }
            }
        }
        self.entry_large_icon_for_path(&entry.path, &entry.extension, entry.is_dir())
    }

    /// Lookup small icon for a filesystem entry, using per-file `PathSmall` extraction for
    /// executables, shortcuts, icons, and installers.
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
            IconKey::ExtensionLarge(normalize_icon_ext(extension))
        };
        self.lookup_or_enqueue(key)
    }

    /// Lookup small icon for a file extension or folder (enqueues background fetch on miss).
    pub fn entry_icon(&mut self, extension: &str, is_dir: bool) -> Option<Arc<RenderImage>> {
        let key = if is_dir {
            IconKey::FolderSmall
        } else {
            IconKey::ExtensionSmall(normalize_icon_ext(extension))
        };
        self.lookup_or_enqueue(key)
    }

    /// Lookup cached Windows Shell localized file type description.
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
            IconKey::ExtensionSmall(normalize_icon_ext(extension))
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
        self.enqueue_key(key);
        None
    }

    fn enqueue_key(&mut self, key: IconKey) {
        if self.pending.contains_key(&key) {
            return;
        }
        let generation = self.invalidation_gen;
        self.pending.insert(key.clone(), generation);
        match self.worker.request_with_generation(key.clone(), generation) {
            IconRequestStatus::QueuedEvicted(evicted_key, evicted_gen) => {
                if self.pending.get(&evicted_key).copied() == Some(evicted_gen) {
                    self.pending.remove(&evicted_key);
                }
            }
            IconRequestStatus::Queued => {}
            IconRequestStatus::WorkerStopped => {
                self.pending.remove(&key);
            }
        }
    }
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_icon_ext(ext: &str) -> String {
    if ext.len() > 32 {
        String::new()
    } else {
        ext.to_lowercase()
    }
}

/// Returns `true` for image, video, and document types that display live Windows thumbnails
/// in Icon / Tile / Content views just like native Windows 11 File Explorer.
#[must_use]
pub fn supports_grid_thumbnail(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "bmp"
            | "gif"
            | "tif"
            | "tiff"
            | "heic"
            | "heif"
            | "avif"
            | "ico"
            | "svg"
            | "dds"
            | "tga"
            | "psd"
            | "cr2"
            | "nef"
            | "arw"
            | "dng"
            | "mp4"
            | "mkv"
            | "avi"
            | "mov"
            | "webm"
            | "wmv"
            | "m4v"
            | "pdf"
    )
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
