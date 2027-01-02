use crossbeam_channel::{Receiver, Sender, unbounded};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

pub use crate::shellguard::thumb_worker::{extract_file_thumbnail, is_unc_or_network_path};

/// Decoded 32-bit BGRA icon pixels suitable for direct GPUI `RenderImage` upload.
#[derive(Debug, Clone)]
pub struct IconPixels {
    pub width: u32,
    pub height: u32,
    /// Raw BGRA8 bytes (`width * height * 4`).
    pub bgra: Vec<u8>,
}

/// Cache key identifying a requested Windows Shell icon or media thumbnail.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconKey {
    FolderSmall,
    FolderLarge,
    ExtensionSmall(String),
    ExtensionLarge(String),
    PathSmall(PathBuf),
    PathLarge(PathBuf),
    Thumbnail(PathBuf),
}

/// Outcome returned synchronously when submitting an icon/thumbnail request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconRequestStatus {
    /// Request queued cleanly with no eviction.
    Queued,
    /// Request queued after evicting an older unseen entry from the bounded thumbnail ring.
    QueuedEvicted(IconKey, u64),
    /// Request could not be queued because the background worker is unavailable or stopped.
    WorkerStopped,
}

/// Completed icon, thumbnail, or OS-localized file type delivered asynchronously to the UI thread.
#[derive(Debug, Clone)]
pub struct IconReady {
    pub key: IconKey,
    pub generation: u64,
    pub pixels: Option<IconPixels>,
    pub type_name: Option<String>,
    /// `true` when skipped due to generation cancellation or queue trimming (do NOT cache `None`).
    pub cancelled: bool,
    /// `true` when sandbox timed out, failed to spawn, or circuit-opened (retry after cooldown).
    pub transient_error: bool,
}

enum IconCmd {
    Fetch(IconKey, u64),
    Shutdown,
}

/// Dedicated background COM STA worker extracting Windows Shell icons off the GPUI UI thread
/// so `SHGetFileInfoW` / GDI calls never stall rendering frames.
pub struct IconWorker {
    req_tx: Sender<IconCmd>,
    thumb_worker: crate::shellguard::thumb_worker::ThumbWorker,
    res_rx: Receiver<IconReady>,
    shutdown: Arc<AtomicBool>,
}

impl IconWorker {
    #[must_use]
    pub fn spawn() -> Self {
        Self::spawn_inner(true)
    }

    /// Test-only constructor running thumbnail extraction on the background STA thread directly
    /// (for integration-test binaries whose `current_exe()` does not handle `--shellguard`).
    #[doc(hidden)]
    #[must_use]
    pub fn spawn_direct_thumbs() -> Self {
        Self::spawn_inner(false)
    }

    fn spawn_inner(isolated_thumbs: bool) -> Self {
        let (req_tx, req_rx) = unbounded::<IconCmd>();
        let (res_tx, res_rx) = unbounded::<IconReady>();
        let thumb_worker =
            crate::shellguard::thumb_worker::ThumbWorker::spawn(res_tx.clone(), isolated_thumbs);
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shut = Arc::clone(&shutdown);
        // Detached STA icon thread checks `shutdown` before every fetch so window close is instant.
        let _ = thread::Builder::new()
            .name("rs-explorer-icons-sta".to_string())
            .spawn(move || run_icon_loop(req_rx, res_tx, worker_shut));
        Self {
            req_tx,
            thumb_worker,
            res_rx,
            shutdown,
        }
    }

    pub fn request(&self, key: IconKey) {
        let _ = self.request_with_generation(key, 0);
    }

    /// Submit an icon/thumbnail fetch synchronously with bounded-queue eviction feedback.
    #[must_use]
    pub fn request_with_generation(&self, key: IconKey, generation: u64) -> IconRequestStatus {
        if let IconKey::Thumbnail(path) = key {
            return match self.thumb_worker.request(path, 192, generation) {
                Ok(None) => IconRequestStatus::Queued,
                Ok(Some((p, g))) => IconRequestStatus::QueuedEvicted(IconKey::Thumbnail(p), g),
                Err(()) => IconRequestStatus::WorkerStopped,
            };
        }
        if self.req_tx.send(IconCmd::Fetch(key, generation)).is_ok() {
            IconRequestStatus::Queued
        } else {
            IconRequestStatus::WorkerStopped
        }
    }

