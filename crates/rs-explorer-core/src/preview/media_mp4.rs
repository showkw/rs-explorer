use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};

use super::media_meta::{MAX_MEDIA_META_IO_BYTES, MediaMetadata, clean_text, valid_dims};
use super::media_mp3::decode_utf16_bytes;

const MAX_MP4_BOXES_PER_LEVEL: usize = 4096;
const MAX_MP4_DEPTH: usize = 8;
const MAX_MP4_ATOM_PAYLOAD: usize = 16 * 1024;

/// Parse MP4 / M4A / MOV metadata (`moov` -> `mvhd` v0/v1, `trak`/`tkhd` dimensions, and
/// `udta`/`meta`/`ilst` title/artist/album) from an in-memory buffer.
#[must_use]
pub fn parse_mp4_meta(data: &[u8]) -> Option<MediaMetadata> {
    let mut reader = BoundedReader::new(Cursor::new(data), MAX_MEDIA_META_IO_BYTES);
    parse_mp4_from_reader(&mut reader, data.len() as u64)
}

/// Parse MP4 / M4A / MOV metadata from disk by seeking directly over multi-GB `mdat` and `mdia`
/// boxes while enforcing a strict 256 KiB total byte-read budget.
pub(crate) fn read_mp4_meta_bounded(file: &mut File, file_size: u64) -> Option<MediaMetadata> {
    let mut reader = BoundedReader::new(file, MAX_MEDIA_META_IO_BYTES);
    parse_mp4_from_reader(&mut reader, file_size)
}

struct BoundedReader<R> {
    inner: R,
    remaining: usize,
}

impl<R: Read + Seek> BoundedReader<R> {
    fn new(inner: R, budget: usize) -> Self {
        Self {
            inner,
            remaining: budget,
        }
    }

    fn read_exact_budgeted(&mut self, buf: &mut [u8]) -> io::Result<()> {
        if buf.len() > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "media metadata I/O budget exceeded",
            ));
        }
        self.remaining -= buf.len();
        self.inner.read_exact(buf)
    }

    fn seek_to(&mut self, pos: u64) -> io::Result<()> {
        self.inner.seek(SeekFrom::Start(pos)).map(|_| ())
    }
}

struct BoxHeader {
    fourcc: [u8; 4],
    payload_start: u64,
    box_end: u64,
}

fn read_box_header<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    pos: u64,
    parent_end: u64,
) -> Option<BoxHeader> {
    if pos + 8 > parent_end {
        return None;
    }
    reader.seek_to(pos).ok()?;
    let mut hdr = [0u8; 8];
    reader.read_exact_budgeted(&mut hdr).ok()?;
    let size32 = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let fourcc = [hdr[4], hdr[5], hdr[6], hdr[7]];

    let (header_len, total_size) = if size32 == 1 {
        if pos + 16 > parent_end {
            return None;
        }
        let mut ext = [0u8; 8];
        reader.read_exact_budgeted(&mut ext).ok()?;
        let sz = u64::from_be_bytes(ext);
        if sz < 16 {
            return None;
        }
        (16u64, sz)
    } else if size32 == 0 {
        (8u64, parent_end - pos)
    } else {
        if size32 < 8 {
            return None;
        }
        (8u64, u64::from(size32))
    };

    let box_end = pos.checked_add(total_size)?;
    if box_end > parent_end || box_end < pos + header_len {
        return None;
    }
    Some(BoxHeader {
        fourcc,
        payload_start: pos + header_len,
        box_end,
    })
}

fn parse_mp4_from_reader<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    file_size: u64,
) -> Option<MediaMetadata> {
    let mut pos = 0u64;
    let mut meta = MediaMetadata::default();
    let mut saw_container = false;

    for _ in 0..MAX_MP4_BOXES_PER_LEVEL {
        let Some(b) = read_box_header(reader, pos, file_size) else {
            break;
        };
        if &b.fourcc == b"ftyp" {
            saw_container = true;
        } else if &b.fourcc == b"moov" {
            saw_container = true;
            walk_moov(reader, b.payload_start, b.box_end, 1, &mut meta);
            break;
        }
        pos = b.box_end;
    }

    (saw_container && !meta.is_empty()).then_some(meta)
}

fn walk_moov<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    depth: usize,
    meta: &mut MediaMetadata,
) {
    if depth > MAX_MP4_DEPTH {
        return;
    }
    let mut pos = start;
    for _ in 0..MAX_MP4_BOXES_PER_LEVEL {
        let Some(b) = read_box_header(reader, pos, end) else {
            break;
        };
        match &b.fourcc {
            b"mvhd" => parse_mvhd(reader, b.payload_start, b.box_end, meta),
            b"trak" => walk_trak(reader, b.payload_start, b.box_end, depth + 1, meta),
            b"udta" => walk_udta(reader, b.payload_start, b.box_end, depth + 1, meta),
            _ => {}
        }
        pos = b.box_end;
    }
}

