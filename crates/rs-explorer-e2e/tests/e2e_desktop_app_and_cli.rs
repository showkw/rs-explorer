use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use rs_explorer_e2e::{
    find_workspace_binary, post_wm_close, query_process_working_set_bytes, spawn_desktop_app,
    spawn_desktop_app_custom, wait_for_window_title,
};
use tempfile::tempdir;

/// RAII guard guaranteeing spawned GUI child processes are terminated & reaped on panic.
struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn as_mut(&mut self) -> &mut Child {
        self.0.as_mut().expect("child still owned")
    }

    fn wait_exit(mut self, timeout: Duration) -> std::process::ExitStatus {
        let mut child = self.0.take().expect("child still owned");
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                return status;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("rs-explorer.exe did not exit cleanly within {timeout:?} after WM_CLOSE");
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// E2E #7: Real compiled `rs-explorer.exe` GUI process lifecycle — launch into a sandbox folder,
/// verify real Win32 top-level window creation & exact folder title, measure resident memory,
/// send graceful `WM_CLOSE`, and assert clean exit status 0; also test unreachable startup path
/// auto-fallback without hanging or crashing.
#[test]
fn e2e_real_desktop_app_window_memory_fallback_and_graceful_close() {
    if std::env::var("RS_EXPLORER_SKIP_GUI_E2E").as_deref() == Ok("1") {
        eprintln!("[e2e-gui] skipped via RS_EXPLORER_SKIP_GUI_E2E=1");
        return;
    }

    let exe = find_workspace_binary("rs-explorer")
        .expect("rs-explorer.exe must be compiled (run `cargo quick-app` or `cargo build -p rs-explorer-app`)");

    // Case A: Launch directly into a freshly created sandbox directory with isolated APPDATA.
    let sandbox = tempdir().expect("sandbox tempdir");
    let isolated_appdata = sandbox.path().join("appdata");
    fs::create_dir(&isolated_appdata).expect("mkdir appdata");
    let target_dir = sandbox.path().join("E2E_RealWindow_Folder");
    fs::create_dir(&target_dir).expect("mkdir target");
    fs::write(target_dir.join("测试文档.txt"), b"hello gpui").expect("write test file");

    let app_name = rs_explorer_core::i18n::current_strings().app_display_name;
    let launch_start = Instant::now();
    let mut child = ChildGuard::new(
        spawn_desktop_app(&exe, &target_dir, &isolated_appdata).expect("spawn rs-explorer.exe"),
    );
    let expected_case_a = format!("E2E_RealWindow_Folder - {app_name}");
    let win = wait_for_window_title(child.as_mut(), &expected_case_a, Duration::from_secs(12))
        .expect("Desktop GUI launch failed");
    let startup_ms = launch_start.elapsed().as_millis();

    let working_set_mb = query_process_working_set_bytes(child.as_mut().id())
        .map(|b| b as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0);
    eprintln!(
        "[e2e-gui] window='{}' hwnd=0x{:X} ready_in={}ms working_set={:.1}MB",
        win.title, win.hwnd, startup_ms, working_set_mb
    );
    assert!(
        working_set_mb > 0.0 && working_set_mb < 400.0,
        "unexpected working set memory: {working_set_mb:.1}MB"
    );

    // Wait briefly for background workers to materialize config & skin template in isolated APPDATA.
    let cfg_file = isolated_appdata.join("rs-explorer").join("config.json");
    let skin_tpl = isolated_appdata
        .join("rs-explorer")
        .join("themes")
        .join("windows11-native.example.json");
    let artifact_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < artifact_deadline && !(cfg_file.is_file() && skin_tpl.is_file()) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        cfg_file.is_file(),
        "app must atomically persist config.json off UI thread"
    );
    assert!(
        skin_tpl.is_file(),
        "app must export reference skin template off UI thread"
    );

    assert!(post_wm_close(win.hwnd), "posting WM_CLOSE must succeed");
    let status = child.wait_exit(Duration::from_secs(8));
    assert!(status.success(), "expected clean exit code 0, got {status}");

    // Case B: Unreachable / nonexistent startup path must open without hanging and asynchronously
    // fall back to the default local home directory (updating window title to the fallback folder).
    let expected_fallback_title = {
        let fallback_dir = rs_explorer_core::fs_win::default_start_directory();
        let name = fallback_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_dir.to_string_lossy().into_owned());
        format!("{name} - {app_name}")
    };
    let bad_path = PathBuf::from(r"Z:\__rs_explorer_e2e_unreachable_path__");
    let mut child2 = ChildGuard::new(
        spawn_desktop_app(&exe, &bad_path, &isolated_appdata).expect("spawn fallback test"),
    );
    let win2 = wait_for_window_title(
        child2.as_mut(),
        &expected_fallback_title,
        Duration::from_secs(12),
    )
    .expect("Fallback GUI launch did not transition title");
    eprintln!("[e2e-gui-fallback] window='{}'", win2.title);
    assert!(post_wm_close(win2.hwnd));
    let status2 = child2.wait_exit(Duration::from_secs(8));
    assert!(status2.success(), "fallback process exit status={status2}");

    // Case C: Default no-argument launch opens native Home/This PC view matching Windows LaunchTo
    // preference and localized to the active OS language.
    let launch_to_this_pc =
        rs_explorer_core::win_profile::read_windows_explorer_prefs().launch_to_this_pc;
    let cases = if launch_to_this_pc {
        [
            ("en-US", "This PC - RS File Explorer"),
            ("zh-CN", "此电脑 - RS 文件资源管理器"),
        ]
    } else {
        [
            ("en-US", "Home - RS File Explorer"),
            ("zh-CN", "主文件夹 - RS 文件资源管理器"),
        ]
    };
    for (lang, expected_title) in cases {
        let mut child_home = ChildGuard::new(
            spawn_desktop_app_custom(&exe, None, &isolated_appdata, Some(lang))
                .expect("spawn localized home window"),
        );
        let win_home =
            wait_for_window_title(child_home.as_mut(), expected_title, Duration::from_secs(12))
                .expect("localized Home launch failed");
        eprintln!("[e2e-gui-home] lang={lang} window='{}'", win_home.title);
        assert!(post_wm_close(win_home.hwnd));
        let st = child_home.wait_exit(Duration::from_secs(8));
        assert!(st.success(), "home process lang={lang} exit status={st}");
    }
}

/// E2E #8: Real compiled `bench-probe.exe` CLI end-to-end verification.
#[test]
fn e2e_bench_probe_cli_execution() {
    let probe = find_workspace_binary("bench-probe")
        .expect("bench-probe.exe must be compiled before running E2E");
    let sandbox = tempdir().expect("sandbox");
    for i in 0..50 {
        fs::write(sandbox.path().join(format!("bench_{i}.txt")), b"payload").expect("write");
    }

    let output = Command::new(&probe)
        .arg("--dir")
        .arg(sandbox.path())
        .arg("--synthetic")
        .arg("10000")
        .output()
        .expect("execute bench-probe.exe");

    assert!(
        output.status.success(),
        "bench-probe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("[real-dir]") && stdout.contains("entries=50"));
    assert!(stdout.contains("[synthetic]") && stdout.contains("n=10000"));
    eprintln!("[e2e-bench-probe]\n{stdout}");
}
