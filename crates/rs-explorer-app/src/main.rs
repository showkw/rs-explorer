#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod explorer_ops;
mod explorer_view;
mod file_list;
mod icon_cache;
mod input;
mod search_ui;
mod settings_ui;
mod sidebar;
mod statusbar;
mod theme;
mod titlebar;
mod toolbar;
mod views;

use gpui::App;
use gpui_platform::application;
use rs_explorer_core::config::{
    default_config_path, enqueue_config_save, load_or_inherit_config_from,
};
use rs_explorer_core::i18n::{UiLocale, set_runtime_locale};
use rs_explorer_core::ipc::{
    IpcCommand, IpcServer, parse_startup_args_ext, try_forward_command_to_running_instance,
};
use rs_explorer_core::skin::{default_themes_dir, load_all_skins};

use crate::actions::bind_keys;
use crate::actions::window_host::{
    host_has_tray, init_window_host, open_explorer_window_with_config,
};

fn main() {
    // Out-of-process crash-isolated thumbnail worker (`current_exe --shellguard`):
    // exit immediately before initializing GPUI, D3D11, or logging.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == rs_explorer_shell::SHELLGUARD_ARG)
    {
        std::process::exit(rs_explorer_shell::run_shellguard_worker());
    }

    // Pin this process to `rs-explorer`'s dedicated AppUserModelID BEFORE creating any window
    // so Windows 11 groups multi-window previews cleanly and attaches our custom Jump List.
    rs_explorer_shell::set_app_user_model_id();

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut args = parse_startup_args_ext(std::env::args_os());
    // When relaunched right after an atomic portable OTA swap, verify & wait for the retiring
    // PID to release the Named Pipe, then clean up ONLY our dedicated `.rs-explorer-ota.old`.
    if let Some((old_pid, creation_ft)) = args.post_ota_wait {
        rs_explorer_core::updater::complete_post_ota_handoff(old_pid, creation_ft);
    }
    // Pre-warm InstallMode cache off the UI thread so render frames perform ZERO registry/FS I/O.
    let _ = std::thread::Builder::new()
        .name("rs-explorer-ota-mode".to_string())
        .spawn(|| {
            let _ = rs_explorer_core::updater::detect_current_install_mode();
        });
    // Resolve relative CLI paths (e.g. `rs-explorer.exe --new-window .`) against the caller's
    // working directory BEFORE forwarding over Named Pipe IPC to the primary host process.
    if let Some(ref p) = args.initial_path
        && p.is_relative()
        && let Ok(cwd) = std::env::current_dir()
    {
        args.initial_path = Some(cwd.join(p));
    }
    let config_path = default_config_path();
    let mut config = load_or_inherit_config_from(&config_path);
    let ipc_disabled = std::env::var("RS_EXPLORER_NO_IPC").as_deref() == Ok("1");
    let use_shared_host = !ipc_disabled && !args.separate_process;

    // Native Windows 11 single-process multi-window election via `FILE_FLAG_FIRST_PIPE_INSTANCE`:
    // - First launch owns the primary Named Pipe host and spawns windows in-process (<15 ms).
    // - Re-launching bare `rs-explorer.exe` (Middle-click / Shift+click taskbar, Right-click
    //   taskbar -> `rs-explorer`, shortcut) or `--new-window` opens a brand-new window inside the
    //   primary host (shared RAM search index, zero duplicate GPU context).
    // - External `<path>` opens reuse a tab when `config.single_instance` is enabled, or open a
    //   new window when disabled. Passing `--separate-process` launches an isolated OS process.
    let ipc_server = if use_shared_host {
        match IpcServer::start_default() {
            Some(server) => Some(server),
            None => {
                // Silent Windows login `--background` launch should never pop up an extra window
                // if a primary resident instance is already running.
                if args.start_in_background
                    && args.initial_path.is_none()
                    && args.initial_virtual.is_none()
                {
                    return;
                }
                let want_new_window = args.force_new_window
                    || !config.single_instance
                    || args.initial_virtual.is_some()
                    || args.initial_path.is_none();
                let cmd = if want_new_window {
                    IpcCommand::NewWindow {
                        path: args.initial_path.clone(),
                        virtual_loc: args.initial_virtual.clone(),
                    }
                } else {
                    IpcCommand::OpenPath(args.initial_path.clone())
                };
                if try_forward_command_to_running_instance(&cmd) {
                    return;
                }
                None
            }
        }
    } else {
        None
    };

    if ipc_server.is_some() && !args.start_in_background {
        config.launch_count = config.launch_count.saturating_add(1);
        enqueue_config_save(config_path.clone(), config.clone());
    }

    if let Some(ref lang_tag) = config.language {
        set_runtime_locale(Some(UiLocale::from_tag(lang_tag)));
    }
    let themes_dir = default_themes_dir();
    let skins = load_all_skins(&themes_dir);
    // For silent `--background` Windows sign-in boot, mount the tray icon BEFORE entering GPUI
    // so we know for certain `NIM_ADD` succeeded before deciding whether to skip the first window.
    let premounted_tray = if args.start_in_background
        && args.initial_path.is_none()
        && args.initial_virtual.is_none()
        && use_shared_host
        && config.keep_in_tray
    {
        rs_explorer_shell::SystemTrayHost::spawn(crate::actions::tray_host::current_tray_labels())
    } else {
        None
    };

    application().run(move |cx: &mut App| {
        bind_keys(cx);
        init_window_host(
            ipc_server,
            premounted_tray,
            use_shared_host,
            config_path.clone(),
            &config,
            themes_dir.clone(),
            &skins,
            cx,
        );
        let silent_boot = args.start_in_background
            && args.initial_path.is_none()
            && args.initial_virtual.is_none()
            && host_has_tray(cx);
        if !silent_boot {
            open_explorer_window_with_config(
                args.initial_path,
                args.initial_virtual,
                config_path,
                config,
                themes_dir,
                skins,
                None,
                cx,
            );
        }
    });

    // Window is already closed; await tray NIM_DELETE cleanup, flush coalesced config saves,
    // shut down the isolated thumbnail sandbox, and wait for in-flight transfers/mutations.
    rs_explorer_shell::wait_for_tray_shutdown(std::time::Duration::from_secs(2));
    rs_explorer_core::config::flush_pending_config_saves(std::time::Duration::from_secs(5));
    crate::explorer_ops::preview_ops::shutdown_shellguard();
    rs_explorer_core::transfer::wait_for_in_flight_transfers(std::time::Duration::from_secs(5));
    rs_explorer_shell::wait_for_in_flight_mutations(std::time::Duration::from_secs(30));
}
