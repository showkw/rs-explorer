use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use super::media_meta::{MAX_MEDIA_META_IO_BYTES, MediaMetadata, clean_text};

const MAX_ID3_FRAMES: usize = 512;

/// Parse MP3 ID3v2.3/v2.4 (`TIT2`, `TPE1`, `TALB`) tags and the first valid MPEG audio frame
/// header (bitrate + duration estimate using `file_size`, falling back to `data.len()` if `0`).
#[must_use]
pub fn parse_mp3_meta(data: &[u8], file_size: u64) -> Option<MediaMetadata> {
    let mut meta = MediaMetadata::default();
    let effective_size = if file_size > 0 {
        file_size
    } else {
        data.len() as u64
    };

    let audio_start = if let Some(tag_len) = parse_id3v2_header(data) {
        let tag_end = (10 + tag_len).min(data.len());
        parse_id3v2_frames(data[3], data[5], &data[10..tag_end], &mut meta);
        10u64.saturating_add(tag_len as u64)
    } else {
        0
    };

    let scan_from = usize::try_from(audio_start)
        .unwrap_or(data.len())
        .min(data.len());
    if let Some(bitrate) = find_first_mpeg_bitrate(&data[scan_from..]) {
        meta.bitrate_kbps = Some(bitrate);
        let audio_bytes = effective_size.saturating_sub(audio_start);
        if audio_bytes > 0 {
            meta.duration_secs = Some(audio_bytes.saturating_mul(8) / (u64::from(bitrate) * 1000));
        }
    }

    (!meta.is_empty()).then_some(meta)
}

/// Bounded on-disk MP3 metadata probe: stays strictly <= 256 KiB total I/O even when an MP3
/// carries a multi-megabyte embedded cover-art APIC frame before the first MPEG audio frame.
pub(crate) fn read_mp3_meta_bounded(file: &mut File, file_size: u64) -> Option<MediaMetadata> {
    let mut head = Vec::with_capacity(16 * 1024);
    let head_cap = MAX_MEDIA_META_IO_BYTES - 8192;
    file.take(head_cap as u64).read_to_end(&mut head).ok()?;

    let mut meta = MediaMetadata::default();
    let audio_start = if let Some(tag_len) = parse_id3v2_header(&head) {
        let tag_end = (10 + tag_len).min(head.len());
        parse_id3v2_frames(head[3], head[5], &head[10..tag_end], &mut meta);
        10u64.saturating_add(tag_len as u64)
    } else {
        0
    };

    let bitrate = if (audio_start as usize) < head.len() {
        find_first_mpeg_bitrate(&head[audio_start as usize..])
    } else if audio_start < file_size {
        file.seek(SeekFrom::Start(audio_start)).ok()?;
        let mut frame_probe = Vec::with_capacity(8192);
        file.take(8192).read_to_end(&mut frame_probe).ok()?;
        find_first_mpeg_bitrate(&frame_probe)
    } else {
        None
    };

    if let Some(kbps) = bitrate {
        meta.bitrate_kbps = Some(kbps);
        let audio_bytes = file_size.saturating_sub(audio_start);
        if audio_bytes > 0 {
            meta.duration_secs = Some(audio_bytes.saturating_mul(8) / (u64::from(kbps) * 1000));
        }
    }

    (!meta.is_empty()).then_some(meta)
}

fn parse_id3v2_header(data: &[u8]) -> Option<usize> {
    if data.len() < 10 || &data[0..3] != b"ID3" {
        return None;
    }
    let major = data[3];
    if major != 3 && major != 4 {
        return None;
    }
    decode_syncsafe_u32(&data[6..10]).map(|v| v as usize)
}

fn parse_id3v2_frames(major: u8, flags: u8, tag: &[u8], meta: &mut MediaMetadata) {
    let mut pos = 0usize;
    if (flags & 0x40) != 0 {
        if tag.len() < 4 {
            return;
        }
        let skip = if major == 4 {
            decode_syncsafe_u32(&tag[0..4]).map(|v| v as usize)
        } else {
            Some(
                4usize
                    .saturating_add(u32::from_be_bytes([tag[0], tag[1], tag[2], tag[3]]) as usize),
            )
        };
        let Some(next) = skip else {
            return;
        };
        if next >= tag.len() {
            return;
        }
        pos = next;
    }

    let mut frames = 0usize;
    while pos + 10 <= tag.len() && frames < MAX_ID3_FRAMES {
        frames += 1;
        let id = &tag[pos..pos + 4];
        if id[0] == 0 {
            break;
        }
        if !id
            .iter()
            .all(|&b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            break;
        }
        let frame_size = if major == 4 {
            let Some(s) = decode_syncsafe_u32(&tag[pos + 4..pos + 8]) else {
                break;
            };
            s as usize
        } else {
            u32::from_be_bytes([tag[pos + 4], tag[pos + 5], tag[pos + 6], tag[pos + 7]]) as usize
        };
        let payload_start = pos + 10;
        let Some(payload_end) = payload_start.checked_add(frame_size) else {
            break;
        };
        if frame_size == 0 || payload_end > tag.len() {
            break;
        }

        if matches!(id, b"TIT2" | b"TPE1" | b"TALB")
            && let Some(val) = decode_id3_text(&tag[payload_start..payload_end])
        {
            match id {
                b"TIT2" if meta.title.is_none() => meta.title = Some(val),
                b"TPE1" if meta.artist.is_none() => meta.artist = Some(val),
                b"TALB" if meta.album.is_none() => meta.album = Some(val),
                _ => {}
            }
        }
        pos = payload_end;
    }
}

