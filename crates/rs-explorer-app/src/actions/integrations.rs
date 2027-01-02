use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use crossbeam_channel::{Receiver, TryRecvError, bounded, unbounded};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Styled, Subscription, Window, div, px,
};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::preview::{MediaMetadata, format_duration};
use rs_explorer_core::skin::ThemeSkin;
use rs_explorer_core::skin::high_contrast::system_high_contrast_skin;
use rs_explorer_core::transfer::TransferKind;
use rs_explorer_core::updater::{ReleaseInfo, UpdateCheckResult, check_latest_github_release};
use rs_explorer_core::win_profile::import_windows_shellbags;
use rs_explorer_shell::{
    JumpListEntry, ModernExplorerVerb, OleDropEffect, OleDropEvent, OleDropTargetGuard,
    ShellRequest, discover_modern_explorer_verbs,
};
use rs_explorer_view::TabLocation;

use crate::explorer_ops::extract_hwnd;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Transient visual overlay shown while external files are dragged over the Explorer window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OleDropBanner {
    pub count: usize,
    pub effect: OleDropEffect,
}

/// Live UI state of the strictly opt-in, manual GitHub Releases update checker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateUiState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest: String,
    },
    Available(ReleaseInfo),
    NoReleases,
    Failed(String),
}

/// Bundled state for Milestones H, I, and J desktop integrations (OLE DnD, Win11 modern verbs,
/// system High-Contrast accessibility skin, and manual GitHub Releases update checker).
#[derive(Default)]
pub struct IntegrationState {
    pub ole_drop_guard: Option<OleDropTargetGuard>,
    pub ole_drop_rx: Option<Receiver<OleDropEvent>>,
    pub ole_drop_banner: Option<OleDropBanner>,
    pub drop_zones: crate::actions::dnd_zones::DropZoneCollector,
    /// Maps active `TransferManager` job IDs to async OLE drop completion tokens so
    /// `IDataObjectAsyncCapability::EndOperation` fires strictly after transfer completion.
    pub pending_ole_drops: HashMap<u64, u64>,
    pub modern_verbs: Vec<ModernExplorerVerb>,
    pub high_contrast_skin: Option<ThemeSkin>,
    pub hc_rev: u64,
    pub update_state: UpdateUiState,
}

impl Drop for IntegrationState {
    fn drop(&mut self) {
        for (_, op_id) in self.pending_ole_drops.drain() {
            rs_explorer_shell::complete_async_ole_drop(op_id, false);
        }
    }
}

impl ExplorerApp {
    /// Initialize real Windows COM OLE drag-and-drop, isolated Win11 modern `IExplorerCommand`
    /// discovery, and independent High-Contrast accessibility detection + runtime appearance watch.
    /// Must be called BEFORE `spawn_event_bridge` so `ole_drop_rx` joins the single event loop.
    pub fn init_integrations(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let hwnd = extract_hwnd(window);
        self.transfer.window_hwnd = hwnd;
        if hwnd != 0 {
            // Clear per-window `PKEY_AppUserModel_*` properties right before window destruction
            // per MSDN `SHGetPropertyStoreForWindow` remarks (zero multi-window leak).
            window.on_window_should_close(cx, |window, _cx| {
                rs_explorer_shell::clear_window_taskbar_identity(extract_hwnd(window));
                true
            });
            let (tx, rx) = unbounded::<OleDropEvent>();
            let init_dir = self.writable_drop_target_dir();
            match OleDropTargetGuard::register_with_target_dir(hwnd, init_dir, tx) {
                Ok(guard) => {
                    self.integrations.ole_drop_guard = Some(guard);
                    self.integrations.ole_drop_rx = Some(rx);
                }
                Err(err) => {
                    log::warn!("OLE IDropTarget registration skipped: {err}");
                }
            }
        }

        // 1. Independent High-Contrast detection (never blocked by 3rd-party COM extensions).
        self.refresh_high_contrast_async(cx);

        // 2. Runtime watch for Windows High-Contrast / system appearance changes.
        let weak_app = cx.entity().downgrade();
        let appearance_sub = window.observe_window_appearance(move |_win, cx| {
            let _ = weak_app.update(cx, |app, cx| app.refresh_high_contrast_async(cx));
        });

        // 3. Isolate 3rd-party `IExplorerCommand` COM probing onto its own dedicated detached OS
        // thread with a hard 1.5s receive deadline so a hung shell DLL never stalls GPUI's pool.
        let (verb_tx, verb_rx) = bounded::<Vec<ModernExplorerVerb>>(1);
        let _ = std::thread::Builder::new()
            .name("rs-explorer-verb-probe".to_string())
            .spawn(move || {
                let _ = verb_tx.send(discover_modern_explorer_verbs(6));
            });
        cx.spawn(async move |this, cx| {
            let verbs = cx
                .background_executor()
                .spawn(async move { verb_rx.recv_timeout(Duration::from_millis(1500)).ok() })
                .await;
            if let Some(verbs) = verbs {
                let _ = this.update(cx, |app, cx| {
                    app.integrations.modern_verbs = verbs;
                    cx.notify();
                });
            }
        })
        .detach();

        appearance_sub
    }

