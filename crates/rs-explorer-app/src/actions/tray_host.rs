use gpui::{App, QuitMode};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_shell::{SystemTrayHost, TrayEvent, TrayLabels};

use crate::explorer_view::ExplorerApp;
use crate::settings_ui::SettingsSection;

use super::window_host::{WindowHostGlobal, open_explorer_window, update_cached_keep_in_tray};

pub(crate) fn current_tray_labels() -> TrayLabels {
    let s = current_strings();
    TrayLabels {
        tooltip: s.app_display_name.to_string(),
        open_window: s.tray_open.to_string(),
        open_this_pc: s.tray_this_pc.to_string(),
        open_settings: s.tray_settings.to_string(),
        quit: s.tray_quit.to_string(),
    }
}

/// Returns `true` when the native Windows system tray icon is actively mounted.
pub(crate) fn host_has_tray(cx: &App) -> bool {
    cx.try_global::<WindowHostGlobal>()
        .is_some_and(|h| h.tray_host.is_some())
}

/// Spawn `SystemTrayHost` strictly OFF the GPUI UI thread, installing it only if `rev` still
/// matches the latest desired toggle revision. On mount failure, reverts `keep_in_tray` and
/// surfaces a localized error toast so UI never falsely claims background residency is active.
pub(crate) fn spawn_tray_async(cx: &mut App, notify_on_failure: bool) {
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let rev = {
        let h = cx.global_mut::<WindowHostGlobal>();
        if !h.allow_ipc_host || !h.keep_in_tray || h.tray_host.is_some() {
            return;
        }
        h.tray_rev = h.tray_rev.wrapping_add(1);
        h.tray_rev
    };
    let labels = current_tray_labels();
    cx.spawn(async move |cx| {
        let mounted = cx
            .background_executor()
            .spawn(async move { SystemTrayHost::spawn(labels) })
            .await;
        cx.update(|cx| {
            let Some(tray) = mounted else {
                handle_tray_mount_failed(rev, notify_on_failure, cx);
                return;
            };
            let rx = {
                if !cx.has_global::<WindowHostGlobal>() {
                    drop(tray);
                    return;
                }
                let host = cx.global_mut::<WindowHostGlobal>();
                if !host.allow_ipc_host
                    || !host.keep_in_tray
                    || host.tray_rev != rev
                    || host.tray_host.is_some()
                {
                    drop(tray);
                    return;
                }
                let rx = tray.receiver().clone();
                host.tray_host = Some(tray);
                rx
            };
            cx.set_quit_mode(QuitMode::Explicit);
            spawn_host_tray_router(rx, rev, cx);
        });
    })
    .detach();
}

fn handle_tray_mount_failed(rev: u64, notify_user: bool, cx: &mut App) {
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let entities: Vec<_> = {
        let host = cx.global_mut::<WindowHostGlobal>();
        if host.tray_rev != rev || !host.keep_in_tray {
            return;
        }
        host.keep_in_tray = false;
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        host.windows
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .collect()
    };
    cx.set_quit_mode(QuitMode::LastWindowClosed);
    update_cached_keep_in_tray(false);
    let msg = current_strings().set_tray_failed.to_string();
    for (idx, entity) in entities.into_iter().enumerate() {
        let toast = (notify_user && idx == 0).then(|| msg.clone());
        entity.update(cx, |app, cx| {
            app.config.keep_in_tray = false;
            if let Some(m) = toast {
                app.toast_message = Some((m, true));
            }
            if idx == 0 {
                app.persist_config();
            }
            cx.notify();
        });
    }
}

/// Toggle background System Tray residency across all open windows without blocking the UI thread.
pub(crate) fn set_host_keep_in_tray(enabled: bool, caller_id: gpui::EntityId, cx: &mut App) {
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let (live_entities, need_spawn, quit_mode) = {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.keep_in_tray = enabled;
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        let entities: Vec<_> = host
            .windows
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .filter(|e| e.entity_id() != caller_id)
            .collect();
        let need_spawn = if host.allow_ipc_host && enabled {
            // Preserve `tray_rev` when an active tray is already mounted (e.g. Reset Defaults)
            // so the live tray event router never gets silently invalidated.
            host.tray_host.is_none()
        } else {
            host.tray_rev = host.tray_rev.wrapping_add(1);
            host.tray_host = None;
            false
        };
        let mode = if host.tray_host.is_some() {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        };
        (entities, need_spawn, mode)
    };
    cx.set_quit_mode(quit_mode);
    for entity in live_entities {
        entity.update(cx, |app, cx| {
            app.config.keep_in_tray = enabled;
            cx.notify();
        });
    }
    update_cached_keep_in_tray(enabled);
    if need_spawn {
        spawn_tray_async(cx, true);
    }
}