    /// Immediately cancel all queued thumbnail decodes older than `min_generation`.
    pub fn cancel_thumbnails_before(&self, min_generation: u64) {
        self.thumb_worker.cancel_before(min_generation);
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<IconReady> {
        &self.res_rx
    }
}

impl Drop for IconWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = self.req_tx.send(IconCmd::Shutdown);
    }
}

fn run_icon_loop(req_rx: Receiver<IconCmd>, res_tx: Sender<IconReady>, shutdown: Arc<AtomicBool>) {
    #[cfg(windows)]
    let _com = init_sta_com();

    while let Ok(cmd) = req_rx.recv() {
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        let IconCmd::Fetch(key, generation) = cmd else {
            break;
        };
        let (pixels, type_name) = match &key {
            IconKey::FolderSmall => extract_entry_icon_and_type("", true, false),
            IconKey::FolderLarge => extract_entry_icon_and_type("", true, true),
            IconKey::ExtensionSmall(ext) => extract_entry_icon_and_type(ext, false, false),
            IconKey::ExtensionLarge(ext) => extract_entry_icon_and_type(ext, false, true),
            IconKey::PathSmall(path) => extract_path_icon_and_type(path, false),
            IconKey::PathLarge(path) => extract_path_icon_and_type(path, true),
            IconKey::Thumbnail(path) => (extract_file_thumbnail(path, 192), None),
        };
        let _ = res_tx.send(IconReady {
            key,
            generation,
            pixels,
            type_name,
            cancelled: false,
            transient_error: false,
        });
    }
}

