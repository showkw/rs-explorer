use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use rs_explorer_core::preview::{
    CodeSpan, CodeTokenKind, ExifMetadata, MediaMetadata, detect_code_language,
    highlight_code_lines, parse_media_metadata, read_jpeg_exif,
};
use rs_explorer_shell::{IconPixels, ShellGuardClient};

const MAX_PREVIEW_BYTES: u64 = 64 * 1024;
const MAX_IMAGE_HDR_BYTES: u64 = 64 * 1024;

static SHELLGUARD_CLIENT: OnceLock<Mutex<Option<ShellGuardClient>>> = OnceLock::new();

fn shellguard_slot() -> &'static Mutex<Option<ShellGuardClient>> {
    SHELLGUARD_CLIENT.get_or_init(|| Mutex::new(None))
}

/// Gracefully terminate the isolated `--shellguard` thumbnail worker on application exit.
pub(crate) fn shutdown_shellguard() {
    if let Some(slot) = SHELLGUARD_CLIENT.get()
        && let Ok(mut guard) = slot.lock()
        && let Some(mut client) = guard.take()
    {
        client.shutdown();
    }
}

/// Extract a Windows Shell thumbnail inside the crash-isolated `--shellguard` child process.
/// Never falls back to executing a crashed/timed-out third-party codec inside the main UI process
/// (in-process extraction runs ONLY when the caller explicitly sets `RS_EXPLORER_NO_SHELLGUARD=1`).
fn extract_thumbnail_isolated(path: &Path, size_px: i32) -> Option<IconPixels> {
    if std::env::var("RS_EXPLORER_NO_SHELLGUARD").as_deref() == Ok("1") {
        return rs_explorer_shell::extract_file_thumbnail(path, size_px);
    }
    let mut guard = shellguard_slot().lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        match ShellGuardClient::new() {
            Ok(client) => *guard = Some(client),
            Err(err) => {
                log::warn!("shellguard init failed for {}: {err}", path.display());
                return None;
            }
        }
    }
    let client = guard.as_mut()?;
    match client.extract_thumbnail(path, size_px) {
        Ok(opt) => opt,
        Err(err) => {
            log::warn!(
                "shellguard thumbnail suppressed (isolation preserved) for {}: {err}",
                path.display()
            );
            None
        }
    }
}

pub(crate) enum PreviewPayload {
    Image {
        pixels: IconPixels,
        source_dimensions: Option<(u32, u32)>,
        exif: Option<ExifMetadata>,
        media_meta: Option<MediaMetadata>,
    },
    Text {
        text: String,
        is_markdown: bool,
        highlighted_lines: Option<Arc<Vec<Vec<CodeSpan>>>>,
    },
    Unsupported {
        media_meta: Option<MediaMetadata>,
    },
}

pub(crate) fn load_preview_payload(path: &Path, text_enabled: bool) -> PreviewPayload {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let is_visual = matches!(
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
            | "psd"
            | "pdf"
            | "mp4"
            | "mkv"
            | "mov"
            | "avi"
            | "wmv"
            | "webm"
            | "m4v"
            | "docx"
            | "xlsx"
            | "pptx"
    );

    if is_visual && let Some(pixels) = extract_thumbnail_isolated(path, 1024) {
        let media_meta = parse_media_metadata(path);
        let source_dimensions =
            read_image_dimensions(path).or_else(|| media_meta.as_ref().and_then(|m| m.dimensions));
        let exif = read_jpeg_exif(path);
        return PreviewPayload::Image {
            pixels,
            source_dimensions,
            exif,
            media_meta,
        };
    }
    if text_enabled && let Some(text) = read_text_preview(path) {
        let is_markdown = matches!(ext.as_str(), "md" | "markdown" | "mdx");
        let highlighted_lines = if is_markdown {
            None
        } else {
            let lang = detect_code_language(&ext);
            let mut lines = highlight_code_lines(lang, &text, 200);
            for line in &mut lines {
                if line.len() > 64 {
                    let rest: String = line.drain(63..).map(|sp| sp.text).collect();
                    line.push(CodeSpan {
                        kind: CodeTokenKind::Plain,
                        text: rest,
                    });
                }
            }
            Some(Arc::new(lines))
        };
        return PreviewPayload::Text {
            text,
            is_markdown,
            highlighted_lines,
        };
    }
    let media_meta = parse_media_metadata(path);
    if !is_visual && let Some(pixels) = extract_thumbnail_isolated(path, 1024) {
        let source_dimensions =
            read_image_dimensions(path).or_else(|| media_meta.as_ref().and_then(|m| m.dimensions));
        let exif = read_jpeg_exif(path);
        return PreviewPayload::Image {
            pixels,
            source_dimensions,
            exif,
            media_meta,
        };
    }
    PreviewPayload::Unsupported { media_meta }
}

