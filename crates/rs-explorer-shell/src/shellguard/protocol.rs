use std::io::{self, Read, Write};
use std::path::PathBuf;

/// CLI flag passed to the child process to enter the out-of-process thumbnail sandbox loop.
pub const SHELLGUARD_ARG: &str = "--shellguard";

/// Hard upper bound for any single protocol frame payload (8 MiB).
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

const FRAME_MAGIC: [u8; 4] = *b"SG01";
const MAX_THUMB_DIM: u32 = 2048;
const MAX_PATH_UNITS: usize = 32_768;

const REQ_PING: u8 = 1;
const REQ_SHUTDOWN: u8 = 2;
const REQ_EXTRACT_THUMBNAIL: u8 = 3;

const RESP_PONG: u8 = 1;
const RESP_ACK_SHUTDOWN: u8 = 2;
const RESP_THUMBNAIL: u8 = 3;
const RESP_NOT_AVAILABLE: u8 = 4;
const RESP_ERROR: u8 = 5;

/// Request sent from the main explorer process to the `shellguard` child worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellGuardRequest {
    Ping,
    Shutdown,
    ExtractThumbnail { path: PathBuf, size_px: i32 },
}

/// Response returned from the `shellguard` child worker to the main explorer process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellGuardResponse {
    Pong,
    AckShutdown,
    Thumbnail {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
    NotAvailable,
    Error(String),
}

/// Encode a `ShellGuardRequest` into a compact binary payload (`tag + body`).
pub fn encode_request(req: &ShellGuardRequest) -> io::Result<Vec<u8>> {
    let payload = match req {
        ShellGuardRequest::Ping => vec![REQ_PING],
        ShellGuardRequest::Shutdown => vec![REQ_SHUTDOWN],
        ShellGuardRequest::ExtractThumbnail { path, size_px } => {
            let units = encode_path_utf16(path);
            if units.len() > MAX_PATH_UNITS {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "shellguard path exceeds maximum length",
                ));
            }
            let total = 1 + 4 + 4 + units.len() * 2;
            let mut buf = Vec::with_capacity(total);
            buf.push(REQ_EXTRACT_THUMBNAIL);
            buf.extend_from_slice(&size_px.to_le_bytes());
            buf.extend_from_slice(&(units.len() as u32).to_le_bytes());
            for u in units {
                buf.extend_from_slice(&u.to_le_bytes());
            }
            buf
        }
    };
    validate_frame_len(payload.len())?;
    Ok(payload)
}

/// Decode a `ShellGuardRequest` from a raw binary payload (`tag + body`).
pub fn decode_request(payload: &[u8]) -> io::Result<ShellGuardRequest> {
    validate_frame_len(payload.len())?;
    match payload[0] {
        REQ_PING if payload.len() == 1 => Ok(ShellGuardRequest::Ping),
        REQ_SHUTDOWN if payload.len() == 1 => Ok(ShellGuardRequest::Shutdown),
        REQ_EXTRACT_THUMBNAIL => {
            if payload.len() < 9 {
                return Err(invalid_data("truncated ExtractThumbnail request"));
            }
            let size_px = i32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
            let unit_count =
                u32::from_le_bytes([payload[5], payload[6], payload[7], payload[8]]) as usize;
            if unit_count > MAX_PATH_UNITS {
                return Err(invalid_data("ExtractThumbnail path exceeds maximum length"));
            }
            let expected = 9usize
                .checked_add(
                    unit_count
                        .checked_mul(2)
                        .ok_or_else(|| invalid_data("path overflow"))?,
                )
                .ok_or_else(|| invalid_data("frame overflow"))?;
            if payload.len() != expected {
                return Err(invalid_data("ExtractThumbnail payload length mismatch"));
            }
            let mut units = Vec::with_capacity(unit_count);
            for pair in payload[9..].as_chunks::<2>().0 {
                units.push(u16::from_le_bytes(*pair));
            }
            Ok(ShellGuardRequest::ExtractThumbnail {
                path: decode_path_utf16(&units),
                size_px,
            })
        }
        _ => Err(invalid_data("unknown or malformed shellguard request tag")),
    }
}

