use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use gpui::{
    AnyWindowHandle, App, Bounds, Global, QuitMode, TitlebarOptions, WeakEntity,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use rs_explorer_core::config::{AppConfig, default_config_path};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::ipc::{IpcCommand, IpcServer};
use rs_explorer_core::skin::{BackdropKind, ThemeSkin, default_themes_dir, windows11_native_skin};
use rs_explorer_shell::{APP_USER_MODEL_ID, SystemTrayHost};
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;

pub(crate) use super::tray_host::{defer_host_locale_sync, host_has_tray, set_host_keep_in_tray};
use super::tray_host::{spawn_host_tray_router, spawn_tray_async};

const CASCADE_OFFSET_PX: f32 = 28.0;
const CASCADE_WRAP_STEPS: u32 = 8;
const MAX_HOST_WINDOWS: usize = 16;

pub(crate) type OnWindowOpened = Box<dyn FnOnce(&mut App) + 'static>;

fn cached_config_slot() -> &'static Mutex<Option<AppConfig>> {
    static SLOT: OnceLock<Mutex<Option<AppConfig>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn cached_skins_slot() -> &'static Mutex<Option<Vec<ThemeSkin>>> {
    static SLOT: OnceLock<Mutex<Option<Vec<ThemeSkin>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

/// Merge a window's config snapshot with process-wide shared host fields (such as
/// `single_instance`), cache it in RAM for zero-I/O new windows, and return the merged copy for
/// serialized background persistence so sibling windows never overwrite each other's host toggle.
pub(crate) fn merge_and_cache_config(cfg: &AppConfig) -> AppConfig {
    let mut slot = cached_config_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut merged = cfg.clone();
    if let Some(ref prev) = *slot {
        merged.single_instance = prev.single_instance;
        merged.keep_in_tray = prev.keep_in_tray;
        merged.auto_check_updates = prev.auto_check_updates;
        merged.skipped_update_version = prev.skipped_update_version.clone();
        merged.launch_count = merged.launch_count.max(prev.launch_count);
        merged.star_prompt_dismissed = merged.star_prompt_dismissed || prev.star_prompt_dismissed;
        merged.star_prompt_snooze_until = merged
            .star_prompt_snooze_until
            .max(prev.star_prompt_snooze_until);
    }
    *slot = Some(merged.clone());
    merged
}

/// Sync OTA preference fields across cached config and all open sibling windows.
pub(crate) fn sync_host_ota_prefs(
    auto_check_updates: bool,
    skipped_update_version: Option<String>,
    caller_id: gpui::EntityId,
    cx: &mut App,
) {
    {
        let mut slot = cached_config_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cfg) = *slot {
            cfg.auto_check_updates = auto_check_updates;
            cfg.skipped_update_version = skipped_update_version.clone();
        }
    }
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let entities: Vec<_> = {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        host.windows
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .filter(|e| e.entity_id() != caller_id)
            .collect()
    };
    for entity in entities {
        let skipped = skipped_update_version.clone();
        entity.update(cx, |app, cx| {
            app.config.auto_check_updates = auto_check_updates;
            app.config.skipped_update_version = skipped;
            cx.notify();
        });
    }
}

/// Sync Star prompt dismissal/snooze state across cached config and all open sibling windows.
pub(crate) fn sync_host_star_state(
    dismissed: bool,
    snooze_until: u32,
    caller_id: gpui::EntityId,
    cx: &mut App,
) {
    {
        let mut slot = cached_config_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cfg) = *slot {
            cfg.star_prompt_dismissed |= dismissed;
            cfg.star_prompt_snooze_until = cfg.star_prompt_snooze_until.max(snooze_until);
        }
    }
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let entities: Vec<_> = {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        host.windows
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .filter(|e| e.entity_id() != caller_id)
            .collect()
    };
    for entity in entities {
        entity.update(cx, |app, cx| {
            app.config.star_prompt_dismissed |= dismissed;
            app.config.star_prompt_snooze_until =
                app.config.star_prompt_snooze_until.max(snooze_until);
            app.integrations.star_banner_dismissed_session = true;
            cx.notify();
        });
    }
}

