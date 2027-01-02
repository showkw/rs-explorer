use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_EXIF_SCAN_BYTES: u64 = 128 * 1024;
const MAX_IFD_ENTRIES: usize = 128;

/// Zero-dependency camera & capture EXIF metadata parsed safely from JPEG APP1 segments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifMetadata {
    pub camera: Option<String>,
    pub date_taken: Option<String>,
    pub exposure: Option<String>,
    pub focal_length: Option<String>,
    pub orientation: Option<u16>,
}

impl ExifMetadata {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.camera.is_none()
            && self.date_taken.is_none()
            && self.exposure.is_none()
            && self.focal_length.is_none()
    }
}

/// Read up to 128 KiB from a JPEG file off the UI thread and parse camera EXIF metadata.
#[must_use]
pub fn read_jpeg_exif(path: &Path) -> Option<ExifMetadata> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "jpe") {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(8192);
    file.take(MAX_EXIF_SCAN_BYTES).read_to_end(&mut buf).ok()?;
    parse_jpeg_exif(&buf)
}

/// Pure, bounds-checked JPEG APP1 Exif/TIFF parser (supports both Intel `II` & Motorola `MM`).
#[must_use]
pub fn parse_jpeg_exif(b: &[u8]) -> Option<ExifMetadata> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 4 <= b.len() {
        while i < b.len() && b[i] != 0xFF {
            i += 1;
        }
        while i < b.len() && b[i] == 0xFF {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let marker = b[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            continue;
        }
        if i + 2 > b.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([b[i], b[i + 1]]));
        if seg_len < 2 || i + seg_len > b.len() {
            break;
        }
        let payload = &b[i + 2..i + seg_len];
        if marker == 0xE1
            && payload.len() >= 14
            && &payload[..6] == b"Exif\0\0"
            && let Some(meta) = parse_tiff_exif(&payload[6..])
        {
            return Some(meta);
        }
        i += seg_len;
    }
    None
}

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u16(self, b: &[u8], off: usize) -> Option<u16> {
        let s = b.get(off..off.checked_add(2)?)?;
        Some(match self {
            Self::Little => u16::from_le_bytes([s[0], s[1]]),
            Self::Big => u16::from_be_bytes([s[0], s[1]]),
        })
    }

    fn u32(self, b: &[u8], off: usize) -> Option<u32> {
        let s = b.get(off..off.checked_add(4)?)?;
        Some(match self {
            Self::Little => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            Self::Big => u32::from_be_bytes([s[0], s[1], s[2], s[3]]),
        })
    }
}

fn parse_tiff_exif(tiff: &[u8]) -> Option<ExifMetadata> {
    if tiff.len() < 8 {
        return None;
    }
    let endian = match &tiff[0..2] {
        b"II" => Endian::Little,
        b"MM" => Endian::Big,
        _ => return None,
    };
    if endian.u16(tiff, 2)? != 42 {
        return None;
    }
    let ifd0_off = usize::try_from(endian.u32(tiff, 4)?).ok()?;

    let mut make: Option<String> = None;
    let mut model: Option<String> = None;
    let mut date_ifd0: Option<String> = None;
    let mut date_orig: Option<String> = None;
    let mut orientation: Option<u16> = None;
    let mut exif_ifd_off: Option<usize> = None;
    let mut exposure_time: Option<(u32, u32)> = None;
    let mut f_number: Option<(u32, u32)> = None;
    let mut iso_speed: Option<u16> = None;
    let mut focal: Option<(u32, u32)> = None;

    scan_ifd(
        tiff,
        endian,
        ifd0_off,
        |tag, ty, count, val_off| match tag {
            0x010F => make = read_ascii(tiff, ty, count, val_off),
            0x0110 => model = read_ascii(tiff, ty, count, val_off),
            0x0112 if ty == 3 && count >= 1 => orientation = endian.u16(tiff, val_off),
            0x0132 => date_ifd0 = read_ascii(tiff, ty, count, val_off),
            0x8769 if ty == 4 && count == 1 => {
                exif_ifd_off = endian
                    .u32(tiff, val_off)
                    .and_then(|v| usize::try_from(v).ok());
            }
            _ => {}
        },
    );

    if let Some(sub_off) = exif_ifd_off
        && sub_off != ifd0_off
    {
        scan_ifd(tiff, endian, sub_off, |tag, ty, count, val_off| match tag {
            0x829A => exposure_time = read_rational(tiff, endian, ty, count, val_off),
            0x829D => f_number = read_rational(tiff, endian, ty, count, val_off),
            0x8827 if ty == 3 && count >= 1 => iso_speed = endian.u16(tiff, val_off),
            0x9003 => date_orig = read_ascii(tiff, ty, count, val_off),
            0x920A => focal = read_rational(tiff, endian, ty, count, val_off),
            _ => {}
        });
    }

    let camera = combine_camera(make, model);
    let date_taken = date_orig.or(date_ifd0);
    let exposure = format_exposure(exposure_time, f_number, iso_speed);
    let focal_length = focal.and_then(|(num, den)| {
        if den == 0 || num == 0 {
            return None;
        }
        let mm = f64::from(num) / f64::from(den);
        if (mm - mm.round()).abs() < 0.05 {
            Some(format!("{} mm", mm.round() as u32))
        } else {
            Some(format!("{mm:.1} mm"))
        }
    });

    let meta = ExifMetadata {
        camera,
        date_taken,
        exposure,
        focal_length,
        orientation,
    };
    (!meta.is_empty()).then_some(meta)
}

