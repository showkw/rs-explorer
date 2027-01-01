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

/// Add a 1px fully transparent safety perimeter around an icon so GPU texture-atlas bilinear
/// upscaling (e.g. ExtraLargeIcons at 150% DPI) NEVER wraps bottom-row drop shadows onto row 0.
pub(crate) fn pad_transparent_border(src: IconPixels) -> IconPixels {
    let nw = src.width + 2;
    let nh = src.height + 2;
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    let row_bytes = (src.width * 4) as usize;
    for y in 0..src.height as usize {
        let src_off = y * row_bytes;
        let dst_off = ((y + 1) * nw as usize + 1) * 4;
        dst[dst_off..dst_off + row_bytes].copy_from_slice(&src.bgra[src_off..src_off + row_bytes]);
    }
    IconPixels {
        width: nw,
        height: nh,
        bgra: dst,
    }
}

/// Detect the classic Windows `SHIL_JUMBO` (256x256) fallback quirk where legacy apps only have a
/// 32x32 or 48x48 icon placed in the top-left corner of a mostly transparent 256x256 canvas.
pub(crate) fn is_jumbo_top_left_only(src: &IconPixels) -> bool {
    if src.width < 128 || src.height < 128 {
        return false;
    }
    let probe_limit = 64u32.min(src.width / 2);
    for y in 0..src.height {
        for x in 0..src.width {
            if x < probe_limit && y < probe_limit {
                continue;
            }
            let off = ((y * src.width + x) * 4) as usize;
            if src.bgra[off + 3] > 8 {
                return false;
            }
        }
    }
    true
}

/// High-quality 2x2 alpha-weighted box downsample (256x256 -> 128x128) cutting icon VRAM by 4x.
pub(crate) fn downsample_2x2(src: IconPixels) -> IconPixels {
    if src.width < 128 || src.height < 128 {
        return src;
    }
    let nw = src.width / 2;
    let nh = src.height / 2;
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    let sw = src.width as usize;
    for y in 0..nh as usize {
        for x in 0..nw as usize {
            let coords = [
                (2 * y * sw + 2 * x) * 4,
                (2 * y * sw + 2 * x + 1) * 4,
                ((2 * y + 1) * sw + 2 * x) * 4,
                ((2 * y + 1) * sw + 2 * x + 1) * 4,
            ];
            let (mut b, mut g, mut r, mut a_sum) = (0u32, 0u32, 0u32, 0u32);
            for off in coords {
                let a = u32::from(src.bgra[off + 3]);
                b += u32::from(src.bgra[off]) * a;
                g += u32::from(src.bgra[off + 1]) * a;
                r += u32::from(src.bgra[off + 2]) * a;
                a_sum += a;
            }
            let out = (y * nw as usize + x) * 4;
            let avg_a = (a_sum + 2) / 4;
            if let Some(nz) = std::num::NonZeroU32::new(a_sum) {
                let half = a_sum / 2;
                dst[out] = ((b + half) / nz).min(255) as u8;
                dst[out + 1] = ((g + half) / nz).min(255) as u8;
                dst[out + 2] = ((r + half) / nz).min(255) as u8;
                dst[out + 3] = avg_a.min(255) as u8;
            }
        }
    }
    IconPixels {
        width: nw,
        height: nh,
        bgra: dst,
    }
}
