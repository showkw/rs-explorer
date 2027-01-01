use std::path::Path;

/// Decoded 32-bit BGRA icon pixels suitable for direct GPUI `RenderImage` upload.
#[derive(Debug, Clone)]
pub struct IconPixels {
    pub width: u32,
    pub height: u32,
    /// Raw BGRA8 bytes (`width * height * 4`).
    pub bgra: Vec<u8>,
}

/// Extract the authentic Windows Shell small icon for a file extension or folder without
/// touching disk when `SHGFI_USEFILEATTRIBUTES` is used, ensuring zero-stall icon rendering.
#[cfg(windows)]
#[must_use]
pub fn extract_entry_icon(extension: &str, is_dir: bool) -> Option<IconPixels> {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows::Win32::UI::Shell::{
        SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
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
    let mut info = SHFILEINFOW::default();

    // SAFETY: `name_w` is NUL-terminated UTF-16 and `info` receives an owned `HICON`.
    let rc = unsafe {
        SHGetFileInfoW(
            PCWSTR(name_w.as_ptr()),
            attrs,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if rc == 0 || info.hIcon.is_invalid() {
        return None;
    }

    hicon_to_bgra(info.hIcon)
}

/// Extract the real Windows icon for a specific drive root or known folder path (e.g. `C:\`).
#[cfg(windows)]
#[must_use]
pub fn extract_drive_icon(path: &Path) -> Option<IconPixels> {
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
    use windows::core::PCWSTR;

    let path_w = crate::ops::to_utf16_nul(path);
    let mut info = SHFILEINFOW::default();
    // SAFETY: `path_w` is NUL-terminated UTF-16 and `info` receives an owned `HICON`.
    let rc = unsafe {
        SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        )
    };
    if rc == 0 || info.hIcon.is_invalid() {
        return None;
    }

    hicon_to_bgra(info.hIcon)
}

#[cfg(not(windows))]
#[must_use]
pub fn extract_entry_icon(_extension: &str, _is_dir: bool) -> Option<IconPixels> {
    None
}

#[cfg(not(windows))]
#[must_use]
pub fn extract_drive_icon(_path: &Path) -> Option<IconPixels> {
    None
}

#[cfg(windows)]
fn hicon_to_bgra(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<IconPixels> {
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
            // Negative height requests top-down BGRA scanlines directly.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // SAFETY: `bgra` holds `width * height * 4` bytes matching `bi` top-down 32-bit BGRA format.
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

    // If legacy icon has all-zero alpha bytes, reconstruct alpha from `hbmMask`.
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
        }
    }
}
