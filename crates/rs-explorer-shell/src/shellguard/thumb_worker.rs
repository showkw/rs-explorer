use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use crossbeam_channel::Sender;

use crate::icon::{IconKey, IconPixels, IconReady};
use crate::shellguard::ShellGuardClient;

/// Bound pending thumbnail requests at ingress so rapid scrolling across massive photo libraries
/// drops scrolled-past entries immediately without accumulating channel backlog or UI cancel storms.
const MAX_PENDING_THUMBS: usize = 64;

struct ThumbQueueState {
    queue: VecDeque<(PathBuf, i32, u64)>,
    min_gen: u64,
    shutdown: bool,
    alive: bool,
}

/// Dedicated background thumbnail worker isolating third-party Shell codecs via `--shellguard`
/// while feeding decoded thumbnails directly into `IconWorker`'s shared `IconReady` channel.
pub(crate) struct ThumbWorker {
    shared: Arc<(Mutex<ThumbQueueState>, Condvar)>,
    shutdown_flag: Arc<AtomicBool>,
}

impl ThumbWorker {
    pub(crate) fn spawn(res_tx: Sender<IconReady>, isolated: bool) -> Self {
        let shared = Arc::new((
            Mutex::new(ThumbQueueState {
                queue: VecDeque::with_capacity(MAX_PENDING_THUMBS),
                min_gen: 0,
                shutdown: false,
                alive: true,
            }),
            Condvar::new(),
        ));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let bg_shared = Arc::clone(&shared);
        let bg_shut = Arc::clone(&shutdown_flag);
        if let Err(err) = thread::Builder::new()
            .name("rs-explorer-thumbs".to_string())
            .spawn(move || run_thumb_loop(bg_shared, res_tx, bg_shut, isolated))
        {
            log::warn!("failed to spawn thumbnail worker thread: {err}");
            let mut st = shared.0.lock().unwrap_or_else(|e| e.into_inner());
            st.alive = false;
        }
        Self {
            shared,
            shutdown_flag,
        }
    }

    /// Enqueue a bounded thumbnail request.
    /// Returns `Ok(Some((evicted_path, evicted_gen)))` when the 64-entry ingress ring drops the
    /// oldest unseen entry so `IconCache` clears its `pending` entry synchronously without IPC churn,
    /// or `Err(())` if the worker thread is unavailable/shut down.
    pub(crate) fn request(
        &self,
        path: PathBuf,
        size_px: i32,
        generation: u64,
    ) -> Result<Option<(PathBuf, u64)>, ()> {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.shutdown || !st.alive {
            return Err(());
        }
        if generation < st.min_gen {
            return Ok(Some((path, generation)));
        }
        st.min_gen = st.min_gen.max(generation);
        let evicted = if st.queue.len() >= MAX_PENDING_THUMBS {
            st.queue.pop_front().map(|(p, _, g)| (p, g))
        } else {
            None
        };
        st.queue.push_back((path, size_px, generation));
        cv.notify_one();
        Ok(evicted)
    }

    /// Immediately prune all queued requests older than `min_generation`.
    pub(crate) fn cancel_before(&self, min_generation: u64) {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        let floor = st.min_gen.max(min_generation);
        st.min_gen = floor;
        st.queue.retain(|(_, _, g)| *g >= floor);
    }
}

impl Drop for ThumbWorker {
    fn drop(&mut self) {
        self.shutdown_flag.store(true, Ordering::Release);
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.shutdown = true;
        st.queue.clear();
        cv.notify_all();
    }
}

enum ThumbOutcome {
    Pixels(IconPixels),
    NotAvailable,
    TransientError,
}

fn run_thumb_loop(
    shared: Arc<(Mutex<ThumbQueueState>, Condvar)>,
    res_tx: Sender<IconReady>,
    shutdown_flag: Arc<AtomicBool>,
    isolated: bool,
) {
    let mut guard_client: Option<ShellGuardClient> = None;
    let (lock, cv) = &*shared;

    loop {
        let next = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if st.shutdown {
                    break None;
                }
                while let Some(front) = st.queue.front() {
                    if front.2 < st.min_gen {
                        st.queue.pop_front();
                    } else {
                        break;
                    }
                }
                if let Some(item) = st.queue.pop_front() {
                    break Some(item);
                }
                st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        let Some((path, size_px, generation)) = next else {
            break;
        };

        let outcome = extract_via_sandbox(&mut guard_client, &path, size_px, isolated);
        if shutdown_flag.load(Ordering::Acquire) {
            break;
        }
        let stale = {
            let st = lock.lock().unwrap_or_else(|e| e.into_inner());
            generation < st.min_gen
        };
        let (pixels, cancelled, transient_error) = if stale {
            (None, true, false)
        } else {
            match outcome {
                ThumbOutcome::Pixels(px) => (Some(px), false, false),
                ThumbOutcome::NotAvailable => (None, false, false),
                ThumbOutcome::TransientError => (None, false, true),
            }
        };
        let _ = res_tx.send(IconReady {
            key: IconKey::Thumbnail(path),
            generation,
            pixels,
            type_name: None,
            cancelled,
            transient_error,
        });
    }

    if let Some(mut client) = guard_client.take() {
        client.shutdown();
    }
    let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
    st.alive = false;
}