/// Encode a `ShellGuardResponse` into a compact binary payload (`tag + body`).
pub fn encode_response(resp: &ShellGuardResponse) -> io::Result<Vec<u8>> {
    let payload = match resp {
        ShellGuardResponse::Pong => vec![RESP_PONG],
        ShellGuardResponse::AckShutdown => vec![RESP_ACK_SHUTDOWN],
        ShellGuardResponse::NotAvailable => vec![RESP_NOT_AVAILABLE],
        ShellGuardResponse::Error(msg) => {
            let bytes = msg.as_bytes();
            let total = 1usize
                .checked_add(bytes.len())
                .ok_or_else(|| invalid_data("error message overflow"))?;
            validate_frame_len(total)?;
            let mut buf = Vec::with_capacity(total);
            buf.push(RESP_ERROR);
            buf.extend_from_slice(bytes);
            buf
        }
        ShellGuardResponse::Thumbnail {
            width,
            height,
            bgra,
        } => {
            validate_thumbnail_dims(*width, *height, bgra.len())?;
            let total = 9usize
                .checked_add(bgra.len())
                .ok_or_else(|| invalid_data("thumbnail frame overflow"))?;
            validate_frame_len(total)?;
            let mut buf = Vec::with_capacity(total);
            buf.push(RESP_THUMBNAIL);
            buf.extend_from_slice(&width.to_le_bytes());
            buf.extend_from_slice(&height.to_le_bytes());
            buf.extend_from_slice(bgra);
            buf
        }
    };
    validate_frame_len(payload.len())?;
    Ok(payload)
}

/// Decode a `ShellGuardResponse` from a raw binary payload (`tag + body`).
pub fn decode_response(payload: &[u8]) -> io::Result<ShellGuardResponse> {
    validate_frame_len(payload.len())?;
    match payload[0] {
        RESP_PONG if payload.len() == 1 => Ok(ShellGuardResponse::Pong),
        RESP_ACK_SHUTDOWN if payload.len() == 1 => Ok(ShellGuardResponse::AckShutdown),
        RESP_NOT_AVAILABLE if payload.len() == 1 => Ok(ShellGuardResponse::NotAvailable),
        RESP_ERROR => {
            let msg = String::from_utf8_lossy(&payload[1..]).into_owned();
            Ok(ShellGuardResponse::Error(msg))
        }
        RESP_THUMBNAIL => {
            if payload.len() < 9 {
                return Err(invalid_data("truncated Thumbnail response"));
            }
            let width = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
            let height = u32::from_le_bytes([payload[5], payload[6], payload[7], payload[8]]);
            let bgra = &payload[9..];
            validate_thumbnail_dims(width, height, bgra.len())?;
            Ok(ShellGuardResponse::Thumbnail {
                width,
                height,
                bgra: bgra.to_vec(),
            })
        }
        _ => Err(invalid_data("unknown or malformed shellguard response tag")),
    }
}

/// Write a single magic + length-prefixed binary frame strictly capped at [`MAX_FRAME_BYTES`].
pub fn write_frame<W: Write>(writer: &mut W, payload: &[u8]) -> io::Result<()> {
    validate_frame_len(payload.len())?;
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&FRAME_MAGIC);
    header[4..8].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    writer.write_all(&header)?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Read a single magic + length-prefixed binary frame, rejecting frames > [`MAX_FRAME_BYTES`].
pub fn read_frame<R: Read>(reader: &mut R) -> io::Result<Vec<u8>> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    if header[0..4] != FRAME_MAGIC {
        return Err(invalid_data("invalid shellguard frame magic"));
    }
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    validate_frame_len(len)?;
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    Ok(payload)
}

pub fn write_request<W: Write>(writer: &mut W, req: &ShellGuardRequest) -> io::Result<()> {
    let payload = encode_request(req)?;
    write_frame(writer, &payload)
}

pub fn read_request<R: Read>(reader: &mut R) -> io::Result<ShellGuardRequest> {
    let payload = read_frame(reader)?;
    decode_request(&payload)
}

pub fn write_response<W: Write>(writer: &mut W, resp: &ShellGuardResponse) -> io::Result<()> {
    let payload = encode_response(resp)?;
    write_frame(writer, &payload)
}

pub fn read_response<R: Read>(reader: &mut R) -> io::Result<ShellGuardResponse> {
    let payload = read_frame(reader)?;
    decode_response(&payload)
}

fn validate_frame_len(len: usize) -> io::Result<()> {
    if len == 0 {
        return Err(invalid_data("empty shellguard frame"));
    }
    if len > MAX_FRAME_BYTES {
        return Err(invalid_data("shellguard frame exceeds 8 MiB limit"));
    }
    Ok(())
}

fn validate_thumbnail_dims(width: u32, height: u32, bgra_len: usize) -> io::Result<()> {
    if width == 0 || height == 0 || width > MAX_THUMB_DIM || height > MAX_THUMB_DIM {
        return Err(invalid_data("thumbnail dimensions out of range"));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| invalid_data("thumbnail byte count overflow"))?;
    if bgra_len != expected {
        return Err(invalid_data(
            "thumbnail BGRA length does not match dimensions",
        ));
    }
    Ok(())
}

fn encode_path_utf16(path: &std::path::Path) -> Vec<u16> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str().encode_wide().collect()
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().encode_utf16().collect()
    }
}

fn decode_path_utf16(units: &[u16]) -> PathBuf {
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        PathBuf::from(OsString::from_wide(units))
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(String::from_utf16_lossy(units))
    }
}

#[inline]
fn invalid_data(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