    /// Return the currently active real writable directory for OLE drops, or `None` for virtual
    /// locations (`Home`, `This PC`, `Network`, `Linux`, `Settings`) and read-only archives.
    #[must_use]
    pub fn writable_drop_target_dir(&self) -> Option<PathBuf> {
        let TabLocation::Directory(ref dir) = self.workspace.active_tab().location else {
            return None;
        };
        if self.workspace.active_tab().active_zip_root.is_some()
            || rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(dir).is_some()
        {
            return None;
        }
        Some(dir.clone())
    }

    /// Keep the registered COM `IDropTarget` synchronized with the active tab's writable folder.
    pub fn sync_ole_drop_target_dir(&self) {
        if let Some(ref guard) = self.integrations.ole_drop_guard {
            guard.set_target_dir(self.writable_drop_target_dir());
        }
    }

    /// Re-query Windows High-Contrast accessibility mode off the UI thread with revision guard
    /// so an older background probe can never overwrite a newer appearance state.
    pub fn refresh_high_contrast_async(&mut self, cx: &mut Context<Self>) {
        self.integrations.hc_rev = self.integrations.hc_rev.wrapping_add(1);
        let rev = self.integrations.hc_rev;
        cx.spawn(async move |this, cx| {
            let hc_skin = cx
                .background_executor()
                .spawn(async move { system_high_contrast_skin() })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.integrations.hc_rev == rev {
                    app.integrations.high_contrast_skin = hc_skin;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn drain_ole_drop_events(
        &mut self,
        live_ole: &mut bool,
        dirty: &mut bool,
        cx: &mut Context<Self>,
    ) {
        if !*live_ole {
            return;
        }
        let Some(rx) = self.integrations.ole_drop_rx.clone() else {
            *live_ole = false;
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(evt) => {
                    *dirty = true;
                    self.handle_ole_drop_event(evt, cx);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    *live_ole = false;
                    break;
                }
            }
        }
    }

    pub(crate) fn handle_ole_drop_event(&mut self, evt: OleDropEvent, cx: &mut Context<Self>) {
        match evt {
            OleDropEvent::DragEnter { files, effect, .. } => {
                if effect != OleDropEffect::None {
                    self.integrations.ole_drop_banner = Some(OleDropBanner {
                        count: files.len(),
                        effect,
                    });
                } else {
                    self.integrations.ole_drop_banner = None;
                }
                cx.notify();
            }
            OleDropEvent::DragOver { effect, .. } => {
                if effect == OleDropEffect::None {
                    self.integrations.ole_drop_banner = None;
                } else if let Some(ref mut banner) = self.integrations.ole_drop_banner {
                    banner.effect = effect;
                } else {
                    self.integrations.ole_drop_banner = Some(OleDropBanner { count: 0, effect });
                }
                cx.notify();
            }
            OleDropEvent::DragLeave => {
                self.integrations.ole_drop_banner = None;
                cx.notify();
            }
            OleDropEvent::DropError(message) => {
                self.integrations.ole_drop_banner = None;
                self.toast_message = Some((message, true));
                cx.notify();
            }
            OleDropEvent::Drop {
                files,
                target_dir,
                effect,
                async_op_id,
                ..
            } => {
                self.integrations.ole_drop_banner = None;
                if files.is_empty()
                    || effect == OleDropEffect::None
                    || !rs_explorer_shell::is_valid_drop_destination(&files, &target_dir, effect)
                {
                    if let Some(op_id) = async_op_id {
                        rs_explorer_shell::complete_async_ole_drop(op_id, false);
                    }
                    cx.notify();
                    return;
                }
                // Run canonical filesystem self-drop/junction verification OFF the GPUI UI thread
                // so offline network paths or large drops never stall rendering.
                // RAII guard ensures window closure or task cancellation ALWAYS completes the async
                // OLE op so `hdrop.rs`'s COM worker never stalls waiting for completion.
                struct PendingAsyncDropGuard(Option<u64>);
                impl Drop for PendingAsyncDropGuard {
                    fn drop(&mut self) {
                        if let Some(op_id) = self.0.take() {
                            rs_explorer_shell::complete_async_ole_drop(op_id, false);
                        }
                    }
                }
                let mut async_guard = PendingAsyncDropGuard(async_op_id);
                cx.spawn(async move |this, cx| {
                    let check_files = files.clone();
                    let check_target = target_dir.clone();
                    let valid = cx
                        .background_executor()
                        .spawn(async move {
                            rs_explorer_shell::is_valid_drop_destination_strict(
                                &check_files,
                                &check_target,
                                effect,
                            )
                        })
                        .await;
                    if !valid {
                        return;
                    }
                    let _ = this.update(cx, |app, cx| {
                        let handed_off = async_guard.0.take();
                        app.execute_validated_ole_drop(files, target_dir, effect, handed_off, cx);
                    });
                })
                .detach();
                cx.notify();
            }
        }
    }

    fn execute_validated_ole_drop(
        &mut self,
        files: Vec<PathBuf>,
        target_dir: PathBuf,
        effect: OleDropEffect,
        async_op_id: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        match effect {
            OleDropEffect::Copy => {
                self.transfer.collapsed = false;
                self.transfer.apply_all = false;
                let job_id = self
                    .transfer
                    .manager
                    .enqueue(TransferKind::Copy, files, target_dir);
                if let Some(op_id) = async_op_id {
                    self.integrations.pending_ole_drops.insert(job_id, op_id);
                }
            }
            OleDropEffect::Move => {
                self.transfer.collapsed = false;
                self.transfer.apply_all = false;
                let job_id = self
                    .transfer
                    .manager
                    .enqueue(TransferKind::Move, files, target_dir);
                if let Some(op_id) = async_op_id {
                    self.integrations.pending_ole_drops.insert(job_id, op_id);
                }
            }
            OleDropEffect::Link => {
                for src in files {
                    self.shell_worker.send(ShellRequest::CreateShortcutInDir {
                        target: src,
                        dest_dir: target_dir.clone(),
                    });
                }
                if let Some(op_id) = async_op_id {
                    rs_explorer_shell::complete_async_ole_drop(op_id, true);
                }
            }
            OleDropEffect::None => {
                if let Some(op_id) = async_op_id {
                    rs_explorer_shell::complete_async_ole_drop(op_id, false);
                }
            }
        }
        cx.notify();
    }

    /// Render a sleek Fluent floating drop banner while external files hover over the window.
    #[must_use]
    pub fn render_ole_drop_banner(&self, theme: &ExplorerTheme) -> Option<AnyElement> {
        let banner = self.integrations.ole_drop_banner?;
        let s = current_strings();
        let (glyph, label) = match banner.effect {
            OleDropEffect::Copy => (fluent_icons::COPY, s.dnd_drop_copy),
            OleDropEffect::Move => (fluent_icons::CUT, s.dnd_drop_move),
            OleDropEffect::Link => (fluent_icons::LINK_COPY, s.dnd_drop_link),
            OleDropEffect::None => return None,
        };
        let caption = if banner.count > 0 {
            format!("{label} ({})", banner.count)
        } else {
            label.to_string()
        };
        Some(
            div()
                .absolute()
                .bottom(px(36.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded(px(20.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.accent)
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .font_family(theme.icon_font.clone())
                                .text_size(px(13.0))
                                .text_color(theme.accent)
                                .child(glyph),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .child(caption),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Read-only import of native Windows File Explorer ShellBags folder view preferences off the
    /// UI thread, merging only missing directory keys without overwriting user overrides.
    pub fn import_windows_shellbags_async(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let imported = cx
                .background_executor()
                .spawn(async move { import_windows_shellbags(128) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let mut added = 0usize;
                for (key, pref) in imported {
                    if app.config.folder_views.len() >= 128 {
                        break;
                    }
                    if let std::collections::hash_map::Entry::Vacant(slot) =
                        app.config.folder_views.entry(key)
                    {
                        slot.insert(pref);
                        added += 1;
                    }
                }
                if added > 0 {
                    app.persist_config();
                    if let TabLocation::Directory(dir) = app.workspace.active_tab().location.clone()
                    {
                        app.apply_folder_view_pref(&dir);
                    }
                }
                app.toast_message = Some((
                    format!("{} ({added})", current_strings().msg_shellbags_imported),
                    false,
                ));
                cx.notify();
            });
        })
        .detach();
    }

    /// Invoke a discovered Windows 11 modern `IExplorerCommand` verb on the COM STA worker thread.
    pub fn invoke_modern_verb(
        &mut self,
        clsid: String,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        let refresh_dir = self.workspace.active_tab().current_path.clone();
        self.shell_worker.send(ShellRequest::InvokeModernVerb {
            clsid,
            paths,
            refresh_dir,
        });
    }

    /// Synchronize native Windows 11 Taskbar Jump List (`Pinned` + `Frequent`) off the UI thread.
    pub(crate) fn sync_taskbar_jump_list(&self) {
        let s = current_strings();
        let mut pinned = Vec::new();
        let mut frequent = Vec::new();
        for item in &self.quick_access {
            if item.id == "home" || !item.path.is_absolute() {
                continue;
            }
            let entry = JumpListEntry {
                label: item.label.clone(),
                path: item.path.clone(),
            };
            if item.is_pinned {
                pinned.push(entry);
            } else {
                frequent.push(entry);
            }
        }
        // Always sync (including empty lists) so clearing Quick Access clears stale Jump Lists.
        self.shell_worker.send(ShellRequest::SyncJumpList {
            pinned_title: s.jump_list_pinned.to_string(),
            pinned,
            frequent_title: s.jump_list_frequent.to_string(),
            frequent,
        });
    }

    /// Manually check GitHub Releases for updates (zero background polling, zero telemetry).
    pub fn check_github_updates_async(&mut self, cx: &mut Context<Self>) {
        if matches!(self.integrations.update_state, UpdateUiState::Checking) {
            return;
        }
        self.integrations.update_state = UpdateUiState::Checking;
        cx.notify();

        let current_ver = env!("CARGO_PKG_VERSION").to_string();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { check_latest_github_release(&current_ver) })
                .await;
            let _ = this.update(cx, |app, cx| {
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
}

/// Render parsed audio/video media metadata rows (Duration, Bitrate, Title, Artist, Album)
/// inside the right-hand Preview / Details pane.
pub fn render_media_metadata_fields(
    meta: &MediaMetadata,
    theme: &ExplorerTheme,
) -> Vec<AnyElement> {
    let s = current_strings();
    let mut rows = Vec::new();
    let mut push = |label: &'static str, value: String| {
        rows.push(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().text_xs().text_color(theme.text_muted).child(label))
                .child(div().text_xs().text_color(theme.text_primary).child(value))
                .into_any_element(),
        );
    };
    if let Some(secs) = meta.duration_secs {
        push(s.media_duration, format_duration(secs));
    }
    if let Some(kbps) = meta.bitrate_kbps {
        push(s.media_bitrate, format!("{kbps} kbps"));
    }
    if let Some(ref title) = meta.title {
        push(s.media_title, title.clone());
    }
    if let Some(ref artist) = meta.artist {
        push(s.media_artist, artist.clone());
    }
    if let Some(ref album) = meta.album {
        push(s.media_album, album.clone());
    }
    rows
}