#[cfg(windows)]
struct StaGuard(bool);
#[cfg(windows)]
impl Drop for StaGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches `CoInitializeEx` on this worker thread.
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(windows)]
fn init_sta_com() -> StaGuard {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: Initialize single-threaded COM apartment once for `SHGetFileInfoW`.
    StaGuard(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
}

/// Extract the authentic Windows Shell small icon for a file extension or folder.
#[must_use]
pub fn extract_entry_icon(extension: &str, is_dir: bool) -> Option<IconPixels> {
    extract_entry_icon_and_type(extension, is_dir, false).0
}

/// Extract the real Windows Shell small icon for a specific drive root or known folder path.
#[must_use]
pub fn extract_drive_icon(path: &Path) -> Option<IconPixels> {
    extract_path_icon_and_type(path, false).0
}

#[cfg(windows)]
fn extract_entry_icon_and_type(
    extension: &str,
    is_dir: bool,
    large: bool,
) -> (Option<IconPixels>, Option<String>) {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows::Win32::UI::Shell::{
        SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SMALLICON, SHGFI_SYSICONINDEX,
        SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
    };
    use windows::core::PCWSTR;

    let dummy_name = if is_dir {
        "folder".to_string()
    } else if extension.is_empty() {
        "file".to_string()
    } else {
        format!("file.{extension}")
    };
    let name_w: Vec<u16> = dummy_name.encode_utf16().chain(Some(0)).collect();
    let attrs = if is_dir {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    let flags = if large {
        SHGFI_SYSICONINDEX | SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES
    } else {
        SHGFI_ICON | SHGFI_TYPENAME | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES
    };
    let mut info = SHFILEINFOW::default();

    // SAFETY: `name_w` is NUL-terminated UTF-16 and `info` receives icon index/handle + type name.
    let rc = unsafe {
        SHGetFileInfoW(
            PCWSTR(name_w.as_ptr()),
            attrs,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if rc == 0 {
        return (None, None);
    }
    let end = info
        .szTypeName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szTypeName.len());
    let type_name = {
        let s = String::from_utf16_lossy(&info.szTypeName[..end]);
        (!s.is_empty()).then_some(s)
    };
    let pixels = if large {
        extract_high_res_sys_icon(info.iIcon).or_else(|| {
            let mut fb = SHFILEINFOW::default();
            // SAFETY: Fallback to standard 32x32 large icon when `SHGetImageList` is unavailable.
            let ok = unsafe {
                SHGetFileInfoW(
                    PCWSTR(name_w.as_ptr()),
                    attrs,
                    Some(&mut fb),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
                )
            };
            (ok != 0 && !fb.hIcon.is_invalid()).then(|| hicon_to_bgra(fb.hIcon))?
        })
    } else if info.hIcon.is_invalid() {
        None
    } else {
        hicon_to_bgra(info.hIcon)
    };
    (pixels, type_name)
}

#[cfg(windows)]
fn extract_path_icon_and_type(path: &Path, large: bool) -> (Option<IconPixels>, Option<String>) {
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{
        SHFILEINFOW, SHGFI_ADDOVERLAYS, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SMALLICON,
        SHGFI_SYSICONINDEX, SHGFI_TYPENAME, SHGetFileInfoW,
    };
    use windows::core::PCWSTR;

    let path_w = crate::ops::to_utf16_nul(path);
    let flags = if large {
        SHGFI_SYSICONINDEX | SHGFI_TYPENAME | SHGFI_ADDOVERLAYS
    } else {
        SHGFI_ICON | SHGFI_TYPENAME | SHGFI_ADDOVERLAYS | SHGFI_SMALLICON
    };
    let mut info = SHFILEINFOW::default();
    // SAFETY: `path_w` is NUL-terminated UTF-16 and `info` receives icon index/handle + type name.
    let rc = unsafe {
        SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if rc == 0 {
        return (None, None);
    }
    let end = info
        .szTypeName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szTypeName.len());
    let type_name = {
        let s = String::from_utf16_lossy(&info.szTypeName[..end]);
        (!s.is_empty()).then_some(s)
    };
    let pixels = if large {
        extract_high_res_sys_icon(info.iIcon).or_else(|| {
            let mut fb = SHFILEINFOW::default();
            // SAFETY: Fallback to standard 32x32 large icon when `SHGetImageList` is unavailable.
            let ok = unsafe {
                SHGetFileInfoW(
                    PCWSTR(path_w.as_ptr()),
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    Some(&mut fb),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_ADDOVERLAYS | SHGFI_LARGEICON,
                )
            };
            (ok != 0 && !fb.hIcon.is_invalid()).then(|| hicon_to_bgra(fb.hIcon))?
        })
    } else if info.hIcon.is_invalid() {
        None
    } else {
        hicon_to_bgra(info.hIcon)
    };
    (pixels, type_name)
}

/// Extract a crisp high-DPI icon from Windows' system `IImageList`: tries `SHIL_JUMBO` (256x256 ->
/// 128x128 anti-aliased downsample) and automatically falls back to `SHIL_EXTRALARGE` (48x48) if
/// Windows placed a small legacy icon only in the top-left corner of the 256x256 frame.
#[cfg(windows)]
fn extract_high_res_sys_icon(icon_index: i32) -> Option<IconPixels> {
    use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
    use windows::Win32::UI::Shell::{SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO};

    let fetch_from_list = |list_id: u32| -> Option<IconPixels> {
        // SAFETY: `SHGetImageList` returns a COM `IImageList` on this STA thread.
        let list: IImageList = unsafe { SHGetImageList(list_id as i32) }.ok()?;
        // SAFETY: `GetIcon` returns a newly owned `HICON` freed inside `hicon_to_bgra_raw`.
        let hicon = unsafe { list.GetIcon(icon_index, ILD_TRANSPARENT.0) }.ok()?;
        hicon_to_bgra_raw(hicon)
    };

    if let Some(jumbo) = fetch_from_list(SHIL_JUMBO)
        && !crate::menu_bitmap::is_jumbo_top_left_only(&jumbo)
    {
        let crisp = crate::menu_bitmap::downsample_2x2(jumbo);
        return Some(crate::menu_bitmap::pad_transparent_border(crisp));
    }
    fetch_from_list(SHIL_EXTRALARGE).map(crate::menu_bitmap::pad_transparent_border)
}

#[cfg(not(windows))]
fn extract_entry_icon_and_type(
    _extension: &str,
    _is_dir: bool,
    _large: bool,
) -> (Option<IconPixels>, Option<String>) {
    (None, None)
}

#[cfg(not(windows))]
fn extract_path_icon_and_type(_path: &Path, _large: bool) -> (Option<IconPixels>, Option<String>) {
    (None, None)
}

#[cfg(windows)]
fn hicon_to_bgra(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<IconPixels> {
    hicon_to_bgra_raw(hicon).map(crate::menu_bitmap::pad_transparent_border)
}

#[cfg(windows)]
fn hicon_to_bgra_raw(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<IconPixels> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    struct IconGuard(windows::Win32::UI::WindowsAndMessaging::HICON);
    impl Drop for IconGuard {
        fn drop(&mut self) {
            // SAFETY: Destroys owned `HICON` returned by `SHGetFileInfoW`.
            let _ = unsafe { DestroyIcon(self.0) };
        }
    }

    struct BitmapGuard(HBITMAP);
    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Frees GDI bitmap returned by `GetIconInfo`.
                let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
            }
        }
    }

    let _icon_guard = IconGuard(hicon);
    let mut icon_info = ICONINFO::default();
    // SAFETY: `hicon` is valid and `icon_info` is writable stack storage.
    unsafe { GetIconInfo(hicon, &mut icon_info) }.ok()?;
    let _color_guard = BitmapGuard(icon_info.hbmColor);
    let _mask_guard = BitmapGuard(icon_info.hbmMask);

    let bmp_handle = if !icon_info.hbmColor.is_invalid() {
        icon_info.hbmColor
    } else {
        icon_info.hbmMask
    };

    let mut bmp = BITMAP::default();
    // SAFETY: Query bitmap dimensions into `bmp`.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(bmp_handle.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bmp as *mut BITMAP).cast::<c_void>()),
        )
    };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        return None;
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight as u32;
    // SAFETY: Creates a memory DC compatible with screen; deleted before returning.
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return None;
    }

    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // SAFETY: `bgra` holds `width * height * 4` bytes matching top-down 32-bit BGRA format.
    let lines = unsafe {
        GetDIBits(
            hdc,
            bmp_handle,
            0,
            height,
            Some(bgra.as_mut_ptr().cast::<c_void>()),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };

    let any_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if lines > 0 && !any_alpha && !icon_info.hbmMask.is_invalid() {
        let mut mask = vec![0u8; (width * height * 4) as usize];
        // SAFETY: Same dimensions as color bitmap.
        let mask_lines = unsafe {
            GetDIBits(
                hdc,
                icon_info.hbmMask,
                0,
                height,
                Some(mask.as_mut_ptr().cast::<c_void>()),
                &mut bi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines > 0 {
            for (dst, m) in bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask.as_chunks::<4>().0.iter())
            {
                dst[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
    }

    // SAFETY: Frees temporary memory DC.
    let _ = unsafe { DeleteDC(hdc) };
    if lines == 0 {
        return None;
    }

    Some(IconPixels {
        width,
        height,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_real_windows_folder_and_file_icons() {
        #[cfg(windows)]
        {
            let folder = extract_entry_icon("", true).expect("extract folder icon");
            assert!(folder.width >= 16 && folder.height >= 16);
            assert_eq!(
                folder.bgra.len(),
                (folder.width * folder.height * 4) as usize
            );

            let txt = extract_entry_icon("txt", false).expect("extract txt icon");
            assert!(txt.width >= 16 && txt.height >= 16);

            // Verify native `IShellItemImageFactory` thumbnail extraction on a real BMP file.
            let dir = tempfile::tempdir().expect("tempdir");
            let bmp =
                crate::shell_ext::create_bmp_file(dir.path(), "preview_test").expect("create bmp");
            let thumb = extract_file_thumbnail(&bmp, 256).expect("extract bmp thumbnail");
            assert!(thumb.width > 0 && thumb.height > 0);
            assert_eq!(thumb.bgra.len(), (thumb.width * thumb.height * 4) as usize);

            // Verify IconWorker asynchronous thumbnail channel delivers real image pixels.
            let worker = IconWorker::spawn();
            assert_eq!(
                worker.request_with_generation(IconKey::Thumbnail(bmp), 1),
                IconRequestStatus::Queued
            );
            let ready = worker
                .receiver()
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("thumbnail ready");
            assert!(!ready.cancelled);
            assert!(ready.pixels.is_some());
        }
    }
}
