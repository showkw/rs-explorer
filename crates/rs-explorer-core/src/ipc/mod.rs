pub mod autostart;
mod pipe;
pub mod win_e;
pub mod win_sec;
mod win_sec_acl;

use std::path::{Path, PathBuf};

pub use pipe::{
    IpcServer, default_pipe_name, try_forward_command_to_pipe,
    try_forward_command_to_running_instance, try_forward_to_pipe, try_forward_to_running_instance,
};

pub(crate) const MAX_IPC_FRAME_BYTES: usize = 32 * 1024;
pub(crate) const IPC_ACK_FRAME: &[u8] = b"OK\n";

/// Command forwarded from a secondary `rs-explorer.exe` invocation to the running primary host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    /// Bring the existing window to foreground and optionally open `path` in a new tab.
    OpenPath(Option<PathBuf>),
    /// Open a brand-new top-level window inside the primary process (native Win11 single-process
    /// multi-window model: <15 ms open, shared RAM search index, taskbar window stacking).
    NewWindow {
        path: Option<PathBuf>,
        virtual_loc: Option<String>,
    },
}

/// Structured startup CLI options parsed from `std::env::args_os()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartupArgs {
    pub initial_path: Option<PathBuf>,
    pub force_new_window: bool,
    pub separate_process: bool,
    pub start_in_background: bool,
    pub initial_virtual: Option<String>,
    /// Verified `(retiring_pid, creation_filetime)` passed across atomic portable OTA handoff.
    pub post_ota_wait: Option<(u32, u64)>,
}

/// Parse startup CLI arguments cleanly into [`StartupArgs`].
///
/// Recognized flags:
/// - `--new-window`: open a dedicated window (in-process via primary IPC when running).
/// - `--separate-process`: bypass IPC and run in a dedicated OS process (like Windows Folder
///   Options "Launch folder windows in a separate process").
/// - `--loc=home|this_pc|network|linux`: open directly at a virtual Windows Explorer location.
#[must_use]
pub fn parse_startup_args_ext<I, S>(args: I) -> StartupArgs
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString>,
{
    let mut out = StartupArgs::default();
    for raw in args.into_iter().skip(1) {
        let os: std::ffi::OsString = raw.into();
        let s = os.to_string_lossy();
        if s == "--new-window" {
            out.force_new_window = true;
        } else if s == "--separate-process" {
            out.separate_process = true;
        } else if s == "--background" {
            out.start_in_background = true;
        } else if let Some(loc) = s.strip_prefix("--loc=") {
            let low = loc.to_ascii_lowercase();
            if is_allowed_virtual_loc(&low) {
                out.initial_virtual = Some(low);
            }
        } else if let Some(raw_wait) = s.strip_prefix(crate::updater::POST_OTA_WAIT_ARG_PREFIX) {
            if let Some((pid_s, ft_s)) = raw_wait.trim().split_once(':')
                && let (Ok(pid), Ok(ft)) = (pid_s.parse::<u32>(), ft_s.parse::<u64>())
                && pid > 0
                && ft > 0
            {
                out.post_ota_wait = Some((pid, ft));
            }
        } else if out.initial_path.is_none() && !s.starts_with("--") {
            out.initial_path = Some(PathBuf::from(os));
        }
    }
    out
}

/// Parse startup CLI arguments cleanly into `(initial_path, force_new_window, initial_virtual)`.
#[must_use]
pub fn parse_startup_args<I, S>(args: I) -> (Option<PathBuf>, bool, Option<String>)
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString>,
{
    let parsed = parse_startup_args_ext(args);
    (
        parsed.initial_path,
        parsed.force_new_window,
        parsed.initial_virtual,
    )
}

#[must_use]
fn is_allowed_virtual_loc(loc: &str) -> bool {
    matches!(loc, "home" | "this_pc" | "network" | "linux")
}

