use crate::icon::IconPixels;

/// Convert a Win32 Shell-owned menu `HBITMAP` into 32-bit BGRA pixels for GPUI upload.
///
/// Guards against null and `HBMMENU_*` pseudo-handles (`1..=11`, `-1`) using **unsigned** pointer
/// checks so valid 64-bit sign-extended GDI handles (whose bit 31 is 1) are NEVER dropped.
#[cfg(windows)]
pub(crate) fn hbitmap_to_bgra(hbmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<IconPixels> {
    hbitmap_to_bgra_max(hbmp, 128, false)
}

/// Convert any Win32 `HBITMAP` up to `max_dim x max_dim` into top-down 32-bit BGRA pixels.
///
/// When `opaque_if_no_alpha` is `true` (used for photo/video/PDF thumbnails), a 32-bit bitmap
/// whose alpha channel is entirely zero is treated as fully opaque (preserving pure-black pixels).
#[cfg(windows)]
pub(crate) fn hbitmap_to_bgra_max(
    hbmp: windows::Win32::Graphics::Gdi::HBITMAP,
    max_dim: i32,
    opaque_if_no_alpha: bool,
) -> Option<IconPixels> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        GetDIBits, GetObjectW, HGDIOBJ,
    };

    let raw = hbmp.0 as usize;
    if raw == 0 || raw <= 0xFFFF || raw == usize::MAX {
        return None;
    }

    let mut bmp = BITMAP::default();
    // SAFETY: `hbmp` is a valid `HBITMAP` alive during this call; never deleted here.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bmp as *mut BITMAP).cast::<c_void>()),
        )
    };
    if got == 0
        || bmp.bmWidth <= 0
        || bmp.bmHeight <= 0
        || bmp.bmWidth > max_dim
        || bmp.bmHeight > max_dim
    {
        return None;
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight as u32;
    // SAFETY: Temporary memory DC deleted immediately before returning.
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
    // SAFETY: `bgra` matches top-down 32-bit BGRA dimensions.
    let lines = unsafe {
        GetDIBits(
            hdc,
            hbmp,
            0,
            height,
            Some(bgra.as_mut_ptr().cast::<c_void>()),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    // SAFETY: Frees temporary memory DC.
    let _ = unsafe { DeleteDC(hdc) };
    if lines == 0 {
        return None;
    }

    if opaque_if_no_alpha {
        normalize_opaque_alpha(&mut bgra);
    } else {
        normalize_menu_alpha(&mut bgra);
    }
    Some(IconPixels {
        width,
        height,
        bgra,
    })
}

/// Render an `HBMMENU_CALLBACK` (`-1`) menu icon offscreen via `IContextMenu2::HandleMenuMsg(WM_DRAWITEM)`
/// into a 16x16 32-bit DIB section for third-party Shell extensions that draw icons on demand.
#[cfg(windows)]
pub(crate) fn render_callback_menu_icon(
    hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    cm2: Option<&windows::Win32::UI::Shell::IContextMenu2>,
    item_id: u32,
    item_data: usize,
) -> Option<IconPixels> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, HGDIOBJ, SelectObject,
    };
    use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODA_DRAWENTIRE, ODT_MENU};
    use windows::Win32::UI::WindowsAndMessaging::WM_DRAWITEM;

    let cm = cm2?;
    const SIZE: i32 = 16;

    // SAFETY: Temporary memory DC deleted before returning.
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return None;
    }

    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    // SAFETY: Creates an owned top-down 32-bit 16x16 DIB section backed by `bits_ptr`.
    let dib = unsafe { CreateDIBSection(Some(hdc), &bi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) };
    let Ok(dib) = dib else {
        // SAFETY: Free memory DC on error.
        let _ = unsafe { DeleteDC(hdc) };
        return None;
    };
    if bits_ptr.is_null() {
        // SAFETY: Clean up handles when pointer is unexpectedly null.
        let _ = unsafe { DeleteObject(HGDIOBJ(dib.0)) };
        // SAFETY: Free memory DC.
        let _ = unsafe { DeleteDC(hdc) };
        return None;
    }

    // SAFETY: Select owned DIB into our private memory DC and restore original object before delete.
    let prev = unsafe { SelectObject(hdc, HGDIOBJ(dib.0)) };
    let byte_len = (SIZE * SIZE * 4) as usize;
    // SAFETY: `bits_ptr` points to `16 * 16 * 4` writable bytes for the lifetime of `dib`.
    unsafe { std::ptr::write_bytes(bits_ptr.cast::<u8>(), 0, byte_len) };

    let draw_item = DRAWITEMSTRUCT {
        CtlType: ODT_MENU,
        CtlID: 0,
        itemID: item_id,
        itemAction: ODA_DRAWENTIRE,
        itemState: Default::default(),
        hwndItem: HWND(hmenu.0),
        hDC: hdc,
        rcItem: RECT {
            left: 0,
            top: 0,
            right: SIZE,
            bottom: SIZE,
        },
        itemData: item_data,
    };

    // SAFETY: `draw_item` stays valid across `HandleMenuMsg(WM_DRAWITEM)`.
    let draw_ok = unsafe {
        cm.HandleMenuMsg(
            WM_DRAWITEM,
            WPARAM(0),
            LPARAM((&draw_item as *const DRAWITEMSTRUCT) as isize),
        )
        .is_ok()
    };

    let mut bgra = vec![0u8; byte_len];
    // SAFETY: Flush pending GDI batch before reading DIB memory, then always restore & free GDI handles.
    unsafe {
        let _ = GdiFlush();
        if draw_ok {
            std::ptr::copy_nonoverlapping(bits_ptr.cast::<u8>(), bgra.as_mut_ptr(), byte_len);
        }
        let _ = SelectObject(hdc, prev);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(hdc);
    }

    if !draw_ok || bgra.iter().all(|&b| b == 0) {
        return None;
    }
    normalize_menu_alpha(&mut bgra);
    Some(IconPixels {
        width: SIZE as u32,
        height: SIZE as u32,
        bgra,
    })
}

fn normalize_opaque_alpha(bgra: &mut [u8]) {
    let any_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !any_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
}

fn normalize_menu_alpha(bgra: &mut [u8]) {
    let any_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !any_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                px[3] = 255;
            }
        }
    }
}
