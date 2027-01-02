use std::io::Write;
use tempfile::tempdir;

use super::*;

fn make_box(fourcc: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let len = (8 + payload.len()) as u32;
    let mut out = Vec::with_capacity(len as usize);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(fourcc);
    out.extend_from_slice(payload);
    out
}

fn encode_syncsafe(val: u32) -> [u8; 4] {
    [
        ((val >> 21) & 0x7F) as u8,
        ((val >> 14) & 0x7F) as u8,
        ((val >> 7) & 0x7F) as u8,
        (val & 0x7F) as u8,
    ]
}

#[test]
fn formats_durations_cleanly() {
    assert_eq!(format_duration(0), "00:00");
    assert_eq!(format_duration(45), "00:45");
    assert_eq!(format_duration(225), "03:45");
    assert_eq!(format_duration(3730), "1:02:10");
}

#[test]
fn parses_valid_and_truncated_wav() {
    // 44100 Hz, 2ch, 16-bit PCM => byte_rate = 176400 B/s => 1411 kbps; data = 10s (1,764,000 B)
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&1_764_036u32.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // stereo
    wav.extend_from_slice(&44_100u32.to_le_bytes());
    wav.extend_from_slice(&176_400u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    // Header-only `data` chunk claiming 1.764 MB (simulates bounded 256 KiB header read!)
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&1_764_000u32.to_le_bytes());

    let meta = parse_wav_meta(&wav).expect("parse wav");
    assert_eq!(meta.duration_secs, Some(10));
    assert_eq!(meta.bitrate_kbps, Some(1411));

    // Malformed / truncated WAVs must safely return None without panicking.
    assert!(parse_wav_meta(b"RIFF\x00\x00").is_none());
    assert!(parse_wav_meta(b"NOT_A_WAV_FILE").is_none());
}

#[test]
fn parses_valid_and_truncated_flac() {
    let mut flac = Vec::new();
    flac.extend_from_slice(b"fLaC");

    // STREAMINFO block (type 0, not last, len 34): sample_rate=48000, total_samples=48000*125
    let mut si = [0u8; 34];
    let sample_rate = 48_000u64;
    let total_samples = 48_000u64 * 125;
    let packed = (sample_rate << 44) | (1u64 << 41) | (15u64 << 36) | total_samples;
    si[10..18].copy_from_slice(&packed.to_be_bytes());
    flac.push(0x00);
    flac.extend_from_slice(&[0, 0, 34]);
    flac.extend_from_slice(&si);

    // VORBIS_COMMENT block (type 4, last)
    let mut vc = Vec::new();
    vc.extend_from_slice(&4u32.to_le_bytes());
    vc.extend_from_slice(b"test");
    vc.extend_from_slice(&3u32.to_le_bytes());
    for tag in ["TITLE=星空", "ARTIST=RS Explorer", "ALBUM=Milestone I"] {
        vc.extend_from_slice(&(tag.len() as u32).to_le_bytes());
        vc.extend_from_slice(tag.as_bytes());
    }
    flac.push(0x80 | 4);
    let vlen = vc.len() as u32;
    flac.extend_from_slice(&vlen.to_be_bytes()[1..4]);
    flac.extend_from_slice(&vc);

    let meta = parse_flac_meta(&flac).expect("parse flac");
    assert_eq!(meta.duration_secs, Some(125));
    assert_eq!(meta.title.as_deref(), Some("星空"));
    assert_eq!(meta.artist.as_deref(), Some("RS Explorer"));
    assert_eq!(meta.album.as_deref(), Some("Milestone I"));

    assert!(parse_flac_meta(b"fLaC\x80\x00\x00\x22short").is_none());
}

