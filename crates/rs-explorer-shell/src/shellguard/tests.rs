use std::io::Cursor;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn binary_frame_round_trip_for_requests_and_responses() {
    let unicode_path = PathBuf::from(r"D:\素材库\演示 video [4K]\封面图.png");
    let reqs = [
        ShellGuardRequest::Ping,
        ShellGuardRequest::Shutdown,
        ShellGuardRequest::ExtractThumbnail {
            path: unicode_path,
            size_px: 256,
        },
    ];

    for req in &reqs {
        let mut wire = Vec::new();
        write_request(&mut wire, req).expect("write request");
        let decoded = read_request(&mut Cursor::new(&wire)).expect("read request");
        assert_eq!(&decoded, req);
    }

    let bgra = vec![0xABu8; 32 * 16 * 4];
    let resps = [
        ShellGuardResponse::Pong,
        ShellGuardResponse::AckShutdown,
        ShellGuardResponse::NotAvailable,
        ShellGuardResponse::Error("codec unsupported".to_string()),
        ShellGuardResponse::Thumbnail {
            width: 32,
            height: 16,
            bgra,
        },
    ];

    for resp in &resps {
        let mut wire = Vec::new();
        write_response(&mut wire, resp).expect("write response");
        let decoded = read_response(&mut Cursor::new(&wire)).expect("read response");
        assert_eq!(&decoded, resp);
    }
}

#[test]
fn rejects_oversize_frames_invalid_magic_and_dimension_mismatch() {
    // 1) Writing > 8 MiB payload must fail before writing any bytes.
    let huge = vec![1u8; MAX_FRAME_BYTES + 1];
    let mut sink = Vec::new();
    let err = write_frame(&mut sink, &huge).expect_err("reject oversize write");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(sink.is_empty());

    // 2) Reading header claiming > 8 MiB must fail immediately without allocating huge buffer.
    let mut bad_hdr = Vec::new();
    bad_hdr.extend_from_slice(b"SG01");
    bad_hdr.extend_from_slice(&((MAX_FRAME_BYTES as u32) + 1).to_le_bytes());
    let err = read_frame(&mut Cursor::new(&bad_hdr)).expect_err("reject oversize read");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);

    // 3) Invalid magic (e.g., stray printf noise from 3rd-party DLL) must fail immediately.
    let noise = b"DLL DEBUG OUTPUT";
    let err = read_frame(&mut Cursor::new(noise)).expect_err("reject bad magic");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);

    // 4) Zero-length frame rejected.
    let mut zero_hdr = Vec::new();
    zero_hdr.extend_from_slice(b"SG01");
    zero_hdr.extend_from_slice(&0u32.to_le_bytes());
    assert!(read_frame(&mut Cursor::new(&zero_hdr)).is_err());

    // 5) Mismatched thumbnail BGRA length rejected on decode.
    let mut bad_thumb = vec![3u8]; // RESP_THUMBNAIL
    bad_thumb.extend_from_slice(&16u32.to_le_bytes());
    bad_thumb.extend_from_slice(&16u32.to_le_bytes());
    bad_thumb.extend_from_slice(&[0u8; 8]); // should be 1024 bytes!
    assert!(decode_response(&bad_thumb).is_err());
}

#[test]
fn worker_loop_serves_ping_thumbnail_and_clean_shutdown_over_os_pipes() {
    let (req_r, mut req_w) = io::pipe().expect("create request OS pipe");
    let (mut resp_r, resp_w) = io::pipe().expect("create response OS pipe");

    let dir = tempfile::tempdir().expect("tempdir");
    let bmp = crate::shell_ext::create_bmp_file(dir.path(), "sg_thumb").expect("create bmp");

    let worker_handle = thread::spawn(move || {
        #[cfg(windows)]
        let _com = crate::worker_guard::ComStaGuard::init();
        run_shellguard_loop(req_r, resp_w, crate::icon::extract_file_thumbnail)
    });

    // 1) Ping -> Pong
    write_request(&mut req_w, &ShellGuardRequest::Ping).expect("send ping");
    assert_eq!(
        read_response(&mut resp_r).expect("read pong"),
        ShellGuardResponse::Pong
    );

    // 2) Real Windows thumbnail extraction through the sandbox protocol
    write_request(
        &mut req_w,
        &ShellGuardRequest::ExtractThumbnail {
            path: bmp,
            size_px: 128,
        },
    )
    .expect("send extract");
    match read_response(&mut resp_r).expect("read thumbnail") {
        ShellGuardResponse::Thumbnail {
            width,
            height,
            bgra,
        } => {
            assert!(width > 0 && height > 0);
            assert_eq!(bgra.len(), (width * height * 4) as usize);
        }
        other => panic!("expected Thumbnail response, got {other:?}"),
    }

    // 3) Clean Shutdown -> AckShutdown + exit code 0
    write_request(&mut req_w, &ShellGuardRequest::Shutdown).expect("send shutdown");
    assert_eq!(
        read_response(&mut resp_r).expect("read ack"),
        ShellGuardResponse::AckShutdown
    );
    drop(req_w);
    assert_eq!(worker_handle.join().expect("join worker"), 0);
}