fn parse_mvhd<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    meta: &mut MediaMetadata,
) {
    let len = (end - start).min(64) as usize;
    if len < 20 {
        return;
    }
    let mut buf = vec![0u8; len];
    if reader.seek_to(start).is_err() || reader.read_exact_budgeted(&mut buf).is_err() {
        return;
    }
    let (timescale, duration) = match buf[0] {
        0 => {
            let ts = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
            let dur = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
            if dur == u32::MAX {
                return;
            }
            (u64::from(ts), u64::from(dur))
        }
        1 if len >= 32 => {
            let ts = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
            let dur = u64::from_be_bytes([
                buf[24], buf[25], buf[26], buf[27], buf[28], buf[29], buf[30], buf[31],
            ]);
            if dur == u64::MAX {
                return;
            }
            (u64::from(ts), dur)
        }
        _ => return,
    };
    if timescale > 0 && duration > 0 {
        meta.duration_secs = Some(duration / timescale);
    }
}

fn walk_trak<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    depth: usize,
    meta: &mut MediaMetadata,
) {
    if depth > MAX_MP4_DEPTH {
        return;
    }
    let mut pos = start;
    for _ in 0..MAX_MP4_BOXES_PER_LEVEL {
        let Some(b) = read_box_header(reader, pos, end) else {
            break;
        };
        if &b.fourcc == b"tkhd" {
            parse_tkhd(reader, b.payload_start, b.box_end, meta);
            break;
        }
        pos = b.box_end;
    }
}

fn parse_tkhd<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    meta: &mut MediaMetadata,
) {
    let len = (end - start).min(128) as usize;
    if len < 84 {
        return;
    }
    let mut buf = vec![0u8; len];
    if reader.seek_to(start).is_err() || reader.read_exact_budgeted(&mut buf).is_err() {
        return;
    }
    let (w_off, h_off) = match buf[0] {
        0 => (76usize, 80usize),
        1 if len >= 96 => (88usize, 92usize),
        _ => return,
    };
    let w = u32::from_be_bytes([buf[w_off], buf[w_off + 1], buf[w_off + 2], buf[w_off + 3]]) >> 16;
    let h = u32::from_be_bytes([buf[h_off], buf[h_off + 1], buf[h_off + 2], buf[h_off + 3]]) >> 16;
    if let Some((vw, vh)) = valid_dims(w, h) {
        let replace = meta
            .dimensions
            .is_none_or(|(cw, ch)| u64::from(vw) * u64::from(vh) > u64::from(cw) * u64::from(ch));
        if replace {
            meta.dimensions = Some((vw, vh));
        }
    }
}

fn walk_udta<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    depth: usize,
    meta: &mut MediaMetadata,
) {
    if depth > MAX_MP4_DEPTH {
        return;
    }
    let mut pos = start;
    for _ in 0..MAX_MP4_BOXES_PER_LEVEL {
        let Some(b) = read_box_header(reader, pos, end) else {
            break;
        };
        if &b.fourcc == b"meta" {
            let child_start = if b.payload_start + 12 <= b.box_end {
                let mut probe = [0u8; 4];
                if reader.seek_to(b.payload_start).is_ok()
                    && reader.read_exact_budgeted(&mut probe).is_ok()
                    && probe == [0, 0, 0, 0]
                {
                    b.payload_start + 4
                } else {
                    b.payload_start
                }
            } else {
                b.payload_start
            };
            walk_meta(reader, child_start, b.box_end, depth + 1, meta);
        }
        pos = b.box_end;
    }
}

fn walk_meta<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    depth: usize,
    meta: &mut MediaMetadata,
) {
    if depth > MAX_MP4_DEPTH {
        return;
    }
    let mut pos = start;
    for _ in 0..MAX_MP4_BOXES_PER_LEVEL {
        let Some(b) = read_box_header(reader, pos, end) else {
            break;
        };
        if &b.fourcc == b"ilst" {
            walk_ilst(reader, b.payload_start, b.box_end, meta);
            break;
        }
        pos = b.box_end;
    }
}

fn walk_ilst<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
    meta: &mut MediaMetadata,
) {
    let mut pos = start;
    for _ in 0..256 {
        let Some(atom) = read_box_header(reader, pos, end) else {
            break;
        };
        let target_slot = match atom.fourcc {
            [0xA9, b'n', b'a', b'm'] => Some(&mut meta.title),
            [0xA9, b'A', b'R', b'T'] => Some(&mut meta.artist),
            [0xA9, b'a', b'l', b'b'] => Some(&mut meta.album),
            _ => None,
        };
        if let Some(slot) = target_slot
            && slot.is_none()
            && let Some(val) = read_ilst_data_text(reader, atom.payload_start, atom.box_end)
        {
            *slot = Some(val);
        }
        pos = atom.box_end;
    }
}

fn read_ilst_data_text<R: Read + Seek>(
    reader: &mut BoundedReader<R>,
    start: u64,
    end: u64,
) -> Option<String> {
    let mut pos = start;
    for _ in 0..16 {
        let b = read_box_header(reader, pos, end)?;
        if &b.fourcc == b"data" {
            let payload_len = (b.box_end - b.payload_start) as usize;
            if payload_len <= 8 || payload_len > MAX_MP4_ATOM_PAYLOAD {
                return None;
            }
            let mut buf = vec![0u8; payload_len];
            reader.seek_to(b.payload_start).ok()?;
            reader.read_exact_budgeted(&mut buf).ok()?;
            let data_type = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
            let text_bytes = &buf[8..];
            let decoded = match data_type {
                1 => String::from_utf8_lossy(text_bytes).into_owned(),
                2 => decode_utf16_bytes(text_bytes, false),
                _ => return None,
            };
            return clean_text(&decoded);
        }
        pos = b.box_end;
    }
    None
}