/// Synchronize the live Windows login auto-start status across ALL open sibling windows so no
/// stale window displays an outdated toggle state.
pub(crate) fn sync_host_autostart_state(enabled: bool, caller_id: gpui::EntityId, cx: &mut App) {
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
            app.is_launch_at_startup = enabled;
            cx.notify();
        });
    }
}

/// Defer hot-refresh of tray labels and sibling window titles/taskbar identities after locale switch.
pub(crate) fn defer_host_locale_sync(
    caller_id: gpui::EntityId,
    cx: &mut gpui::Context<ExplorerApp>,
) {
    cx.spawn(async move |_, cx| {
        cx.update(|cx| sync_host_locale_now(caller_id, cx));
    })
    .detach();
}

fn sync_host_locale_now(caller_id: gpui::EntityId, cx: &mut App) {
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let siblings: Vec<_> = {
        let host = cx.global_mut::<WindowHostGlobal>();
        if let Some(ref tray) = host.tray_host {
            tray.update_labels(current_tray_labels());
        }
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        host.windows.clone()
    };
    let s = current_strings();
    for (win_handle, weak_app) in siblings {
        if let Some(entity) = weak_app.upgrade()
            && entity.entity_id() != caller_id
        {
            let _ = win_handle.update(cx, |_, window, cx| {
                entity.update(cx, |app, cx| {
                    app.address_input
                        .update(cx, |f, cx| f.set_placeholder(s.address_placeholder, cx));
                    app.rename_input
                        .update(cx, |f, cx| f.set_placeholder(s.rename_placeholder, cx));
                    app.settings_search_input
                        .update(cx, |f, cx| f.set_placeholder(s.set_search_placeholder, cx));
                    app.last_input_sync = None;
                    app.apply_window_icon(window);
                    app.sync_watcher_and_title(window);
                    cx.notify();
                });
            });
        }
    }
}

pub(crate) fn spawn_host_tray_router(
    rx: crossbeam_channel::Receiver<TrayEvent>,
    rev: u64,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        loop {
            let rx_bg = rx.clone();
            let next = cx
                .background_executor()
                .spawn(async move { rx_bg.recv() })
                .await;
            let Ok(evt) = next else {
                // Only clean up if this router still belongs to the active `tray_rev` instance;
                // a superseded tray thread disconnecting must NEVER tear down a newly mounted tray!
                cx.update(|cx| handle_tray_disconnected(rev, cx));
                break;
            };
            cx.update(|cx| handle_host_tray_event(evt, rev, cx));
        }
    })
    .detach();
}

fn handle_tray_disconnected(rev: u64, cx: &mut App) {
    let any_live_window = if cx.has_global::<WindowHostGlobal>() {
        let host = cx.global_mut::<WindowHostGlobal>();
        if host.tray_rev != rev {
            return;
        }
        host.tray_host = None;
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        !host.windows.is_empty() || host.in_flight_opens > 0
    } else {
        true
    };
    cx.set_quit_mode(QuitMode::LastWindowClosed);
    if !any_live_window {
        cx.quit();
        return;
    }
    handle_tray_mount_failed(rev, true, cx);
}

fn handle_host_tray_event(evt: TrayEvent, rev: u64, cx: &mut App) {
    if cx
        .try_global::<WindowHostGlobal>()
        .is_some_and(|h| h.tray_rev != rev)
    {
        return;
    }
    match evt {
        TrayEvent::ActivateOrOpen => {
            let latest = cx.try_global::<WindowHostGlobal>().and_then(|h| {
                h.windows
                    .iter()
                    .rev()
                    .find(|(_, w)| w.upgrade().is_some())
                    .map(|(wh, _)| *wh)
            });
            if let Some(win_handle) = latest
                && win_handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            {
                return;
            }
            open_explorer_window(None, None, cx);
        }
        TrayEvent::OpenWindow => open_explorer_window(None, None, cx),
        TrayEvent::OpenThisPc => open_explorer_window(None, Some("this_pc".to_string()), cx),
        TrayEvent::OpenSettings => {
            let target = cx.try_global::<WindowHostGlobal>().and_then(|h| {
                h.windows
                    .iter()
                    .rev()
                    .find_map(|(wh, w)| w.upgrade().map(|e| (*wh, e)))
            });
            if let Some((win_handle, entity)) = target
                && win_handle
                    .update(cx, |_, window, cx| {
                        entity.update(cx, |app, cx| {
                            app.open_settings_section(SettingsSection::General, window, cx);
                        });
                        window.activate_window();
                    })
                    .is_ok()
            {
                return;
            }
            open_explorer_window(None, Some("settings".to_string()), cx);
        }
        TrayEvent::Quit => {
            if cx.has_global::<WindowHostGlobal>() {
                let host = cx.global_mut::<WindowHostGlobal>();
                host.tray_rev = host.tray_rev.wrapping_add(1);
                host.tray_host = None;
            }
            cx.set_quit_mode(QuitMode::LastWindowClosed);
            cx.quit();
        }
    }
}

