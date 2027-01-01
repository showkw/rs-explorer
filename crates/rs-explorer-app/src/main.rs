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

use std::path::PathBuf;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use gpui_platform::application;
use rs_explorer_core::config::{default_config_path, load_or_inherit_config_from};
use rs_explorer_core::i18n::{UiLocale, set_runtime_locale};
use rs_explorer_core::skin::{BackdropKind, default_themes_dir, load_all_skins};

use crate::actions::bind_keys;
use crate::explorer_view::ExplorerApp;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let config_path = default_config_path();
    let config = load_or_inherit_config_from(&config_path);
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

    application().run(move |cx: &mut App| {
        bind_keys(cx);

        let bounds = Bounds::centered(None, size(px(init_w), px(init_h)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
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

    // Window is already closed; wait cleanly only if an active file mutation is still mid-flight.
    rs_explorer_shell::wait_for_in_flight_mutations(std::time::Duration::from_secs(30));
}
