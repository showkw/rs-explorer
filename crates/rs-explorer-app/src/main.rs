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

use gpui::{
    App, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions, point,
    prelude::*, px, size,
};
use gpui_platform::application;
use rs_explorer_core::config::{default_config_path, load_or_inherit_config_from};
use rs_explorer_core::i18n::{UiLocale, set_runtime_locale};
use rs_explorer_core::ipc::{IpcServer, parse_startup_args, try_forward_to_running_instance};
use rs_explorer_core::skin::{BackdropKind, default_themes_dir, load_all_skins};

use crate::actions::bind_keys;
use crate::explorer_view::ExplorerApp;

fn main() {
    // Out-of-process crash-isolated thumbnail worker (`current_exe --shellguard`):
    // exit immediately before initializing GPUI, D3D11, or logging.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == rs_explorer_shell::SHELLGUARD_ARG)
    {
        std::process::exit(rs_explorer_shell::run_shellguard_worker());
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let (initial_path, force_new_window, initial_virtual) = parse_startup_args(std::env::args_os());
    let config_path = default_config_path();
    let config = load_or_inherit_config_from(&config_path);
    let ipc_disabled = std::env::var("RS_EXPLORER_NO_IPC").as_deref() == Ok("1");
    let want_primary_ipc = !ipc_disabled && !force_new_window && config.single_instance;
    // Atomic single-instance election via `FILE_FLAG_FIRST_PIPE_INSTANCE`:
    // secondary windows (`--new-window`) NEVER bind the primary pipe, and simultaneous cold starts
    // atomically elect one winner while the loser forwards its path and exits cleanly after ACK.
    let ipc_server = if want_primary_ipc {
        match IpcServer::start_default() {
            Some(server) => Some(server),
            None => {
                if initial_virtual.is_none()
                    && try_forward_to_running_instance(initial_path.as_deref())
                {
                    return;
                }
                None
            }
        }
    } else {
        None
    };
    if let Some(ref lang_tag) = config.language {
        set_runtime_locale(Some(UiLocale::from_tag(lang_tag)));
    }
    let themes_dir = default_themes_dir();
    let skins = load_all_skins(&themes_dir);
    let backdrop = skins
        .iter()
        .find(|s| s.id == config.skin_id)
        .map_or(BackdropKind::MicaAlt, |s| s.backdrop);

    let window_background = match backdrop {
        BackdropKind::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
        BackdropKind::Mica => WindowBackgroundAppearance::MicaBackdrop,
        BackdropKind::Opaque => WindowBackgroundAppearance::Opaque,
    };

    let init_w = config.window_width.clamp(800.0, 2560.0);
    let init_h = config.window_height.clamp(520.0, 1600.0);
    let saved_x = config.window_x;
    let saved_y = config.window_y;
    let start_maximized = config.window_maximized;

    application().run(move |cx: &mut App| {
        bind_keys(cx);

        let restore_bounds = match (saved_x, saved_y) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
                let candidate = Bounds::new(point(px(x), px(y)), size(px(init_w), px(init_h)));
                let on_screen = cx
                    .displays()
                    .iter()
                    .any(|d| d.bounds().intersects(&candidate));
                if on_screen {
                    candidate
                } else {
                    Bounds::centered(None, size(px(init_w), px(init_h)), cx)
                }
            }
            _ => Bounds::centered(None, size(px(init_w), px(init_h)), cx),
        };
        let window_bounds = if start_maximized {
            WindowBounds::Maximized(restore_bounds)
        } else {
            WindowBounds::Windowed(restore_bounds)
        };
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(760.0), px(480.0))),
            titlebar: Some(TitlebarOptions {
                title: Some("rs-explorer".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background,
            app_id: Some("showkw.rs-explorer".to_string()),
            ..Default::default()
        };

        cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                ExplorerApp::new(
                    initial_path,
                    initial_virtual,
                    ipc_server,
                    config_path,
                    config,
                    themes_dir,
                    skins,
                    window,
                    cx,
                )
            })
        })
        .detach_and_log_err(cx);
    });

    // Window is already closed; shut down the isolated thumbnail sandbox and wait cleanly for
    // any in-flight file transfers or shell mutations before process termination.
    crate::explorer_ops::preview_ops::shutdown_shellguard();
    rs_explorer_core::transfer::wait_for_in_flight_transfers(std::time::Duration::from_secs(5));
    rs_explorer_shell::wait_for_in_flight_mutations(std::time::Duration::from_secs(30));
}