#[test]
fn parses_mp3_id3v2_encodings_and_mpeg_bitrate_duration() {
    // ID3v2.3 with UTF-16LE title, Latin-1 artist, UTF-8 (enc=3) album + valid MPEG1 L3 128kbps 44.1kHz frames
    let mut frames = Vec::new();

    // TIT2 in UTF-16LE with BOM
    let mut tit2 = vec![1u8, 0xFF, 0xFE];
    for u in "晴天".encode_utf16() {
        tit2.extend_from_slice(&u.to_le_bytes());
    }
    frames.extend_from_slice(b"TIT2");
    frames.extend_from_slice(&(tit2.len() as u32).to_be_bytes());
    frames.extend_from_slice(&[0, 0]);
    frames.extend_from_slice(&tit2);

    // TPE1 in ISO-8859-1
    let tpe1 = b"\x00Caf\xe9 Band\x00";
    frames.extend_from_slice(b"TPE1");
    frames.extend_from_slice(&(tpe1.len() as u32).to_be_bytes());
    frames.extend_from_slice(&[0, 0]);
    frames.extend_from_slice(tpe1);

    // TALB in UTF-8
    let talb = b"\x03Greatest Hits";
    frames.extend_from_slice(b"TALB");
    frames.extend_from_slice(&(talb.len() as u32).to_be_bytes());
    frames.extend_from_slice(&[0, 0]);
    frames.extend_from_slice(talb);

    let mut mp3 = Vec::new();
    mp3.extend_from_slice(b"ID3");
    mp3.push(3); // v2.3
    mp3.push(0);
    mp3.push(0);
    mp3.extend_from_slice(&encode_syncsafe(frames.len() as u32));
    mp3.extend_from_slice(&frames);

    // MPEG1 Layer III, 128 kbps (br_idx=9 -> 0x90), 44100 Hz (sr_idx=0), no padding => frame_len = 417
    let hdr = [0xFFu8, 0xFB, 0x90, 0x00];
    mp3.extend_from_slice(&hdr);
    mp3.resize(mp3.len() + 413, 0);
    mp3.extend_from_slice(&hdr); // second frame confirms sync

    // Simulate a 10-second 128kbps audio payload (160,000 audio bytes + tag header)
    let fake_file_size = (10 + frames.len() + 160_000) as u64;
    let meta = parse_mp3_meta(&mp3, fake_file_size).expect("parse mp3");
    assert_eq!(meta.title.as_deref(), Some("晴天"));
    assert_eq!(meta.artist.as_deref(), Some("Café Band"));
    assert_eq!(meta.album.as_deref(), Some("Greatest Hits"));
    assert_eq!(meta.bitrate_kbps, Some(128));
    assert_eq!(meta.duration_secs, Some(10));

    // Corrupt / empty buffer returns None cleanly
    assert!(parse_mp3_meta(b"ID3\x03\x00\x00\xFF\xFF\xFF\xFF", 10).is_none());
}

#[test]
fn parses_mp4_v0_v1_tkhd_ilst_and_moov_after_large_mdat() {
    // Build mvhd v1 (timescale=1000, duration=185_000 => 185s)
    let mut mvhd = vec![0u8; 32];
    mvhd[0] = 1; // version 1
    mvhd[20..24].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[24..32].copy_from_slice(&185_000u64.to_be_bytes());

    // Build tkhd v0 (1920x1080 fixed-point 16.16)
    let mut tkhd = vec![0u8; 84];
    tkhd[0] = 0;
    tkhd[76..80].copy_from_slice(&(1920u32 << 16).to_be_bytes());
    tkhd[80..84].copy_from_slice(&(1080u32 << 16).to_be_bytes());
    let trak = make_box(b"trak", &make_box(b"tkhd", &tkhd));

    // Build udta -> meta (FullBox) -> ilst -> ©nam / ©ART / ©alb
    let make_ilst_text = |fourcc: &[u8; 4], text: &str| {
        let mut data_payload = Vec::new();
        data_payload.extend_from_slice(&1u32.to_be_bytes()); // UTF-8
        data_payload.extend_from_slice(&0u32.to_be_bytes()); // locale
        data_payload.extend_from_slice(text.as_bytes());
        make_box(fourcc, &make_box(b"data", &data_payload))
    };
    let mut ilst_body = Vec::new();
    ilst_body.extend_from_slice(&make_ilst_text(&[0xA9, b'n', b'a', b'm'], "Demo Clip"));
    ilst_body.extend_from_slice(&make_ilst_text(&[0xA9, b'A', b'R', b'T'], "Contoso Studio"));
    ilst_body.extend_from_slice(&make_ilst_text(&[0xA9, b'a', b'l', b'b'], "Showcase 2026"));
    let mut meta_body = vec![0u8; 4]; // FullBox version + flags
    meta_body.extend_from_slice(&make_box(b"ilst", &ilst_body));
    let udta = make_box(b"udta", &make_box(b"meta", &meta_body));

    let mut moov_body = Vec::new();
    moov_body.extend_from_slice(&make_box(b"mvhd", &mvhd));
    moov_body.extend_from_slice(&trak);
    moov_body.extend_from_slice(&udta);
    let moov = make_box(b"moov", &moov_body);

    let ftyp = make_box(b"ftyp", b"isom\x00\x00\x02\x00isom");
    let mut mp4 = Vec::new();
    mp4.extend_from_slice(&ftyp);
    mp4.extend_from_slice(&moov);

    let parsed = parse_mp4_meta(&mp4).expect("parse in-memory mp4");
    assert_eq!(parsed.dimensions, Some((1920, 1080)));
    assert_eq!(parsed.duration_secs, Some(185));
    assert_eq!(parsed.title.as_deref(), Some("Demo Clip"));
    assert_eq!(parsed.artist.as_deref(), Some("Contoso Studio"));
    assert_eq!(parsed.album.as_deref(), Some("Showcase 2026"));

    // Verify bounded on-disk walker skips a 1 MiB `mdat` (> 256 KiB budget!) and still reads `moov`!
    let dir = tempdir().expect("tempdir");
    let big_mp4 = dir.path().join("tail_moov.mp4");
    {
        let mut f = File::create(&big_mp4).expect("create big mp4");
        f.write_all(&ftyp).expect("write ftyp");
        let mdat_len = (8 + 1024 * 1024) as u32;
        f.write_all(&mdat_len.to_be_bytes()).expect("mdat len");
        f.write_all(b"mdat").expect("mdat tag");
        let zero_chunk = vec![0u8; 64 * 1024];
        for _ in 0..16 {
            f.write_all(&zero_chunk).expect("mdat zeros");
        }
        f.write_all(&moov).expect("write tail moov");
    }
    let disk_meta = parse_media_metadata(&big_mp4).expect("parse tail-moov mp4");
    assert_eq!(disk_meta.dimensions, Some((1920, 1080)));
    assert_eq!(disk_meta.duration_secs, Some(185));
    assert_eq!(disk_meta.title.as_deref(), Some("Demo Clip"));

    // Malformed zero-length / self-referencing box must terminate safely with None.
    let bad = [0, 0, 0, 4, b'f', b't', b'y', b'p'];
    assert!(parse_mp4_meta(&bad).is_none());
}