impl ExplorerApp {
    pub fn refresh_launch_at_startup_async(&self, cx: &mut gpui::Context<Self>) {
        let seq = rs_explorer_core::ipc::autostart::latest_autostart_seq();
        let rx = rs_explorer_core::ipc::autostart::enqueue_autostart_job(
            rs_explorer_core::ipc::autostart::query_launch_at_startup_status,
        );
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { rx.recv().ok() })
                .await;
            let Some(status) = status else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if rs_explorer_core::ipc::autostart::latest_autostart_seq() != seq {
                    return;
                }
                match status {
                    Ok(enabled) => app.is_launch_at_startup = enabled,
                    Err(err) => {
                        log::warn!("Autostart status query failed: {err:?}");
                        app.is_launch_at_startup = false;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_keep_in_tray(&mut self, cx: &mut gpui::Context<Self>) {
        self.config.keep_in_tray = !self.config.keep_in_tray;
        let bg = self.config.keep_in_tray;
        set_host_keep_in_tray(bg, cx.entity_id(), cx);
        self.persist_config();
        // Sync `--background` ONLY if an owned HKCU Run entry is STILL present right now
        // (strict FIFO ordering via core autostart worker + latest-seq UI guard).
        if let Ok(exe) = std::env::current_exe() {
            let seq = rs_explorer_core::ipc::autostart::next_autostart_seq();
            let rx = rs_explorer_core::ipc::autostart::enqueue_autostart_job(move || {
                rs_explorer_core::ipc::autostart::sync_launch_at_startup_background_flag(&exe, bg)
            });
            cx.spawn(async move |this, cx| {
                let Some(res) = cx
                    .background_executor()
                    .spawn(async move { rx.recv().ok() })
                    .await
                else {
                    return;
                };
                let _ = this.update(cx, |app, cx| {
                    if rs_explorer_core::ipc::autostart::latest_autostart_seq() != seq {
                        return;
                    }
                    match res {
                        Ok(still_enabled) => {
                            if app.is_launch_at_startup != still_enabled {
                                app.is_launch_at_startup = still_enabled;
                                sync_host_autostart_state(still_enabled, cx.entity_id(), cx);
                                cx.notify();
                            }
                        }
                        Err(err) => {
                            app.toast_message = Some((localize_autostart_error(err), true));
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub fn toggle_launch_at_startup(&mut self, cx: &mut gpui::Context<Self>) {
        let enable = !self.is_launch_at_startup;
        let start_in_background = self.config.keep_in_tray;
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let seq = rs_explorer_core::ipc::autostart::next_autostart_seq();
        let rx = rs_explorer_core::ipc::autostart::enqueue_autostart_job(move || {
            rs_explorer_core::ipc::autostart::set_launch_at_startup(
                enable,
                &exe,
                start_in_background,
            )
        });
        cx.spawn(async move |this, cx| {
            let Some(res) = cx
                .background_executor()
                .spawn(async move { rx.recv().ok() })
                .await
            else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if rs_explorer_core::ipc::autostart::latest_autostart_seq() != seq {
                    return;
                }
                let s = current_strings();
                match res {
                    Ok(()) => {
                        app.is_launch_at_startup = enable;
                        sync_host_autostart_state(enable, cx.entity_id(), cx);
                        let msg = if enable {
                            s.set_autostart_enabled
                        } else {
                            s.set_autostart_disabled
                        };
                        app.toast_message = Some((msg.to_string(), false));
                    }
                    Err(e) => {
                        app.toast_message = Some((localize_autostart_error(e), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn localize_autostart_error(err: rs_explorer_core::ipc::autostart::AutostartError) -> String {
    let s = current_strings();
    match err {
        rs_explorer_core::ipc::autostart::AutostartError::InvalidPath => {
            s.set_autostart_err_path.to_string()
        }
        rs_explorer_core::ipc::autostart::AutostartError::OwnershipConflict => {
            s.set_autostart_err_conflict.to_string()
        }
        rs_explorer_core::ipc::autostart::AutostartError::RegistryIo => {
            s.set_autostart_err_io.to_string()
        }
    }
}
