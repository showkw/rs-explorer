use std::fs::File;
use std::io::Read;
use std::path::Path;

pub use super::media_mp3::parse_mp3_meta;
use super::media_mp3::read_mp3_meta_bounded;
pub use super::media_mp4::parse_mp4_meta;
use super::media_mp4::read_mp4_meta_bounded;

/// Strict maximum total bytes read from disk for any media file metadata probe (256 KiB).
pub const MAX_MEDIA_META_IO_BYTES: usize = 256 * 1024;
const MAX_FLAC_COMMENTS: u32 = 1024;

/// Zero-dependency audio, video, and image metadata extracted strictly from bounded file headers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaMetadata {
    pub dimensions: Option<(u32, u32)>,
    pub duration_secs: Option<u64>,
    pub bitrate_kbps: Option<u32>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl MediaMetadata {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.dimensions.is_none()
            && self.duration_secs.is_none()
            && self.bitrate_kbps.is_none()
            && self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
    }
}

/// Format a duration in seconds as `MM:SS` (e.g. `03:45`) or `H:MM:SS` (e.g. `1:02:10`).
#[must_use]
pub fn format_duration(secs: u64) -> String {
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
    }
}

/// Extract audio, video, or image metadata from `path` using strictly bounded header I/O
/// (<= 256 KiB total read regardless of multi-GB media file size).
#[must_use]
pub fn parse_media_metadata(path: &Path) -> Option<MediaMetadata> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let file_size = meta.len();

    let parsed = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "jpe" | "gif" | "bmp" | "webp" => {
            let buf = read_prefix(&mut file, MAX_MEDIA_META_IO_BYTES)?;
            let dims = parse_image_dimensions(&buf)?;
            MediaMetadata {
                dimensions: Some(dims),
                ..MediaMetadata::default()
            }
        }
        "wav" | "wave" => {
            let buf = read_prefix(&mut file, MAX_MEDIA_META_IO_BYTES)?;
            parse_wav_meta(&buf)?
        }
        "flac" => {
            let buf = read_prefix(&mut file, MAX_MEDIA_META_IO_BYTES)?;
            let mut m = parse_flac_meta(&buf)?;
            if m.bitrate_kbps.is_none()
                && let Some(dur) = m.duration_secs
                && dur > 0
            {
                let kbps = file_size.saturating_mul(8) / dur.saturating_mul(1000);
                if kbps > 0 {
                    m.bitrate_kbps = u32::try_from(kbps).ok();
                }
            }
            m
        }
        "mp3" => read_mp3_meta_bounded(&mut file, file_size)?,
        "mp4" | "m4a" | "m4v" | "mov" | "3gp" | "f4v" => {
            let mut m = read_mp4_meta_bounded(&mut file, file_size)?;
            if m.bitrate_kbps.is_none()
                && let Some(dur) = m.duration_secs
                && dur > 0
            {
                let kbps = file_size.saturating_mul(8) / dur.saturating_mul(1000);
                if kbps > 0 {
                    m.bitrate_kbps = u32::try_from(kbps).ok();
                }
            }
            m
        }
        _ => return None,
    };

    (!parsed.is_empty()).then_some(parsed)
}

fn read_prefix(file: &mut File, cap: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(cap.min(16 * 1024));
    file.take(cap as u64).read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Parse RIFF/WAVE `fmt ` and `data` chunks (plus optional `LIST`/`INFO` tags) to compute
/// duration and bitrate without requiring the full audio payload in memory.
#[must_use]
pub fn parse_wav_meta(data: &[u8]) -> Option<MediaMetadata> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }

    let mut pos = 12usize;
    let mut byte_rate: Option<u32> = None;
    let mut data_bytes: Option<u64> = None;
    let mut meta = MediaMetadata::default();
    let mut chunks = 0usize;

    while pos + 8 <= data.len() && chunks < 256 {
        chunks += 1;
        let id = &data[pos..pos + 4];
        let chunk_size =
            u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]);
        let payload_start = pos + 8;
        let chunk_usize = chunk_size as usize;

        if id == b"fmt " && payload_start + 16 <= data.len() && chunk_usize >= 16 {
            let channels = u16::from_le_bytes([data[payload_start + 2], data[payload_start + 3]]);
            let sample_rate = u32::from_le_bytes([
                data[payload_start + 4],
                data[payload_start + 5],
                data[payload_start + 6],
                data[payload_start + 7],
            ]);
            let hdr_byte_rate = u32::from_le_bytes([
                data[payload_start + 8],
                data[payload_start + 9],
                data[payload_start + 10],
                data[payload_start + 11],
            ]);
            let bits_per_sample =
                u16::from_le_bytes([data[payload_start + 14], data[payload_start + 15]]);
            let computed = u64::from(sample_rate)
                .saturating_mul(u64::from(channels))
                .saturating_mul(u64::from(bits_per_sample / 8));
            let effective = if hdr_byte_rate > 0 {
                hdr_byte_rate
            } else {
                u32::try_from(computed).unwrap_or(0)
            };
            if effective > 0 {
                byte_rate = Some(effective);
            }
        } else if id == b"data" {
            data_bytes = Some(u64::from(chunk_size));
        } else if id == b"LIST"
            && chunk_usize >= 4
            && let Some(end) = payload_start.checked_add(chunk_usize)
            && end <= data.len()
            && &data[payload_start..payload_start + 4] == b"INFO"
        {
            parse_riff_info(&data[payload_start + 4..end], &mut meta);
        }

        let padded = chunk_usize.checked_add(chunk_usize & 1);
        let Some(next) = padded.and_then(|p| payload_start.checked_add(p)) else {
            break;
        };
        if next > data.len() {
            break;
        }
        pos = next;
    }

    if let Some(br) = byte_rate {
        let kbps = (u64::from(br).saturating_mul(8)) / 1000;
        if kbps > 0 {
            meta.bitrate_kbps = u32::try_from(kbps).ok();
        }
        if let Some(ds) = data_bytes {
            meta.duration_secs = Some(ds / u64::from(br));
        }
    }

    (!meta.is_empty()).then_some(meta)
}