fn decode_syncsafe_u32(b: &[u8]) -> Option<u32> {
    if b.len() < 4 || b[..4].iter().any(|&x| (x & 0x80) != 0) {
        return None;
    }
    Some(
        (u32::from(b[0]) << 21)
            | (u32::from(b[1]) << 14)
            | (u32::from(b[2]) << 7)
            | u32::from(b[3]),
    )
}

fn decode_id3_text(payload: &[u8]) -> Option<String> {
    if payload.len() < 2 {
        return None;
    }
    let enc = payload[0];
    let body = &payload[1..];
    let decoded = match enc {
        0 => {
            let bytes = body.split(|&b| b == 0).next().unwrap_or(body);
            bytes.iter().map(|&b| char::from(b)).collect::<String>()
        }
        1 => {
            if body.len() < 2 {
                return None;
            }
            let (is_le, rest) = if body[0] == 0xFF && body[1] == 0xFE {
                (true, &body[2..])
            } else if body[0] == 0xFE && body[1] == 0xFF {
                (false, &body[2..])
            } else {
                (true, body)
            };
            decode_utf16_bytes(rest, is_le)
        }
        2 => decode_utf16_bytes(body, false),
        3 => String::from_utf8_lossy(body).into_owned(),
        _ => return None,
    };
    clean_text(&decoded)
}

pub(crate) fn decode_utf16_bytes(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let u = if little_endian {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        };
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn find_first_mpeg_bitrate(data: &[u8]) -> Option<u32> {
    let limit = data.len().min(64 * 1024);
    let mut fallback: Option<u32> = None;
    let mut i = 0usize;
    while i + 4 <= limit {
        if data[i] == 0xFF
            && (data[i + 1] & 0xE0) == 0xE0
            && let Some((kbps, frame_len)) = parse_mpeg_header(&data[i..i + 4])
        {
            if fallback.is_none() {
                fallback = Some(kbps);
            }
            let next = i + frame_len;
            if next + 2 > data.len() {
                return Some(kbps);
            }
            if data[next] == 0xFF && (data[next + 1] & 0xE0) == 0xE0 {
                return Some(kbps);
            }
        }
        i += 1;
    }
    fallback
}

fn parse_mpeg_header(h: &[u8]) -> Option<(u32, usize)> {
    const V1_L1: [u32; 16] = [
        0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0,
    ];
    const V1_L2: [u32; 16] = [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0,
    ];
    const V1_L3: [u32; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    const V2_L1: [u32; 16] = [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0,
    ];
    const V2_L23: [u32; 16] = [
        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
    ];

    let version = (h[1] >> 3) & 0x03;
    let layer = (h[1] >> 1) & 0x03;
    let br_idx = ((h[2] >> 4) & 0x0F) as usize;
    let sr_idx = ((h[2] >> 2) & 0x03) as usize;
    let padding = u32::from((h[2] >> 1) & 0x01);

    if version == 1 || layer == 0 || br_idx == 0 || br_idx == 15 || sr_idx == 3 {
        return None;
    }

    let kbps = match (version, layer) {
        (3, 3) => V1_L1[br_idx],
        (3, 2) => V1_L2[br_idx],
        (3, 1) => V1_L3[br_idx],
        (_, 3) => V2_L1[br_idx],
        (_, _) => V2_L23[br_idx],
    };
    let sample_rate = match version {
        3 => [44_100u32, 48_000, 32_000][sr_idx],
        2 => [22_050u32, 24_000, 16_000][sr_idx],
        0 => [11_025u32, 12_000, 8_000][sr_idx],
        _ => return None,
    };
    if kbps == 0 || sample_rate == 0 {
        return None;
    }

    let bps = kbps * 1000;
    let frame_len = match layer {
        3 => ((12 * bps / sample_rate) + padding) * 4,
        2 => (144 * bps / sample_rate) + padding,
        1 => ((if version == 3 { 144 } else { 72 }) * bps / sample_rate) + padding,
        _ => return None,
    } as usize;
    (frame_len >= 4).then_some((kbps, frame_len))
}
