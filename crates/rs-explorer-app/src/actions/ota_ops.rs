//! In-app OTA update lifecycle, streaming download progress/cancel, verified install handoff,
//! and non-intrusive GitHub Star prompt actions (zero `unsafe`, zero modal popups).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{TryRecvError, bounded};
use gpui::{Context, Window};
use rs_explorer_core::config::flush_pending_config_saves;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::updater::{
    OtaError, OtaInstallOptions, ReleaseInfo, UpdateCheckResult, VerifiedOtaPackage,
    cached_install_mode, check_latest_github_release, current_arch_tag,
    detect_current_install_mode, download_and_verify_ota_package, find_checksums_asset,
    launch_verified_ota_install_with_options, select_ota_asset,
};

use crate::actions::window_host::{
    WindowHostGlobal, quit_app_for_ota, sync_host_ota_prefs, sync_host_star_state,
};
use crate::explorer_view::ExplorerApp;

pub const GITHUB_REPO_URL: &str = "https://github.com/showkw/rs-explorer";

static AUTO_UPDATE_CHECK_STARTED: AtomicBool = AtomicBool::new(false);
static OTA_DOWNLOAD_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static OTA_INSTALL_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Unwind-safe RAII guard resetting a process-wide OTA flag even if a worker panics.
struct AtomicFlagGuard(&'static AtomicBool);

impl AtomicFlagGuard {
    fn try_acquire(flag: &'static AtomicBool) -> Option<Self> {
        (!flag.swap(true, Ordering::AcqRel)).then_some(Self(flag))
    }
}

impl Drop for AtomicFlagGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Live UI state of the GitHub Releases OTA updater.
#[derive(Debug, Clone, Default)]
pub enum UpdateUiState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest: String,
    },
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        downloaded: u64,
        total: Option<u64>,
        cancel: Arc<AtomicBool>,
    },
    ReadyToInstall {
        release: ReleaseInfo,
        package: VerifiedOtaPackage,
    },
    Installing {
        tag_name: String,
    },
    NoReleases,
    Failed(String),
}

/// Pure in-memory check using the background-cached install mode (ZERO syscalls on GPUI render).
pub(crate) fn can_download_in_app(info: &ReleaseInfo) -> bool {
    let Some(mode) = cached_install_mode() else {
        return false;
    };
    let arch = current_arch_tag();
    select_ota_asset(&info.assets, &info.tag_name, arch, mode).is_some()
        && find_checksums_asset(&info.assets, &info.tag_name).is_some()
}

fn broadcast_ota_installing(tag_name: &str, caller_id: gpui::EntityId, cx: &mut gpui::App) {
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
        let tag = tag_name.to_string();
        entity.update(cx, |app, cx| {
            app.integrations.update_state = UpdateUiState::Installing { tag_name: tag };
            app.integrations.update_banner_dismissed = false;
            cx.notify();
        });
    }
}

/// Restore ALL live windows that showed `Installing` after an install launch error, ensuring
/// feedback is surfaced even if the initiating window was closed while verifying.
fn broadcast_ota_install_failed(err_msg: &str, cx: &mut gpui::App) {
    if !cx.has_global::<WindowHostGlobal>() {
        return;
    }
    let entities: Vec<_> = {
        let host = cx.global_mut::<WindowHostGlobal>();
        host.windows.retain(|(_, weak)| weak.upgrade().is_some());
        host.windows
            .iter()
            .filter_map(|(_, w)| w.upgrade())
            .collect()
    };
    let s = current_strings();
    let toast = format!("{}: {err_msg}", s.upd_failed);
    for (idx, entity) in entities.into_iter().enumerate() {
        let err_clone = err_msg.to_string();
        let toast_clone = (idx == 0).then(|| toast.clone());
        entity.update(cx, |app, cx| {
            if matches!(
                app.integrations.update_state,
                UpdateUiState::Installing { .. }
            ) {
                app.integrations.update_state = UpdateUiState::Failed(err_clone);
            }
            if let Some(msg) = toast_clone {
                app.toast_message = Some((msg, true));
            }
            cx.notify();
        });
    }
}

