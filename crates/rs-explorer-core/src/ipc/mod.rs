mod pipe;
pub mod win_e;
pub mod win_sec;
mod win_sec_acl;

use std::path::{Path, PathBuf};

pub use pipe::{
    IpcServer, default_pipe_name, try_forward_to_pipe, try_forward_to_running_instance,
};

pub(crate) const MAX_IPC_FRAME_BYTES: usize = 32 * 1024;
pub(crate) const IPC_ACK_FRAME: &[u8] = b"OK\n";

/// Command forwarded from a secondary `rs-explorer.exe` invocation to the running primary window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    /// Bring the existing window to foreground and optionally open `path` in a new tab.
    OpenPath(Option<PathBuf>),
}

/// Parse startup CLI arguments cleanly into `(initial_path, force_new_window, initial_virtual)`.
///
/// Recognized flags:
/// - `--new-window`: bypass single-instance IPC forwarding and open a dedicated window.
/// - `--loc=home|this_pc|network|linux`: open directly at a virtual Windows Explorer location.
#[must_use]
pub fn parse_startup_args<I, S>(args: I) -> (Option<PathBuf>, bool, Option<String>)
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString>,
{
    let mut initial_path = None;
    let mut force_new_window = false;
    let mut initial_virtual = None;

    for raw in args.into_iter().skip(1) {
        let os: std::ffi::OsString = raw.into();
        let s = os.to_string_lossy();
        if s == "--new-window" {
            force_new_window = true;
        } else if let Some(loc) = s.strip_prefix("--loc=") {
            if !loc.is_empty() {
                initial_virtual = Some(loc.to_ascii_lowercase());
            }
        } else if initial_path.is_none() && !s.starts_with("--") {
            initial_path = Some(PathBuf::from(os));
        }
    }
    (initial_path, force_new_window, initial_virtual)
}

/// Format a length-checked newline-terminated IPC frame (`FOCUS\n` or `OPEN\t<path>\n`).
/// Returns `None` if the encoded frame would exceed [`MAX_IPC_FRAME_BYTES`].
pub(crate) fn encode_ipc_message(path: Option<&Path>) -> Option<Vec<u8>> {
    let bytes = match path {
        Some(p) => {
            let clean = p.to_string_lossy().replace(['\r', '\n', '\t'], "");
            format!("OPEN\t{clean}\n").into_bytes()
        }
        None => b"FOCUS\n".to_vec(),
    };
    (bytes.len() <= MAX_IPC_FRAME_BYTES).then_some(bytes)
}

/// Decode a complete newline-terminated IPC frame; rejects truncated/incomplete frames without `\n`.
pub(crate) fn decode_ipc_message(raw: &[u8]) -> Option<IpcCommand> {
    let nl = raw.iter().position(|&b| b == b'\n')?;
    let line = std::str::from_utf8(&raw[..nl]).ok()?.trim_end_matches('\r');
    if line == "FOCUS" {
        return Some(IpcCommand::OpenPath(None));
    }
    if let Some(rest) = line.strip_prefix("OPEN\t") {
        let trimmed = rest.trim();
        if !trimmed.is_empty() {
            return Some(IpcCommand::OpenPath(Some(PathBuf::from(trimmed))));
        }
        return Some(IpcCommand::OpenPath(None));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn parses_cli_flags_and_rejects_truncated_or_oversized_ipc_frames() {
        let (p, nw, loc) = parse_startup_args(["rs-explorer.exe", "--new-window", r"C:\Windows"]);
        assert_eq!(p, Some(PathBuf::from(r"C:\Windows")));
        assert!(nw);
        assert_eq!(loc, None);

        let (p2, nw2, loc2) =
            parse_startup_args(["rs-explorer.exe", "--new-window", "--loc=this_pc"]);
        assert_eq!(p2, None);
        assert!(nw2);
        assert_eq!(loc2.as_deref(), Some("this_pc"));

        // Truncated frame without newline must be rejected so long paths never mutate silently.
        assert_eq!(decode_ipc_message(b"OPEN\tC:\\Windows"), None);
        assert_eq!(
            decode_ipc_message(b"OPEN\tC:\\Windows\n"),
            Some(IpcCommand::OpenPath(Some(PathBuf::from(r"C:\Windows"))))
        );
        let huge = PathBuf::from("a".repeat(MAX_IPC_FRAME_BYTES + 16));
        assert!(encode_ipc_message(Some(&huge)).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn named_pipe_elects_single_primary_and_acks_end_to_end() {
        let pipe = format!(r"\\.\pipe\rs-explorer-test-{}", std::process::id());
        let server = IpcServer::start_named(pipe.clone()).expect("primary server must bind");
        // Second primary election on the same pipe must fail atomically (`FILE_FLAG_FIRST_PIPE_INSTANCE`).
        assert!(IpcServer::start_named(pipe.clone()).is_none());

        assert!(pipe::try_forward_to_pipe(&pipe, None));
        let cmd1 = server
            .receiver()
            .recv_timeout(Duration::from_secs(2))
            .expect("recv focus");
        assert_eq!(cmd1, IpcCommand::OpenPath(None));

        let target = PathBuf::from(r"C:\Windows\System32\测试路径");
        assert!(pipe::try_forward_to_pipe(&pipe, Some(&target)));
        let cmd2 = server
            .receiver()
            .recv_timeout(Duration::from_secs(2))
            .expect("recv path");
        assert_eq!(cmd2, IpcCommand::OpenPath(Some(target)));

        // Drop must stop listener promptly without blocking.
        drop(server);
    }
}