fn scan_ifd(
    tiff: &[u8],
    endian: Endian,
    ifd_off: usize,
    mut on_entry: impl FnMut(u16, u16, usize, usize),
) {
    let Some(count) = endian.u16(tiff, ifd_off) else {
        return;
    };
    let entries = usize::from(count).min(MAX_IFD_ENTRIES);
    for idx in 0..entries {
        let Some(entry_off) = ifd_off.checked_add(2).and_then(|o| o.checked_add(idx * 12)) else {
            break;
        };
        if entry_off + 12 > tiff.len() {
            break;
        }
        let Some(tag) = endian.u16(tiff, entry_off) else {
            break;
        };
        let Some(ty) = endian.u16(tiff, entry_off + 2) else {
            break;
        };
        let Some(cnt_u32) = endian.u32(tiff, entry_off + 4) else {
            break;
        };
        let cnt = cnt_u32 as usize;
        let elem_size = match ty {
            1 | 2 | 6 | 7 => 1usize,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => continue,
        };
        let Some(total_bytes) = cnt.checked_mul(elem_size) else {
            continue;
        };
        let val_off = if total_bytes <= 4 {
            entry_off + 8
        } else {
            match endian
                .u32(tiff, entry_off + 8)
                .and_then(|v| usize::try_from(v).ok())
            {
                Some(off) => off,
                None => continue,
            }
        };
        on_entry(tag, ty, cnt, val_off);
    }
}

fn read_ascii(tiff: &[u8], ty: u16, count: usize, off: usize) -> Option<String> {
    if ty != 2 || count == 0 || count > 256 {
        return None;
    }
    let slice = tiff.get(off..off.checked_add(count)?)?;
    let trimmed = slice.split(|&c| c == 0).next().unwrap_or_default();
    let text = String::from_utf8_lossy(trimmed).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn read_rational(
    tiff: &[u8],
    endian: Endian,
    ty: u16,
    count: usize,
    off: usize,
) -> Option<(u32, u32)> {
    if ty != 5 || count < 1 {
        return None;
    }
    let num = endian.u32(tiff, off)?;
    let den = endian.u32(tiff, off.checked_add(4)?)?;
    (den != 0).then_some((num, den))
}

fn combine_camera(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(mk), Some(md)) => {
            if md
                .to_ascii_lowercase()
                .starts_with(&mk.to_ascii_lowercase())
            {
                Some(md)
            } else {
                Some(format!("{mk} {md}"))
            }
        }
        (None, Some(md)) => Some(md),
        (Some(mk), None) => Some(mk),
        (None, None) => None,
    }
}