/// Format a length-checked newline-terminated IPC frame (`FOCUS\n`, `OPEN\t<path>\n`,
/// `NEWWIN\n`, `NEWWIN\t<path>\n`, or `NEWLOC\t<vloc>\n`).
pub(crate) fn encode_ipc_command(cmd: &IpcCommand) -> Option<Vec<u8>> {
    let bytes = match cmd {
        IpcCommand::OpenPath(Some(p)) => {
            let clean = p.to_string_lossy().replace(['\r', '\n', '\t'], "");
            format!("OPEN\t{clean}\n").into_bytes()
        }
        IpcCommand::OpenPath(None) => b"FOCUS\n".to_vec(),
        IpcCommand::NewWindow {
            path: Some(p),
            virtual_loc: _,
        } => {
            let clean = p.to_string_lossy().replace(['\r', '\n', '\t'], "");
            format!("NEWWIN\t{clean}\n").into_bytes()
        }
        IpcCommand::NewWindow {
            path: None,
            virtual_loc: Some(loc),
        } => {
            let low = loc.trim().to_ascii_lowercase();
            if !is_allowed_virtual_loc(&low) {
                return None;
            }
            format!("NEWLOC\t{low}\n").into_bytes()
        }
        IpcCommand::NewWindow {
            path: None,
            virtual_loc: None,
        } => b"NEWWIN\n".to_vec(),
    };
    (bytes.len() <= MAX_IPC_FRAME_BYTES).then_some(bytes)
}

/// Format a legacy open/focus IPC frame (`FOCUS\n` or `OPEN\t<path>\n`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn encode_ipc_message(path: Option<&Path>) -> Option<Vec<u8>> {
    encode_ipc_command(&IpcCommand::OpenPath(path.map(Path::to_path_buf)))
}

/// Decode a complete newline-terminated IPC frame; rejects truncated/incomplete frames without `\n`.
pub(crate) fn decode_ipc_message(raw: &[u8]) -> Option<IpcCommand> {
    let nl = raw.iter().position(|&b| b == b'\n')?;
    let line = std::str::from_utf8(&raw[..nl]).ok()?.trim_end_matches('\r');
    if line == "FOCUS" {
        return Some(IpcCommand::OpenPath(None));
    }
    if line == "NEWWIN" {
        return Some(IpcCommand::NewWindow {
            path: None,
            virtual_loc: None,
        });
    }
    if let Some(rest) = line.strip_prefix("OPEN\t") {
        let trimmed = rest.trim();
        if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return None;
        }
        if !trimmed.is_empty() {
            return Some(IpcCommand::OpenPath(Some(PathBuf::from(trimmed))));
        }
        return Some(IpcCommand::OpenPath(None));
    }
    if let Some(rest) = line.strip_prefix("NEWWIN\t") {
        let trimmed = rest.trim();
        if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return None;
        }
        return Some(IpcCommand::NewWindow {
            path: (!trimmed.is_empty()).then(|| PathBuf::from(trimmed)),
            virtual_loc: None,
        });
    }
    if let Some(rest) = line.strip_prefix("NEWLOC\t") {
        let low = rest.trim().to_ascii_lowercase();
        if is_allowed_virtual_loc(&low) {
            return Some(IpcCommand::NewWindow {
                path: None,
                virtual_loc: Some(low),
            });
        }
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

        let ext = parse_startup_args_ext([
            "rs-explorer.exe",
            "--separate-process",
            "--background",
            "--loc=linux",
            r"D:\Work",
        ]);
        assert!(ext.separate_process);
        assert!(ext.start_in_background);
        assert_eq!(ext.initial_virtual.as_deref(), Some("linux"));
        assert_eq!(ext.initial_path, Some(PathBuf::from(r"D:\Work")));

        assert_eq!(
            decode_ipc_message(b"NEWWIN\n"),
            Some(IpcCommand::NewWindow {
                path: None,
                virtual_loc: None
            })
        );
        assert_eq!(
            decode_ipc_message(b"NEWWIN\tC:\\Windows\n"),
            Some(IpcCommand::NewWindow {
                path: Some(PathBuf::from(r"C:\Windows")),
                virtual_loc: None
            })
        );
        assert_eq!(
            decode_ipc_message(b"NEWLOC\tthis_pc\n"),
            Some(IpcCommand::NewWindow {
                path: None,
                virtual_loc: Some("this_pc".to_string())
            })
        );
        assert_eq!(decode_ipc_message(b"NEWLOC\tsettings_evil\n"), None);
        assert_eq!(decode_ipc_message(b"OPEN\tC:\\bad\0path\n"), None);
        assert_eq!(decode_ipc_message(b"NEWWIN\tC:\\bad\x1bpath\n"), None);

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
        assert_eq!(cmd2, IpcCommand::OpenPath(Some(target.clone())));

        let nw_cmd = IpcCommand::NewWindow {
            path: Some(target),
            virtual_loc: None,
        };
        assert!(pipe::try_forward_command_to_pipe(&pipe, &nw_cmd));
        let cmd3 = server
            .receiver()
            .recv_timeout(Duration::from_secs(2))
            .expect("recv new window");
        assert_eq!(cmd3, nw_cmd);

        // Drop must stop listener promptly without blocking.
        drop(server);
    }
}