#[test]
fn parses_png_gif_bmp_jpeg_and_webp_dimensions() {
    // PNG 640x480
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&640u32.to_be_bytes());
    png.extend_from_slice(&480u32.to_be_bytes());
    assert_eq!(parse_image_dimensions(&png), Some((640, 480)));

    // GIF89a 320x240
    let mut gif = Vec::from(&b"GIF89a"[..]);
    gif.extend_from_slice(&320u16.to_le_bytes());
    gif.extend_from_slice(&240u16.to_le_bytes());
    assert_eq!(parse_image_dimensions(&gif), Some((320, 240)));

    // BMP top-down (negative height = -512)
    let mut bmp = vec![0u8; 26];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&800i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-512i32).to_le_bytes());
    assert_eq!(parse_image_dimensions(&bmp), Some((800, 512)));

    // JPEG SOF0 1280x720
    let jpeg = [
        0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x02, 0xD0, 0x05, 0x00, 0x03, 0x01, 0xFF, 0xD9,
    ];
    assert_eq!(parse_image_dimensions(&jpeg), Some((1280, 720)));

    // WebP VP8X 2560x1440
    let mut webp = vec![0u8; 30];
    webp[0..4].copy_from_slice(b"RIFF");
    webp[8..12].copy_from_slice(b"WEBP");
    webp[12..16].copy_from_slice(b"VP8X");
    let wm1 = (2560u32 - 1).to_le_bytes();
    let hm1 = (1440u32 - 1).to_le_bytes();
    webp[24..27].copy_from_slice(&wm1[..3]);
    webp[27..30].copy_from_slice(&hm1[..3]);
    assert_eq!(parse_image_dimensions(&webp), Some((2560, 1440)));

    // WebP VP8 (lossy) 640x360
    let mut vp8 = vec![0u8; 30];
    vp8[0..4].copy_from_slice(b"RIFF");
    vp8[8..12].copy_from_slice(b"WEBP");
    vp8[12..16].copy_from_slice(b"VP8 ");
    vp8[23..26].copy_from_slice(&[0x9D, 0x01, 0x2A]);
    vp8[26..28].copy_from_slice(&640u16.to_le_bytes());
    vp8[28..30].copy_from_slice(&360u16.to_le_bytes());
    assert_eq!(parse_image_dimensions(&vp8), Some((640, 360)));

    // WebP VP8L (lossless) 512x256
    let mut vp8l = vec![0u8; 25];
    vp8l[0..4].copy_from_slice(b"RIFF");
    vp8l[8..12].copy_from_slice(b"WEBP");
    vp8l[12..16].copy_from_slice(b"VP8L");
    vp8l[20] = 0x2F;
    let packed = (512u32 - 1) | ((256u32 - 1) << 14);
    vp8l[21..25].copy_from_slice(&packed.to_le_bytes());
    assert_eq!(parse_image_dimensions(&vp8l), Some((512, 256)));

    // Malformed / truncated / zero dimensions must return None
    assert_eq!(parse_image_dimensions(b""), None);
    assert_eq!(parse_image_dimensions(b"\x89PNG\r\n\x1a\n"), None);
    assert_eq!(parse_image_dimensions(b"GIF89a\x00\x00\x10\x00"), None);
}