#[cfg(windows)]
#[test]
fn client_enforces_timeout_kills_hung_child_and_trips_circuit_breaker() {
    let sys_root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

    // 1) Hung child (`sort.exe` blocks reading stdin until EOF with zero stdout) must time out
    //    promptly and be terminated cleanly.
    let sort_exe = sys_root.join("System32").join("sort.exe");
    assert!(sort_exe.is_file(), "System32\\sort.exe expected on Windows");
    let mut hung_client =
        ShellGuardClient::with_command(sort_exe, Vec::new(), Duration::from_millis(120));
    let started = Instant::now();
    let err = hung_client.ping().expect_err("hung child must time out");
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "timeout cleanup took too long: {:?}",
        started.elapsed()
    );
    assert!(!hung_client.is_running());

    // 2) Crashing child (`cmd.exe /C exit 7`) trips circuit breaker after threshold and recovers
    //    once cooldown elapses.
    let cmd_exe = sys_root.join("System32").join("cmd.exe");
    assert!(cmd_exe.is_file(), "System32\\cmd.exe expected on Windows");
    let mut crash_client = ShellGuardClient::with_command(
        cmd_exe,
        vec!["/C".to_string(), "exit 7".to_string()],
        Duration::from_millis(500),
    )
    .with_circuit_breaker(2, Duration::from_millis(150));

    assert!(crash_client.ping().is_err());
    assert!(crash_client.is_circuit_open());
    assert!(crash_client.consecutive_crashes() >= 2);

    // Wait for cooldown to expire; circuit breaker must allow retry again.
    thread::sleep(Duration::from_millis(180));
    assert!(!crash_client.is_circuit_open());
    crash_client.shutdown();
}

#[test]
fn client_is_send_and_worker_handles_oversize_thumbnail_gracefully() {
    fn assert_send<T: Send>() {}
    assert_send::<ShellGuardClient>();

    let (req_r, mut req_w) = io::pipe().expect("req pipe");
    let (mut resp_r, resp_w) = io::pipe().expect("resp pipe");
    let worker = thread::spawn(move || {
        run_shellguard_loop(req_r, resp_w, |_path, _size| {
            // Return 1600x1600 (> 8 MiB) to verify worker returns Error instead of crashing/closing pipe!
            Some(IconPixels {
                width: 1600,
                height: 1600,
                bgra: vec![0u8; 1600 * 1600 * 4],
            })
        })
    });

    write_request(
        &mut req_w,
        &ShellGuardRequest::ExtractThumbnail {
            path: PathBuf::from("huge.png"),
            size_px: 1024,
        },
    )
    .expect("write extract");
    assert!(matches!(
        read_response(&mut resp_r).expect("read error"),
        ShellGuardResponse::Error(_)
    ));

    // Worker must STILL be alive and respond to Ping cleanly!
    write_request(&mut req_w, &ShellGuardRequest::Ping).expect("write ping");
    assert_eq!(
        read_response(&mut resp_r).expect("read pong"),
        ShellGuardResponse::Pong
    );
    drop(req_w);
    assert_eq!(worker.join().expect("join"), 0);
}

#[cfg(windows)]
#[test]
fn client_shutdown_and_drop_cleanly_terminate_running_child() {
    let sys_root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let sort_exe = sys_root.join("System32").join("sort.exe");
    let mut client =
        ShellGuardClient::with_command(sort_exe, Vec::new(), Duration::from_millis(80));
    // Trigger lazy spawn then immediately test clean shutdown/Drop without leaking child process.
    let _ = client.ensure_worker();
    assert!(client.is_running());
    client.shutdown();
    assert!(!client.is_running());
}