fn format_exposure(
    shutter: Option<(u32, u32)>,
    fnum: Option<(u32, u32)>,
    iso: Option<u16>,
) -> Option<String> {
    let mut parts = Vec::new();
    if let Some((num, den)) = shutter
        && num > 0
        && den > 0
    {
        if num < den && den.is_multiple_of(num) {
            parts.push(format!("1/{} s", den / num));
        } else if num < den {
            let inv = (f64::from(den) / f64::from(num)).round() as u32;
            parts.push(format!("1/{inv} s"));
        } else {
            let secs = f64::from(num) / f64::from(den);
            parts.push(format!("{secs:.1} s"));
        }
    }
    if let Some((num, den)) = fnum
        && num > 0
        && den > 0
    {
        let f = f64::from(num) / f64::from(den);
        parts.push(format!("f/{f:.1}"));
    }
    if let Some(i) = iso
        && i > 0
    {
        parts.push(format!("ISO {i}"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_sample_jpeg_exif(big_endian: bool) -> Vec<u8> {
        let put16 = |buf: &mut Vec<u8>, v: u16| {
            buf.extend_from_slice(&if big_endian {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            });
        };
        let put32 = |buf: &mut Vec<u8>, v: u32| {
            buf.extend_from_slice(&if big_endian {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            });
        };

        // Build TIFF payload: header (8) + IFD0 (2 + 3*12 + 4 = 42, ends at 50) +
        // Make ("Contoso\0" @ 50, len 8) + Model ("Cam X1\0" @ 58, len 7) +
        // ExifIFD @ 66 (2 + 4*12 + 4 = 54, ends at 120) +
        // Exposure (1/250 @ 120) + FNum (18/10 @ 128) + Focal (50/1 @ 136) + DateTime @ 144
        let mut tiff = Vec::new();
        tiff.extend_from_slice(if big_endian { b"MM" } else { b"II" });
        put16(&mut tiff, 42);
        put32(&mut tiff, 8);

        // IFD0: 3 entries
        put16(&mut tiff, 3);
        // Make (0x010F, ASCII=2, len=8, off=50)
        put16(&mut tiff, 0x010F);
        put16(&mut tiff, 2);
        put32(&mut tiff, 8);
        put32(&mut tiff, 50);
        // Model (0x0110, ASCII=2, len=7, off=58)
        put16(&mut tiff, 0x0110);
        put16(&mut tiff, 2);
        put32(&mut tiff, 7);
        put32(&mut tiff, 58);
        // ExifIFD (0x8769, LONG=4, count=1, val=66)
        put16(&mut tiff, 0x8769);
        put16(&mut tiff, 4);
        put32(&mut tiff, 1);
        put32(&mut tiff, 66);
        put32(&mut tiff, 0); // next IFD

        assert_eq!(tiff.len(), 50);
        tiff.extend_from_slice(b"Contoso\0");
        assert_eq!(tiff.len(), 58);
        tiff.extend_from_slice(b"Cam X1\0");
        tiff.push(0); // pad to 66
        assert_eq!(tiff.len(), 66);

        // ExifIFD: 4 entries
        put16(&mut tiff, 4);
        // ExposureTime (0x829A, RATIONAL=5, 1, off=120)
        put16(&mut tiff, 0x829A);
        put16(&mut tiff, 5);
        put32(&mut tiff, 1);
        put32(&mut tiff, 120);
        // FNumber (0x829D, RATIONAL=5, 1, off=128)
        put16(&mut tiff, 0x829D);
        put16(&mut tiff, 5);
        put32(&mut tiff, 1);
        put32(&mut tiff, 128);
        // ISO (0x8827, SHORT=3, 1, inline=400)
        put16(&mut tiff, 0x8827);
        put16(&mut tiff, 3);
        put32(&mut tiff, 1);
        put16(&mut tiff, 400);
        put16(&mut tiff, 0);
        // FocalLength (0x920A, RATIONAL=5, 1, off=136)
        put16(&mut tiff, 0x920A);
        put16(&mut tiff, 5);
        put32(&mut tiff, 1);
        put32(&mut tiff, 136);
        put32(&mut tiff, 0);

        assert_eq!(tiff.len(), 120);
        put32(&mut tiff, 1);
        put32(&mut tiff, 250);
        put32(&mut tiff, 18);
        put32(&mut tiff, 10);
        put32(&mut tiff, 50);
        put32(&mut tiff, 1);

        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let seg_len = (2 + 6 + tiff.len()) as u16;
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn parses_little_and_big_endian_jpeg_exif_safely() {
        for be in [false, true] {
            let jpg = build_sample_jpeg_exif(be);
            let meta = parse_jpeg_exif(&jpg).expect("valid exif");
            assert_eq!(meta.camera.as_deref(), Some("Contoso Cam X1"));
            assert_eq!(meta.exposure.as_deref(), Some("1/250 s · f/1.8 · ISO 400"));
            assert_eq!(meta.focal_length.as_deref(), Some("50 mm"));
        }
        // Truncated or non-JPEG input never panics.
        assert_eq!(parse_jpeg_exif(b""), None);
        assert_eq!(parse_jpeg_exif(b"\xFF\xD8\xFF\xE1\x00\x04"), None);
    }
}