impl ExplorerApp {
    /// Quiet one-shot background update check on interactive release launches when enabled.
    ///
    /// Never runs in debug builds, E2E (`RS_EXPLORER_NO_IPC=1`), `--separate-process`, or when
    /// disabled in Settings; re-checks preference after the 4s delay before touching the network.
    pub fn maybe_auto_check_updates_on_startup(&mut self, cx: &mut Context<Self>) {
        if cfg!(debug_assertions)
            || !self.integrations.interactive_session
            || !self.config.auto_check_updates
        {
            return;
        }
        if AUTO_UPDATE_CHECK_STARTED.swap(true, Ordering::AcqRel) {
            return;
        }
        let current_ver = env!("CARGO_PKG_VERSION").to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            // Re-verify user preference and live window state BEFORE sending any network request.
            let still_allowed = this
                .update(cx, |app, _| {
                    app.config.auto_check_updates
                        && matches!(app.integrations.update_state, UpdateUiState::Idle)
                })
                .unwrap_or(false);
            if !still_allowed {
                return;
            }
            let res = cx
                .background_executor()
                .spawn(async move {
                    let _ = detect_current_install_mode();
                    check_latest_github_release(&current_ver)
                })
                .await;
            let Ok(UpdateCheckResult::UpdateAvailable(info)) = res else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if !app.config.auto_check_updates
                    || OTA_INSTALL_IN_FLIGHT.load(Ordering::Acquire)
                    || !matches!(app.integrations.update_state, UpdateUiState::Idle)
                {
                    return;
                }
                if app
                    .config
                    .skipped_update_version
                    .as_deref()
                    .is_some_and(|skipped| skipped.eq_ignore_ascii_case(&info.tag_name))
                {
                    return;
                }
                app.integrations.update_banner_dismissed = false;
                app.integrations.update_state = UpdateUiState::Available(info);
                cx.notify();
            });
        })
        .detach();
    }

    /// Manually check GitHub Releases for updates (zero telemetry; surfaces clear result feedback).
    pub fn check_github_updates_async(&mut self, cx: &mut Context<Self>) {
        if OTA_INSTALL_IN_FLIGHT.load(Ordering::Acquire)
            || matches!(
                self.integrations.update_state,
                UpdateUiState::Checking
                    | UpdateUiState::Downloading { .. }
                    | UpdateUiState::Installing { .. }
            )
        {
            return;
        }
        self.integrations.update_state = UpdateUiState::Checking;
        self.integrations.update_banner_dismissed = false;
        cx.notify();

        let current_ver = env!("CARGO_PKG_VERSION").to_string();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let _ = detect_current_install_mode();
                    check_latest_github_release(&current_ver)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if !matches!(app.integrations.update_state, UpdateUiState::Checking) {
                    return;
                }
                let s = current_strings();
                match res {
                    Ok(UpdateCheckResult::UpToDate { latest, .. }) => {
                        app.integrations.update_state = UpdateUiState::UpToDate {
                            latest: latest.clone(),
                        };
                        app.toast_message =
                            Some((format!("{} ({latest})", s.upd_up_to_date), false));
                    }
                    Ok(UpdateCheckResult::UpdateAvailable(info)) => {
                        let tag = info.tag_name.clone();
                        app.integrations.update_banner_dismissed = false;
                        app.integrations.update_state = UpdateUiState::Available(info);
                        app.toast_message = Some((format!("{}: {tag}", s.upd_available), false));
                    }
                    Ok(UpdateCheckResult::NoReleasesYet) => {
                        app.integrations.update_state = UpdateUiState::NoReleases;
                        app.toast_message = Some((s.upd_no_releases.to_string(), false));
                    }
                    Err(err) => {
                        app.integrations.update_state = UpdateUiState::Failed(err.clone());
                        app.toast_message = Some((format!("{}: {err}", s.upd_failed), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stream-download and SHA-256 verify the matching Windows OTA package off the UI thread.
    pub fn start_ota_download(&mut self, release: ReleaseInfo, cx: &mut Context<Self>) {
        if OTA_INSTALL_IN_FLIGHT.load(Ordering::Acquire) {
            return;
        }
        let Some(dl_guard) = AtomicFlagGuard::try_acquire(&OTA_DOWNLOAD_IN_FLIGHT) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let progress_bytes = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
        self.integrations.update_banner_dismissed = false;
        self.integrations.update_state = UpdateUiState::Downloading {
            release: release.clone(),
            downloaded: 0,
            total: None,
            cancel: Arc::clone(&cancel),
        };
        cx.notify();

        let (done_tx, done_rx) = bounded::<Result<VerifiedOtaPackage, OtaError>>(1);
        let dl_release = release.clone();
        let dl_cancel = Arc::clone(&cancel);
        let dl_progress = Arc::clone(&progress_bytes);
        let current_ver = env!("CARGO_PKG_VERSION").to_string();

        if let Err(err) = std::thread::Builder::new()
            .name("rs-explorer-ota-dl".to_string())
            .spawn(move || {
                let _guard = dl_guard;
                let res = download_and_verify_ota_package(
                    &current_ver,
                    &dl_release,
                    &dl_cancel,
                    |prog| {
                        dl_progress
                            .0
                            .store(prog.downloaded_bytes, Ordering::Relaxed);
                        dl_progress
                            .1
                            .store(prog.total_bytes.unwrap_or(0), Ordering::Relaxed);
                    },
                );
                let _ = done_tx.send(res);
            })
        {
            self.integrations.update_state =
                UpdateUiState::Failed(format!("Failed to start OTA download thread: {err}"));
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            loop {
                match done_rx.try_recv() {
                    Ok(result) => {
                        let _ = this.update(cx, |app, cx| {
                            if !matches!(
                                app.integrations.update_state,
                                UpdateUiState::Downloading { .. }
                            ) {
                                return;
                            }
                            let s = current_strings();
                            match result {
                                Ok(package) => {
                                    app.integrations.update_state =
                                        UpdateUiState::ReadyToInstall { release, package };
                                    app.toast_message =
                                        Some((s.upd_ready_install.to_string(), false));
                                }
                                Err(OtaError::Cancelled) => {
                                    app.integrations.update_state =
                                        UpdateUiState::Available(release);
                                    app.toast_message = Some((s.upd_cancelled.to_string(), false));
                                }
                                Err(err) => {
                                    app.integrations.update_state =
                                        UpdateUiState::Failed(err.to_string());
                                    app.toast_message =
                                        Some((format!("{}: {err}", s.upd_failed), true));
                                }
                            }
                            cx.notify();
                        });
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |app, cx| {
                            app.integrations.update_state =
                                UpdateUiState::Failed("OTA download worker terminated".into());
                            cx.notify();
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => {
                        let dl = progress_bytes.0.load(Ordering::Relaxed);
                        let tot = progress_bytes.1.load(Ordering::Relaxed);
                        let alive = this
                            .update(cx, |app, cx| {
                                if let UpdateUiState::Downloading {
                                    downloaded, total, ..
                                } = &mut app.integrations.update_state
                                {
                                    *downloaded = dl;
                                    *total = (tot > 0).then_some(tot);
                                    cx.notify();
                                }
                            })
                            .is_ok();
                        if !alive {
                            cancel.store(true, Ordering::Release);
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(120))
                            .await;
                    }
                }
            }
        })
        .detach();
    }

    pub fn cancel_ota_download(&mut self, cx: &mut Context<Self>) {
        if let UpdateUiState::Downloading { cancel, .. } = &self.integrations.update_state {
            cancel.store(true, Ordering::Release);
            cx.notify();
        }
    }

    /// Re-verify SHA-256 off-thread under process-wide exclusivity and launch the verified
    /// installer or atomic portable swap, exiting the App host even if the initiating window closed.
    pub fn install_verified_ota_update(&mut self, cx: &mut Context<Self>) {
        let UpdateUiState::ReadyToInstall { package, .. } = self.integrations.update_state.clone()
        else {
            return;
        };
        if OTA_DOWNLOAD_IN_FLIGHT.load(Ordering::Acquire) {
            return;
        }
        let Some(install_guard) = AtomicFlagGuard::try_acquire(&OTA_INSTALL_IN_FLIGHT) else {
            return;
        };
        let s = current_strings();
        let tag_name = package.tag_name.clone();
        let separate_process = !self.integrations.interactive_session;
        self.integrations.update_state = UpdateUiState::Installing {
            tag_name: tag_name.clone(),
        };
        self.toast_message = Some((s.upd_installing.to_string(), false));
        broadcast_ota_installing(&tag_name, cx.entity_id(), cx);
        self.persist_config();
        cx.notify();

        cx.spawn(async move |_this, cx| {
            let launch_res = cx
                .background_executor()
                .spawn(async move {
                    let _guard = install_guard;
                    flush_pending_config_saves(Duration::from_secs(3));
                    launch_verified_ota_install_with_options(
                        &package,
                        OtaInstallOptions { separate_process },
                    )
                })
                .await;
            match launch_res {
                Ok(_) => {
                    // Decoupled from initiating window lifetime: always quit tray/IPC host cleanly.
                    cx.update(quit_app_for_ota);
                }
                Err(err) => {
                    let msg = err.to_string();
                    cx.update(|cx| broadcast_ota_install_failed(&msg, cx));
                }
            }
        })
        .detach();
    }

    pub fn skip_available_update(&mut self, tag: String, cx: &mut Context<Self>) {
        self.config.skipped_update_version = Some(tag);
        self.integrations.update_state = UpdateUiState::Idle;
        self.integrations.update_banner_dismissed = true;
        sync_host_ota_prefs(
            self.config.auto_check_updates,
            self.config.skipped_update_version.clone(),
            cx.entity_id(),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn dismiss_update_banner(&mut self, cx: &mut Context<Self>) {
        self.integrations.update_banner_dismissed = true;
        cx.notify();
    }

    pub fn toggle_auto_check_updates(&mut self, cx: &mut Context<Self>) {
        self.config.auto_check_updates = !self.config.auto_check_updates;
        sync_host_ota_prefs(
            self.config.auto_check_updates,
            self.config.skipped_update_version.clone(),
            cx.entity_id(),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn star_repo_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_external_url(GITHUB_REPO_URL, window);
        self.config.dismiss_star_prompt();
        self.integrations.star_banner_dismissed_session = true;
        sync_host_star_state(
            self.config.star_prompt_dismissed,
            self.config.star_prompt_snooze_until,
            cx.entity_id(),
            cx,
        );
        self.persist_config();
        self.toast_message = Some((current_strings().star_prompt_thanks.to_string(), false));
        cx.notify();
    }

    pub fn snooze_star_prompt(&mut self, cx: &mut Context<Self>) {
        self.config.snooze_star_prompt();
        self.integrations.star_banner_dismissed_session = true;
        sync_host_star_state(
            self.config.star_prompt_dismissed,
            self.config.star_prompt_snooze_until,
            cx.entity_id(),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn dismiss_star_prompt(&mut self, cx: &mut Context<Self>) {
        self.config.dismiss_star_prompt();
        self.integrations.star_banner_dismissed_session = true;
        sync_host_star_state(
            self.config.star_prompt_dismissed,
            self.config.star_prompt_snooze_until,
            cx.entity_id(),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn dismiss_star_banner_for_session(&mut self, cx: &mut Context<Self>) {
        self.integrations.star_banner_dismissed_session = true;
        cx.notify();
    }
}