fn parse_riff_info(info: &[u8], meta: &mut MediaMetadata) {
    let mut pos = 0usize;
    let mut count = 0usize;
    while pos + 8 <= info.len() && count < 64 {
        count += 1;
        let id = &info[pos..pos + 4];
        let sz = u32::from_le_bytes([info[pos + 4], info[pos + 5], info[pos + 6], info[pos + 7]])
            as usize;
        let start = pos + 8;
        let Some(end) = start.checked_add(sz) else {
            break;
        };
        if end > info.len() {
            break;
        }
        let val = clean_text(&String::from_utf8_lossy(&info[start..end]));
        if let Some(v) = val {
            match id {
                b"INAM" if meta.title.is_none() => meta.title = Some(v),
                b"IART" if meta.artist.is_none() => meta.artist = Some(v),
                b"IPRD" if meta.album.is_none() => meta.album = Some(v),
                _ => {}
            }
        }
        let Some(next) = start.checked_add(sz.saturating_add(sz & 1)) else {
            break;
        };
        pos = next;
    }
}

/// Parse FLAC `STREAMINFO` (sample rate, total samples -> duration) and `VORBIS_COMMENT`
/// (`TITLE`, `ARTIST`, `ALBUM`) metadata blocks safely from a bounded header buffer.
#[must_use]
pub fn parse_flac_meta(data: &[u8]) -> Option<MediaMetadata> {
    if data.len() < 8 || &data[0..4] != b"fLaC" {
        return None;
    }

    let mut pos = 4usize;
    let mut meta = MediaMetadata::default();
    let mut blocks = 0usize;

    while pos + 4 <= data.len() && blocks < 128 {
        blocks += 1;
        let hdr0 = data[pos];
        let is_last = (hdr0 & 0x80) != 0;
        let block_type = hdr0 & 0x7F;
        let block_len =
            u32::from_be_bytes([0, data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let payload_start = pos + 4;
        let Some(payload_end) = payload_start.checked_add(block_len) else {
            break;
        };
        if payload_end > data.len() {
            break;
        }
        let payload = &data[payload_start..payload_end];

        match block_type {
            0 if payload.len() >= 34 => {
                // Bytes 10..18: 20-bit sample rate | 3-bit (ch-1) | 5-bit (bps-1) | 36-bit total samples
                let packed = u64::from_be_bytes([
                    payload[10],
                    payload[11],
                    payload[12],
                    payload[13],
                    payload[14],
                    payload[15],
                    payload[16],
                    payload[17],
                ]);
                let sample_rate = (packed >> 44) & 0xF_FFFF;
                let total_samples = packed & 0xF_FFFF_FFFF;
                if sample_rate > 0 && total_samples > 0 {
                    meta.duration_secs = Some(total_samples / sample_rate);
                }
            }
            4 => parse_vorbis_comments(payload, &mut meta),
            127 => break, // invalid block type per FLAC spec
            _ => {}
        }

        pos = payload_end;
        if is_last {
            break;
        }
    }

    (!meta.is_empty()).then_some(meta)
}

fn parse_vorbis_comments(buf: &[u8], meta: &mut MediaMetadata) {
    if buf.len() < 8 {
        return;
    }
    let vendor_len = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let Some(list_off) = 4usize.checked_add(vendor_len) else {
        return;
    };
    if list_off + 4 > buf.len() {
        return;
    }
    let count = u32::from_le_bytes([
        buf[list_off],
        buf[list_off + 1],
        buf[list_off + 2],
        buf[list_off + 3],
    ])
    .min(MAX_FLAC_COMMENTS);
    let mut pos = list_off + 4;
    for _ in 0..count {
        if pos + 4 > buf.len() {
            break;
        }
        let len = u32::from_le_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        pos += 4;
        let Some(end) = pos.checked_add(len) else {
            break;
        };
        if end > buf.len() {
            break;
        }
        if let Ok(entry) = std::str::from_utf8(&buf[pos..end])
            && let Some((key, val)) = entry.split_once('=')
            && let Some(clean) = clean_text(val)
        {
            if key.eq_ignore_ascii_case("TITLE") && meta.title.is_none() {
                meta.title = Some(clean);
            } else if key.eq_ignore_ascii_case("ARTIST") && meta.artist.is_none() {
                meta.artist = Some(clean);
            } else if key.eq_ignore_ascii_case("ALBUM") && meta.album.is_none() {
                meta.album = Some(clean);
            }
        }
        pos = end;
    }
}

/// Extract pixel dimensions `(width, height)` for PNG, JPEG, GIF, BMP, or WebP from raw header bytes.
#[must_use]
pub fn parse_image_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    // PNG: 8-byte signature + 4-byte length + "IHDR" + 4B width + 4B height
    if data.len() >= 24 && &data[0..8] == b"\x89PNG\r\n\x1a\n" && &data[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        return valid_dims(w, h);
    }

    // GIF87a / GIF89a
    if data.len() >= 10 && (&data[0..6] == b"GIF87a" || &data[0..6] == b"GIF89a") {
        let w = u32::from(u16::from_le_bytes([data[6], data[7]]));
        let h = u32::from(u16::from_le_bytes([data[8], data[9]]));
        return valid_dims(w, h);
    }

    // BMP (BITMAPCOREHEADER 12B or BITMAPINFOHEADER >= 40B; negative height = top-down)
    if data.len() >= 22 && &data[0..2] == b"BM" {
        let dib_size = u32::from_le_bytes([data[14], data[15], data[16], data[17]]);
        if dib_size == 12 {
            let w = u32::from(u16::from_le_bytes([data[18], data[19]]));
            let h = u32::from(u16::from_le_bytes([data[20], data[21]]));
            return valid_dims(w, h);
        }
        if dib_size >= 40 && data.len() >= 26 {
            let w_raw = i32::from_le_bytes([data[18], data[19], data[20], data[21]]);
            let h_raw = i32::from_le_bytes([data[22], data[23], data[24], data[25]]);
            if w_raw <= 0 || h_raw == 0 || h_raw == i32::MIN {
                return None;
            }
            return valid_dims(w_raw as u32, h_raw.unsigned_abs());
        }
        return None;
    }

    // WebP (RIFF....WEBP: VP8 / VP8L / VP8X)
    if data.len() >= 25 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return parse_webp_dimensions(data);
    }

    // JPEG (SOI FF D8 -> scan markers for SOF0..SOF15)
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        return parse_jpeg_dimensions(data);
    }

    None
}

