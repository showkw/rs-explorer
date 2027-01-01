use crossbeam_channel::Select;
use gpui::Context;
use rs_explorer_core::loader::LoadEvent;
use rs_explorer_core::search::SearchEvent;
use rs_explorer_shell::ShellEvent;

use crate::explorer_view::ExplorerApp;

impl ExplorerApp {
    /// Zero-polling event bridge: sleeps at 0% CPU until any worker channel becomes ready.
    pub fn spawn_event_bridge(&self, cx: &mut Context<Self>) {
        let load_rx = self.loader.receiver().clone();
        let search_rx = self.search_engine.receiver().clone();
        let shell_rx = self.shell_worker.receiver().clone();
        let watch_rx = self.watcher.as_ref().map(|w| w.receiver().clone());

        cx.spawn(async move |this, cx| {
            loop {
                let (l, sr, sh, w) = (
                    load_rx.clone(),
                    search_rx.clone(),
                    shell_rx.clone(),
                    watch_rx.clone(),
                );
                cx.background_executor()
                    .spawn(async move {
                        let mut sel = Select::new();
                        sel.recv(&l);
                        sel.recv(&sr);
                        sel.recv(&sh);
                        if let Some(ref wrx) = w {
                            sel.recv(wrx);
                        }
                        let _ = sel.ready();
                    })
                    .await;

                if !this
                    .update(cx, |app, cx| app.drain_background_events(cx))
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn drain_background_events(&mut self, cx: &mut Context<Self>) -> bool {
        let mut dirty = false;

        while let Ok(evt) = self.loader.receiver().try_recv() {
            dirty = true;
            match evt {
                LoadEvent::Started { .. } => {}
                LoadEvent::Batch {
                    tab_id,
                    generation,
                    entries,
                } => {
                    if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                        tab.accept_batch(generation, false, entries);
                    }
                }
                LoadEvent::Finished {
                    tab_id,
                    generation,
                    elapsed_ms,
                    ..
                } => {
                    if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                        tab.finish_load(generation, false, elapsed_ms, false);
                    }
                }
                LoadEvent::Failed {
                    tab_id,
                    generation,
                    message,
                    ..
                } => {
                    if self.startup_fallback_gen == Some(generation) {
                        self.startup_fallback_gen = None;
                        let fallback = rs_explorer_core::fs_win::default_start_directory();
                        let next_gen = self.loader.request_load(tab_id, fallback.clone());
                        if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                            tab.current_path = fallback.clone();
                            tab.begin_refresh(next_gen);
                        }
                        if let Some(ref watcher) = self.watcher {
                            watcher.watch(fallback);
                        }
                        self.toast_message = Some((
                            "上次打开的目录暂时不可访问，已自动回退到主目录".to_string(),
                            true,
                        ));
                    } else if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                        tab.fail_load(generation, false, message);
                    }
                }
                LoadEvent::DrivesUpdated(drives) => self.drives = drives,
                LoadEvent::QuickAccessUpdated(items) => self.quick_access = items,
                LoadEvent::SkinsUpdated(skins) => self.skins = skins,
            }
        }

        while let Ok(evt) = self.search_engine.receiver().try_recv() {
            dirty = true;
            match evt {
                SearchEvent::Batch {
                    tab_id,
                    generation,
                    entries,
                } => {
                    if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                        tab.accept_batch(generation, true, entries);
                    }
                }
                SearchEvent::Finished {
                    tab_id,
                    generation,
                    elapsed_ms,
                    used_mft,
                    ..
                } => {
                    if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                        tab.finish_load(generation, true, elapsed_ms, used_mft);
                    }
                }
            }
        }

        while let Ok(evt) = self.shell_worker.receiver().try_recv() {
            dirty = true;
            match evt {
                ShellEvent::Info {
                    message,
                    refresh_dir,
                    ..
                } => {
                    self.toast_message = Some((message, false));
                    if let Some(dir) = refresh_dir {
                        if let Some(query) = self
                            .workspace
                            .active_tab()
                            .deep_search_query()
                            .map(str::to_string)
                        {
                            // Re-run active deep search so deleted/renamed hits never linger.
                            self.start_deep_search(&query, cx);
                        } else if self.workspace.active_tab().current_path == dir {
                            self.trigger_active_reload();
                        }
                    }
                }
                ShellEvent::Error { message } => {
                    self.toast_message = Some((message, true));
                }
            }
        }

        let mut watch_needs_reload = false;
        if let Some(ref watcher) = self.watcher {
            while let Ok(change) = watcher.receiver().try_recv() {
                let tab = self.workspace.active_tab();
                if !tab.is_deep_search() && change.directory == tab.current_path {
                    watch_needs_reload = true;
                }
            }
        }
        if watch_needs_reload {
            self.trigger_active_reload();
            dirty = true;
        }

        if dirty {
            cx.notify();
        }
        true
    }
}