/// Gracefully tear down tray/IPC handles and exit GPUI so an OTA installer or swapped portable
/// executable can immediately complete the upgrade.
pub(crate) fn quit_app_for_ota(cx: &mut App) {
    if cx.has_global::<WindowHostGlobal>() {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.tray_rev = host.tray_rev.wrapping_add(1);
        host.tray_host = None;
        host.ipc_server = None;
    }
    cx.set_quit_mode(QuitMode::LastWindowClosed);
    cx.quit();
}

/// Update in-memory cached config directly (used on cold init and explicit host toggle).
pub(crate) fn cache_latest_config(cfg: &AppConfig) {
    *cached_config_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(cfg.clone());
}

/// Update in-memory cached skins loaded on the background thread (ZERO UI-thread disk I/O).
pub(crate) fn cache_latest_skins(skins: &[ThemeSkin]) {
    *cached_skins_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(skins.to_vec());
}

pub(crate) fn update_cached_keep_in_tray(enabled: bool) {
    let mut slot = cached_config_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(ref mut cfg) = *slot {
        cfg.keep_in_tray = enabled;
    }
}

/// Process-wide host managing single-process multi-window lifecycle and the primary Named Pipe
/// IPC listener (mirrors native Windows 11 `explorer.exe`: closing Window 1 never drops IPC
/// while Window 2+ remain open, bounded to `MAX_HOST_WINDOWS` to prevent IPC DoS).
pub(crate) struct WindowHostGlobal {
    pub(crate) ipc_server: Option<IpcServer>,
    pub(crate) tray_host: Option<SystemTrayHost>,
    pub(crate) allow_ipc_host: bool,
    pub(crate) windows: Vec<(AnyWindowHandle, WeakEntity<ExplorerApp>)>,
    pub(crate) in_flight_opens: usize,
    cascade_step: u32,
    single_instance: bool,
    pub(crate) keep_in_tray: bool,
    pub(crate) tray_rev: u64,
    config_path: PathBuf,
    themes_dir: PathBuf,
}

impl Global for WindowHostGlobal {}

/// Initialize the App-level multi-window host, IPC listener, and optional System Tray resident mode.
/// Accepts an optional `premounted_tray` (built pre-UI for `--background` boot); for normal launches,
/// mounts the tray asynchronously off the UI thread so startup never blocks on Shell/Explorer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn init_window_host(
    ipc_server: Option<IpcServer>,
    premounted_tray: Option<SystemTrayHost>,
    allow_ipc_host: bool,
    config_path: PathBuf,
    config: &AppConfig,
    themes_dir: PathBuf,
    skins: &[ThemeSkin],
    cx: &mut App,
) {
    cache_latest_config(config);
    cache_latest_skins(skins);
    let rx = ipc_server.as_ref().map(|s| s.receiver().clone());
    let tray_rx = premounted_tray.as_ref().map(|t| t.receiver().clone());
    let defer_tray = premounted_tray.is_none() && allow_ipc_host && config.keep_in_tray;
    cx.set_quit_mode(if premounted_tray.is_some() {
        QuitMode::Explicit
    } else {
        QuitMode::LastWindowClosed
    });
    cx.set_global(WindowHostGlobal {
        ipc_server,
        tray_host: premounted_tray,
        allow_ipc_host,
        windows: Vec::new(),
        in_flight_opens: 0,
        cascade_step: 0,
        single_instance: config.single_instance,
        keep_in_tray: config.keep_in_tray,
        tray_rev: 0,
        config_path,
        themes_dir,
    });
    if let Some(rx) = rx {
        spawn_host_ipc_router(rx, cx);
    }
    if let Some(tray_rx) = tray_rx {
        spawn_host_tray_router(tray_rx, 0, cx);
    } else if defer_tray {
        spawn_tray_async(cx, false);
    }
}

/// Synchronize the live single-instance toggle across ALL sibling open windows (skipping
/// `caller_id` to avoid GPUI re-entrant `entity.update` panic) while ensuring `--separate-process`
/// instances NEVER usurp the primary IPC Named Pipe.
pub(crate) fn set_host_single_instance(enabled: bool, caller_id: gpui::EntityId, cx: &mut App) {
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let (live_entities, start_rx) = {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.single_instance = enabled;
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        let entities: Vec<_> = host
            .windows
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .filter(|e| e.entity_id() != caller_id)
            .collect();
        let rx = if host.allow_ipc_host
            && host.ipc_server.is_none()
            && std::env::var("RS_EXPLORER_NO_IPC").as_deref() != Ok("1")
            && let Some(server) = IpcServer::start_default()
        {
            let rx = server.receiver().clone();
            host.ipc_server = Some(server);
            Some(rx)
        } else {
            None
        };
        (entities, rx)
    };

    for entity in live_entities {
        entity.update(cx, |app, cx| {
            app.config.single_instance = enabled;
            cx.notify();
        });
    }
    {
        let mut slot = cached_config_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cfg) = *slot {
            cfg.single_instance = enabled;
        }
    }
    if let Some(rx) = start_rx {
        spawn_host_ipc_router(rx, cx);
    }
}