fn parse_webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    match &data[12..16] {
        b"VP8 " if data.len() >= 30 && data[23..26] == [0x9D, 0x01, 0x2A] => {
            let w = u32::from(u16::from_le_bytes([data[26], data[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([data[28], data[29]]) & 0x3FFF);
            valid_dims(w, h)
        }
        b"VP8L" if data.len() >= 25 && data[20] == 0x2F => {
            let bits = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            valid_dims(w, h)
        }
        b"VP8X" if data.len() >= 30 => {
            let w = u32::from_le_bytes([data[24], data[25], data[26], 0]) + 1;
            let h = u32::from_le_bytes([data[27], data[28], data[29], 0]) + 1;
            valid_dims(w, h)
        }
        _ => None,
    }
}

fn parse_jpeg_dimensions(b: &[u8]) -> Option<(u32, u32)> {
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
            return valid_dims(w, h);
        }
        i += seg_len;
    }
    None
}

#[inline]
pub(crate) fn valid_dims(w: u32, h: u32) -> Option<(u32, u32)> {
    (w > 0 && h > 0).then_some((w, h))
}

pub(crate) fn clean_text(raw: &str) -> Option<String> {
    let trimmed = raw.split('\0').next().unwrap_or("").trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
#[path = "media_meta_tests.rs"]
mod tests;