#[test]
fn parses_mp4_mvhd_v0_tkhd_v1_largesize_and_huge_id3v2_mp3_bounded() {
    // 1) MP4 mvhd v0 + tkhd v1 + 64-bit largesize free box + UTF-16BE ilst
    let mut mvhd_v0 = vec![0u8; 20];
    mvhd_v0[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd_v0[16..20].copy_from_slice(&60_000u32.to_be_bytes()); // 60s

    let mut tkhd_v1 = vec![0u8; 96];
    tkhd_v1[0] = 1;
    tkhd_v1[88..92].copy_from_slice(&(3840u32 << 16).to_be_bytes());
    tkhd_v1[92..96].copy_from_slice(&(2160u32 << 16).to_be_bytes());

    let mut u16_data = Vec::new();
    u16_data.extend_from_slice(&2u32.to_be_bytes()); // UTF-16BE
    u16_data.extend_from_slice(&0u32.to_be_bytes());
    for u in "4K 样片".encode_utf16() {
        u16_data.extend_from_slice(&u.to_be_bytes());
    }
    let ilst = make_box(&[0xA9, b'n', b'a', b'm'], &make_box(b"data", &u16_data));
    let mut meta_body = vec![0u8; 4];
    meta_body.extend_from_slice(&make_box(b"ilst", &ilst));
    let mut moov_body = Vec::new();
    moov_body.extend_from_slice(&make_box(b"mvhd", &mvhd_v0));
    moov_body.extend_from_slice(&make_box(b"trak", &make_box(b"tkhd", &tkhd_v1)));
    moov_body.extend_from_slice(&make_box(b"udta", &make_box(b"meta", &meta_body)));

    let mut mp4 = Vec::new();
    mp4.extend_from_slice(&make_box(b"ftyp", b"isom"));
    // 64-bit largesize free box (size32 == 1, total = 24 bytes)
    mp4.extend_from_slice(&1u32.to_be_bytes());
    mp4.extend_from_slice(b"free");
    mp4.extend_from_slice(&24u64.to_be_bytes());
    mp4.extend_from_slice(&[0u8; 8]);
    mp4.extend_from_slice(&make_box(b"moov", &moov_body));

    let m = parse_mp4_meta(&mp4).expect("parse v0/v1/largesize mp4");
    assert_eq!(m.duration_secs, Some(60));
    assert_eq!(m.dimensions, Some((3840, 2160)));
    assert_eq!(m.title.as_deref(), Some("4K 样片"));

    // 2) On-disk MP3 with >256 KiB ID3v2.4 tag (simulating huge cover art) still reads tags & seeks to MPEG frame!
    let dir = tempdir().expect("tempdir");
    let mp3_path = dir.path().join("big_cover.mp3");
    {
        let mut f = File::create(&mp3_path).expect("create mp3");
        let tit2_payload = b"\x03Big Cover Track";
        let tag_total: u32 = 300 * 1024;
        f.write_all(b"ID3").unwrap();
        f.write_all(&[4, 0, 0]).unwrap(); // ID3v2.4
        f.write_all(&encode_syncsafe(tag_total)).unwrap();
        f.write_all(b"TIT2").unwrap();
        f.write_all(&encode_syncsafe(tit2_payload.len() as u32))
            .unwrap();
        f.write_all(&[0, 0]).unwrap();
        f.write_all(tit2_payload).unwrap();
        let pad_len = tag_total as usize - (10 + tit2_payload.len());
        f.write_all(&vec![0u8; pad_len]).unwrap();
        // First MPEG1 L3 192kbps (br_idx=11 -> 0xB0) 44.1kHz frame + trailing audio
        let hdr = [0xFFu8, 0xFB, 0xB0, 0x00];
        f.write_all(&hdr).unwrap();
        f.write_all(&vec![0u8; 622]).unwrap();
        f.write_all(&hdr).unwrap();
        f.write_all(&vec![0u8; 48_000]).unwrap();
    }
    let disk_mp3 = parse_media_metadata(&mp3_path).expect("parse huge-id3 mp3");
    assert_eq!(disk_mp3.title.as_deref(), Some("Big Cover Track"));
    assert_eq!(disk_mp3.bitrate_kbps, Some(192));
    assert_eq!(disk_mp3.duration_secs, Some(2));
}