fn spawn_host_ipc_router(rx: crossbeam_channel::Receiver<IpcCommand>, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            let rx_bg = rx.clone();
            let next = cx
                .background_executor()
                .spawn(async move { rx_bg.recv() })
                .await;
            let Ok(cmd) = next else {
                break;
            };
            cx.update(|cx| handle_host_ipc_command(cmd, cx));
        }
    })
    .detach();
}

fn resolve_ipc_target(
    initial_path: Option<PathBuf>,
    initial_virtual: Option<String>,
) -> TabLocation {
    if let Some(path) = initial_path {
        return TabLocation::Directory(path);
    }
    match initial_virtual.as_deref() {
        Some("this_pc") => TabLocation::ThisPc,
        Some("network") => TabLocation::Network,
        Some("linux") => TabLocation::Linux,
        Some("settings") => TabLocation::Settings,
        _ => TabLocation::Home,
    }
}

fn route_open_to_existing_window(target: TabLocation, cx: &mut App) -> bool {
    let target_win = if cx.has_global::<WindowHostGlobal>() {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        host.windows.last().cloned()
    } else {
        None
    };
    if let Some((win_handle, weak_app)) = target_win
        && let Some(entity) = weak_app.upgrade()
    {
        let mut flushed = false;
        let _ = win_handle.update(cx, |_, window, cx| {
            entity.update(cx, |app, cx| {
                app.pending_ipc_opens.push(target.clone());
                app.flush_pending_ipc_opens(window, cx);
                flushed = true;
            });
        });
        if !flushed {
            entity.update(cx, |app, cx| {
                app.pending_ipc_opens.push(target);
                cx.notify();
            });
            let _ = win_handle.update(cx, |_, window, _| window.activate_window());
        }
        return true;
    }
    false
}

fn handle_host_ipc_command(cmd: IpcCommand, cx: &mut App) {
    match cmd {
        IpcCommand::NewWindow { path, virtual_loc } => {
            open_explorer_window(path, virtual_loc, cx);
        }
        IpcCommand::OpenPath(opt_path) => {
            let reuse_tab = cx
                .try_global::<WindowHostGlobal>()
                .is_some_and(|h| h.single_instance);
            let target = resolve_ipc_target(opt_path.clone(), None);
            if reuse_tab && route_open_to_existing_window(target, cx) {
                return;
            }
            open_explorer_window(opt_path, None, cx);
        }
    }
}

/// Open a new independent top-level `rs-explorer` window inside the current process (< 15 ms,
/// zero UI-thread disk I/O, shared RAM search index, cascaded `+28px` offset).
pub(crate) fn open_explorer_window(
    initial_path: Option<PathBuf>,
    initial_virtual: Option<String>,
    cx: &mut App,
) {
    open_explorer_window_then(initial_path, initial_virtual, None, cx);
}

/// Open a new top-level `rs-explorer` window and run `on_opened` strictly after GPUI creates it.
pub(crate) fn open_explorer_window_then(
    initial_path: Option<PathBuf>,
    initial_virtual: Option<String>,
    on_opened: Option<OnWindowOpened>,
    cx: &mut App,
) {
    let (config_path, themes_dir) = cx
        .try_global::<WindowHostGlobal>()
        .map(|h| (h.config_path.clone(), h.themes_dir.clone()))
        .unwrap_or_else(|| (default_config_path(), default_themes_dir()));
    let config = cached_config_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default();
    let skins = cached_skins_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| vec![windows11_native_skin()]);

    open_explorer_window_with_config(
        initial_path,
        initial_virtual,
        config_path,
        config,
        themes_dir,
        skins,
        on_opened,
        cx,
    );
}