/// Zero-dependency header-only pixel dimension reader for PNG, GIF, BMP, WebP, and JPEG.
pub(crate) fn read_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(4096);
    file.take(MAX_IMAGE_HDR_BYTES).read_to_end(&mut buf).ok()?;
    parse_image_dimensions(&buf)
}

pub(crate) fn parse_image_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    // PNG: 8-byte signature + IHDR chunk (width at 16..20, height at 20..24, big-endian)
    if b.len() >= 24 && &b[0..8] == b"\x89PNG\r\n\x1a\n" && &b[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
        let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
        return (w > 0 && h > 0).then_some((w, h));
    }
    // GIF87a / GIF89a: little-endian u16 width/height at 6..10
    if b.len() >= 10 && (&b[0..6] == b"GIF87a" || &b[0..6] == b"GIF89a") {
        let w = u32::from(u16::from_le_bytes([b[6], b[7]]));
        let h = u32::from(u16::from_le_bytes([b[8], b[9]]));
        return (w > 0 && h > 0).then_some((w, h));
    }
    // BMP: inspect DIB header length at 14..18 (`BITMAPCOREHEADER` = 12 uses u16; >= 40 uses i32)
    if b.len() >= 22 && &b[0..2] == b"BM" {
        let dib_size = u32::from_le_bytes([b[14], b[15], b[16], b[17]]);
        if dib_size == 12 {
            let w = u32::from(u16::from_le_bytes([b[18], b[19]]));
            let h = u32::from(u16::from_le_bytes([b[20], b[21]]));
            return (w > 0 && h > 0).then_some((w, h));
        }
        if dib_size >= 40 && b.len() >= 26 {
            let w = i32::from_le_bytes([b[18], b[19], b[20], b[21]]).unsigned_abs();
            let h = i32::from_le_bytes([b[22], b[23], b[24], b[25]]).unsigned_abs();
            return (w > 0 && h > 0).then_some((w, h));
        }
        return None;
    }
    // WebP: RIFF....WEBP + VP8X / VP8L / VP8
    if b.len() >= 30 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        if &b[12..16] == b"VP8X" {
            let w = 1 + u32::from_le_bytes([b[24], b[25], b[26], 0]);
            let h = 1 + u32::from_le_bytes([b[27], b[28], b[29], 0]);
            return Some((w, h));
        }
        if &b[12..16] == b"VP8L" && b[20] == 0x2F {
            let bits = u32::from_le_bytes([b[21], b[22], b[23], b[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            return Some((w, h));
        }
        if &b[12..16] == b"VP8 " && b[23..26] == [0x9D, 0x01, 0x2A] {
            let w = u32::from(u16::from_le_bytes([b[26], b[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([b[28], b[29]]) & 0x3FFF);
            return (w > 0 && h > 0).then_some((w, h));
        }
    }
    // JPEG: scan SOF0..SOF3 / SOF5..SOF7 / SOF9..SOF11 / SOF13..SOF15 segments
    if b.len() >= 4 && b[0] == 0xFF && b[1] == 0xD8 {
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
            if matches!(
                marker,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
            ) && seg_len >= 7
            {
                let h = u32::from(u16::from_be_bytes([b[i + 3], b[i + 4]]));
                let w = u32::from(u16::from_be_bytes([b[i + 5], b[i + 6]]));
                return (w > 0 && h > 0).then_some((w, h));
            }
            i += seg_len;
        }
    }
    None
}

fn read_text_preview(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(meta.len().min(MAX_PREVIEW_BYTES) as usize);
    file.take(MAX_PREVIEW_BYTES).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8(buf).ok()?;
    let preview: String = text.lines().take(240).collect::<Vec<_>>().join("\n");
    Some(preview)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_png_bmp_gif_and_jpeg_headers_zero_copy() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&1920u32.to_be_bytes());
        png[20..24].copy_from_slice(&1080u32.to_be_bytes());
        assert_eq!(parse_image_dimensions(&png), Some((1920, 1080)));

        let gif = b"GIF89a\x40\x01\xF0\x00";
        assert_eq!(parse_image_dimensions(gif), Some((320, 240)));

        let jpeg: &[u8] = &[
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x04, 0x38, 0x07, 0x80, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0,
        ];
        assert_eq!(parse_image_dimensions(jpeg), Some((1920, 1080)));

        // BITMAPCOREHEADER (12-byte DIB header with u16 width & height)
        let mut core_bmp = vec![0u8; 26];
        core_bmp[0..2].copy_from_slice(b"BM");
        core_bmp[14..18].copy_from_slice(&12u32.to_le_bytes());
        core_bmp[18..20].copy_from_slice(&16u16.to_le_bytes());
        core_bmp[20..22].copy_from_slice(&16u16.to_le_bytes());
        core_bmp[22..24].copy_from_slice(&1u16.to_le_bytes());
        core_bmp[24..26].copy_from_slice(&24u16.to_le_bytes());
        assert_eq!(parse_image_dimensions(&core_bmp), Some((16, 16)));
    }
}