fn extract_via_sandbox(
    slot: &mut Option<ShellGuardClient>,
    path: &Path,
    size_px: i32,
    isolated: bool,
) -> ThumbOutcome {
    if !isolated || cfg!(test) || std::env::var("RS_EXPLORER_NO_SHELLGUARD").as_deref() == Ok("1") {
        return match extract_file_thumbnail(path, size_px) {
            Some(px) => ThumbOutcome::Pixels(px),
            None => ThumbOutcome::NotAvailable,
        };
    }
    if slot.is_none() {
        match ShellGuardClient::new() {
            Ok(client) => *slot = Some(client),
            Err(err) => {
                log::warn!("grid shellguard init failed for {}: {err}", path.display());
                return ThumbOutcome::TransientError;
            }
        }
    }
    let Some(client) = slot.as_mut() else {
        return ThumbOutcome::TransientError;
    };
    match client.extract_thumbnail(path, size_px) {
        Ok(Some(px)) => ThumbOutcome::Pixels(px),
        Ok(None) => ThumbOutcome::NotAvailable,
        Err(err) => {
            log::warn!(
                "grid shellguard thumbnail suppressed (isolation preserved) for {}: {err}",
                path.display()
            );
            ThumbOutcome::TransientError
        }
    }
}

/// Returns `true` for UNC / SMB / network paths (`\\server\share`, `//server/share`,
/// `\\?\UNC\...`, `\\.\UNC\...`) while allowing local drive paths including `\\?\C:\...`.
#[must_use]
pub fn is_unc_or_network_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.starts_with(r"\\?\UNC\")
        || trimmed.starts_with(r"\\?\unc\")
        || trimmed.starts_with(r"\\.\UNC\")
        || trimmed.starts_with(r"\\.\unc\")
    {
        return true;
    }
    if let Some(after_ext) = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\\.\"))
    {
        let b = after_ext.as_bytes();
        return !(b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':');
    }
    trimmed.starts_with(r"\\") || trimmed.starts_with("//")
}

/// Extract a native high-resolution preview thumbnail (PNG/JPG/WEBP/BMP/GIF/HEIC/PDF/Video/Office)
/// via Windows `IShellItemImageFactory::GetImage`, safe to call on any background worker thread.
///
/// Hardened defense-in-depth:
/// - Rejects UNC/SMB paths & `FILE_ATTRIBUTE_REPARSE_POINT` (blocks NTLMv2 leak & symlink escapes).
/// - Restricts OneDrive/Cloud-Only (`OFFLINE`/`RECALL_*`) placeholders to `SIIGBF_INCACHEONLY` so
///   browsing or previewing never triggers forced cloud hydration downloads.
#[must_use]
pub fn extract_file_thumbnail(path: &Path, max_size: i32) -> Option<IconPixels> {
    #[cfg(windows)]
    {
        extract_file_thumbnail_win(path, max_size)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, max_size);
        None
    }
}

#[cfg(windows)]
fn extract_file_thumbnail_win(path: &Path, max_size: i32) -> Option<IconPixels> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, GetFileAttributesW,
        INVALID_FILE_ATTRIBUTES,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY,
        SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
    };
    use windows::core::PCWSTR;

    if is_unc_or_network_path(path) {
        return None;
    }

    let path_w = crate::ops::to_utf16_nul(path);
    // SAFETY: `path_w` is NUL-terminated UTF-16; queries attributes without following reparse target.
    let raw_attr = unsafe { GetFileAttributesW(PCWSTR(path_w.as_ptr())) };
    if raw_attr == INVALID_FILE_ATTRIBUTES {
        return None;
    }
    if (raw_attr & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
        return None;
    }
    let cloud_only_mask = FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
    let is_cloud_only = (raw_attr & cloud_only_mask) != 0;

    let _com = crate::worker_guard::ComStaGuard::init();
    let clamped = max_size.clamp(64, 1024);
    // SAFETY: `path_w` is a NUL-terminated UTF-16 path valid across `SHCreateItemFromParsingName`.
    let factory: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(path_w.as_ptr()), None) }.ok()?;

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let is_image_ext = matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "bmp"
            | "gif"
            | "ico"
            | "heic"
            | "heif"
            | "tif"
            | "tiff"
            | "svg"
            | "avif"
            | "dds"
            | "tga"
            | "psd"
            | "cr2"
            | "nef"
            | "arw"
            | "dng"
    );

    let size = SIZE {
        cx: clamped,
        cy: clamped,
    };
    let hbmp = if is_cloud_only {
        // SAFETY: Strictly cache-only thumbnail probe; never hydrates cloud-only placeholders.
        unsafe {
            factory.GetImage(
                size,
                SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY | SIIGBF_RESIZETOFIT,
            )
        }
        .ok()?
    } else {
        // SAFETY: `factory` is a valid COM interface on an initialized thread; `HBITMAP` is owned.
        unsafe { factory.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT) }
            .or_else(|err| {
                if is_image_ext {
                    // SAFETY: Fallback for local image files when thumbnail cache is disabled.
                    unsafe { factory.GetImage(size, SIIGBF_RESIZETOFIT) }
                } else {
                    Err(err)
                }
            })
            .ok()?
    };

    let pixels = crate::menu_bitmap::hbitmap_to_bgra_max(hbmp, 2048, true);
    // SAFETY: `hbmp` was returned by `IShellItemImageFactory::GetImage` and must be freed here.
    let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unc_network_path_guard_blocks_smb_and_allows_local_extended_paths() {
        assert!(is_unc_or_network_path(Path::new(r"\\evil\share\pic.png")));
        assert!(is_unc_or_network_path(Path::new(
            r"\\?\UNC\evil\share\pic.png"
        )));
        assert!(is_unc_or_network_path(Path::new("//evil/share/pic.png")));
        assert!(!is_unc_or_network_path(Path::new(r"C:\Photos\pic.png")));
        assert!(!is_unc_or_network_path(Path::new(r"\\?\D:\Photos\pic.png")));
        assert!(extract_file_thumbnail(Path::new(r"\\evil\share\pic.png"), 192).is_none());
    }
}
