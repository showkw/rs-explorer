//! Hardened Windows system executable resolution and injection-free terminal launch.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ShellError;

/// Resolved, injection-free launch plan for opening a terminal in a target directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLaunchPlan {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub current_dir: PathBuf,
}

/// Resolve a trusted Windows binary strictly under `%SystemRoot%\System32\<rel>` (or
/// `%SystemRoot%\<rel>` for `explorer.exe`). Never falls back to bare executable names or CWD.
#[cfg(windows)]
pub fn resolve_system32_exe(rel: &str) -> Result<PathBuf, ShellError> {
    if rel.is_empty()
        || rel.contains("..")
        || rel.starts_with(['\\', '/'])
        || rel.chars().any(|c| c.is_control() || c == ':')
    {
        return Err(ShellError::Validation(format!(
            "非法的系统工具相对路径: {rel}"
        )));
    }
    let sys32 = rs_explorer_core::ipc::win_sec::windows_system32_dir()
        .ok_or_else(|| ShellError::Windows("无法获取受信任的系统 System32 目录".to_string()))?;
    let candidate = sys32.join(rel);
    if !candidate.is_file() || rs_explorer_core::ipc::win_sec::is_reparse_point_path(&candidate) {
        return Err(ShellError::Windows(format!(
            "无法定位受信任的系统工具: {}",
            candidate.display()
        )));
    }
    Ok(candidate)
}

#[cfg(not(windows))]
pub fn resolve_system32_exe(rel: &str) -> Result<PathBuf, ShellError> {
    Ok(PathBuf::from(rel))
}

/// Resolve a whitelisted Windows applet name (`notepad`, `calc`, `services.msc`, `appwiz.cpl`,
/// `explorer`, etc.) to its trusted absolute path under `%SystemRoot%` so untrusted browsing
/// directories can never hijack execution via CWD lookup.
#[cfg(windows)]
pub fn resolve_windows_applet_path(applet: &str) -> Result<PathBuf, ShellError> {
    let trimmed = applet.trim();
    if trimmed.is_empty()
        || trimmed.contains(['\\', '/', ':', ' '])
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_control)
    {
        return Err(ShellError::Validation(format!(
            "非法的系统工具名称: {trimmed}"
        )));
    }
    let low = trimmed.to_ascii_lowercase();
    let sys_root = rs_explorer_core::ipc::win_sec::windows_root_dir()
        .ok_or_else(|| ShellError::Windows("无法获取受信任的系统 Windows 目录".to_string()))?;

    if low == "explorer" || low == "explorer.exe" {
        let p = sys_root.join("explorer.exe");
        if p.is_file() && !rs_explorer_core::ipc::win_sec::is_reparse_point_path(&p) {
            return Ok(p);
        }
        return Err(ShellError::Windows("无法定位 explorer.exe".to_string()));
    }
    if low == "regedit" || low == "regedit.exe" {
        let p = sys_root.join("regedit.exe");
        if p.is_file() && !rs_explorer_core::ipc::win_sec::is_reparse_point_path(&p) {
            return Ok(p);
        }
    }
    let rel = if low.ends_with(".exe") || low.ends_with(".msc") || low.ends_with(".cpl") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.exe")
    };
    resolve_system32_exe(&rel)
}

#[cfg(not(windows))]
pub fn resolve_windows_applet_path(applet: &str) -> Result<PathBuf, ShellError> {
    Ok(PathBuf::from(applet))
}

#[cfg(windows)]
fn resolve_windows_terminal_exe() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let wt = local_app_data
        .join("Microsoft")
        .join("WindowsApps")
        .join("wt.exe");
    wt.is_file().then_some(wt)
}

/// Build an injection-free terminal launch plan for `dir`.
///
/// Security invariants:
/// - NEVER constructs PowerShell `-Command "Set-Location ..."` scripts (immune to ASCII `'`,
///   Unicode curly quotes `‘’‚‛`, `;`, `#`, `$()`, and backticks).
/// - Uses Windows Terminal ONLY from trusted `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe` AND
///   ONLY when `dir` contains no `;` (which `wt.exe` parses as a subcommand separator) and no
///   control characters.
/// - Always passes `dir` via Win32 `lpCurrentDirectory` (`Command::current_dir`) with absolute
///   `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoExit`.
pub fn build_terminal_launch_plan(dir: &Path) -> Result<TerminalLaunchPlan, ShellError> {
    if !dir.is_dir() {
        return Err(ShellError::Validation("无效的终端工作目录".to_string()));
    }
    let abs_dir = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::fs::canonicalize(dir).map_err(ShellError::Io)?
    };
    let dir_str = abs_dir.to_string_lossy();
    let wt_safe_dir = !dir_str.starts_with('-')
        && !dir_str.contains(';')
        && !dir_str.chars().any(char::is_control);

    #[cfg(windows)]
    if wt_safe_dir && let Some(wt_exe) = resolve_windows_terminal_exe() {
        return Ok(TerminalLaunchPlan {
            program: wt_exe,
            args: vec![OsString::from("-d"), abs_dir.as_os_str().to_os_string()],
            current_dir: abs_dir,
        });
    }

    let ps_exe = resolve_system32_exe(r"WindowsPowerShell\v1.0\powershell.exe")?;
    Ok(TerminalLaunchPlan {
        program: ps_exe,
        args: vec![OsString::from("-NoExit")],
        current_dir: abs_dir,
    })
}

/// Open Windows Terminal or PowerShell rooted in `dir` without any shell string interpolation.
pub fn open_in_terminal(dir: &Path) -> Result<(), ShellError> {
    let plan = build_terminal_launch_plan(dir)?;
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args)
        .current_dir(&plan.current_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        Ok(_) => Ok(()),
        Err(_) => {
            // If Windows Terminal AppExecutionAlias fails to launch, fall back safely to absolute
            // PowerShell with `.current_dir(dir)` (still zero `-Command` interpolation!).
            let ps_exe = resolve_system32_exe(r"WindowsPowerShell\v1.0\powershell.exe")?;
            Command::new(ps_exe)
                .arg("-NoExit")
                .current_dir(dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| ShellError::Windows(format!("启动终端失败: {e}")))?;
            Ok(())
        }
    }
}