/// Open a new top-level `rs-explorer` window for a [`TabLocation`] inside the current process.
pub(crate) fn open_explorer_window_for_location(
    loc: &TabLocation,
    on_opened: Option<OnWindowOpened>,
    cx: &mut App,
) {
    match loc {
        TabLocation::Directory(dir) => {
            open_explorer_window_then(Some(dir.clone()), None, on_opened, cx);
        }
        TabLocation::ThisPc => {
            open_explorer_window_then(None, Some("this_pc".to_string()), on_opened, cx);
        }
        TabLocation::Network => {
            open_explorer_window_then(None, Some("network".to_string()), on_opened, cx);
        }
        TabLocation::Linux => {
            open_explorer_window_then(None, Some("linux".to_string()), on_opened, cx);
        }
        TabLocation::Home | TabLocation::Settings => {
            open_explorer_window_then(None, Some("home".to_string()), on_opened, cx);
        }
    }
}

/// Open a top-level `rs-explorer` window using RAM-cached config & skins (zero UI-thread I/O)
/// and enforce `MAX_HOST_WINDOWS` to block runaway GPU/handle exhaustion.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_explorer_window_with_config(
    initial_path: Option<PathBuf>,
    initial_virtual: Option<String>,
    config_path: PathBuf,
    config: AppConfig,
    themes_dir: PathBuf,
    skins: Vec<ThemeSkin>,
    on_opened: Option<OnWindowOpened>,
    cx: &mut App,
) {
    let (live_count, step, over_cap) = if cx.has_global::<WindowHostGlobal>() {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        let count = host.windows.len();
        if count.saturating_add(host.in_flight_opens) >= MAX_HOST_WINDOWS {
            (count, 0, true)
        } else {
            host.in_flight_opens = host.in_flight_opens.saturating_add(1);
            let cur_step = if count == 0 {
                0
            } else {
                host.cascade_step = (host.cascade_step + 1) % CASCADE_WRAP_STEPS;
                host.cascade_step.max(1)
            };
            (count, cur_step, false)
        }
    } else {
        (0, 0, false)
    };

    if over_cap {
        let target = resolve_ipc_target(initial_path, initial_virtual);
        // Defer outside any active GPUI entity/window borrow (e.g. Ctrl+N on the 16th window).
        cx.spawn(async move |cx| {
            cx.update(|cx| {
                let _ = route_open_to_existing_window(target, cx);
            });
        })
        .detach();
        return;
    }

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
    let offset = (step as f32) * CASCADE_OFFSET_PX;
    let restore_bounds = match (config.window_x, config.window_y) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
            let candidate = Bounds::new(
                point(px(x + offset), px(y + offset)),
                size(px(init_w), px(init_h)),
            );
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
        _ => {
            let mut centered = Bounds::centered(None, size(px(init_w), px(init_h)), cx);
            if offset > 0.0 {
                centered.origin.x += px(offset);
                centered.origin.y += px(offset);
            }
            centered
        }
    };
    let window_bounds = if live_count == 0 && config.window_maximized {
        WindowBounds::Maximized(restore_bounds)
    } else {
        WindowBounds::Windowed(restore_bounds)
    };

    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        window_min_size: Some(size(px(760.0), px(480.0))),
        titlebar: Some(TitlebarOptions {
            title: Some(current_strings().app_display_name.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_background,
        app_id: Some(APP_USER_MODEL_ID.to_string()),
        ..Default::default()
    };

    let open_task = cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            ExplorerApp::new(
                initial_path,
                initial_virtual,
                config_path,
                config,
                themes_dir,
                skins,
                window,
                cx,
            )
        })
    });
    cx.spawn(async move |cx| {
        let res = open_task.await;
        cx.update(|cx| {
            if cx.has_global::<WindowHostGlobal>() {
                let host = cx.global_mut::<WindowHostGlobal>();
                host.in_flight_opens = host.in_flight_opens.saturating_sub(1);
            }
            match res {
                Ok(handle) => {
                    let any_handle: AnyWindowHandle = handle.into();
                    if let Ok(entity) = handle.entity(cx)
                        && cx.has_global::<WindowHostGlobal>()
                    {
                        cx.global_mut::<WindowHostGlobal>()
                            .windows
                            .push((any_handle, entity.downgrade()));
                    }
                    if let Some(cb) = on_opened {
                        cb(cx);
                    }
                }
                Err(err) => {
                    log::error!("Failed to open rs-explorer window: {err}");
                }
            }
        });
    })
    .detach();
}
