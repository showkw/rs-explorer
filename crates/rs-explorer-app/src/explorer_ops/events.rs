use crossbeam_channel::{Select, TryRecvError};
use gpui::Context;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::loader::LoadEvent;
use rs_explorer_core::search::SearchEvent;
use rs_explorer_shell::ShellEvent;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;
use crate::views::convert_native_menu_items;

#[derive(Debug, Clone, Copy)]
struct LiveChannels {
    load: bool,
    search: bool,
    shell: bool,
    icon: bool,
    watch: bool,
}

impl LiveChannels {
    fn any(self) -> bool {
        self.load || self.search || self.shell || self.icon || self.watch
    }
}

impl ExplorerApp {
    /// Zero-polling event bridge: sleeps at 0% CPU until any live worker channel becomes ready,
    /// and cleanly drops disconnected channels so `Select::ready` can never spin at 100% CPU.
    pub fn spawn_event_bridge(&self, cx: &mut Context<Self>) {
        let load_rx = self.loader.receiver().clone();
        let search_rx = self.search_engine.receiver().clone();
        let shell_rx = self.shell_worker.receiver().clone();
        let icon_rx = self.icon_cache.receiver().clone();
        let watch_rx = self.watcher.as_ref().map(|w| w.receiver().clone());

        let mut live = LiveChannels {
            load: true,
            search: true,
            shell: true,
            icon: true,
            watch: watch_rx.is_some(),
        };

        cx.spawn(async move |this, cx| {
            while live.any() {
                let (l, sr, sh, ic, w) = (
                    load_rx.clone(),
                    search_rx.clone(),
                    shell_rx.clone(),
                    icon_rx.clone(),
                    watch_rx.clone(),
                );
                let mask = live;
                cx.background_executor()
                    .spawn(async move {
                        let mut sel = Select::new();
                        if mask.load {
                            sel.recv(&l);
                        }
                        if mask.search {
                            sel.recv(&sr);
                        }
                        if mask.shell {
                            sel.recv(&sh);
                        }
                        if mask.icon {
                            sel.recv(&ic);
                        }
                        if mask.watch
                            && let Some(ref wrx) = w
                        {
                            sel.recv(wrx);
                        }
                        let _ = sel.ready();
                    })
                    .await;

                match this.update(cx, |app, cx| app.drain_background_events(live, cx)) {
                    Ok(next_live) => live = next_live,
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    fn drain_background_events(
        &mut self,
        mut live: LiveChannels,
        cx: &mut Context<Self>,
    ) -> LiveChannels {
        let mut dirty = false;

        if live.load {
            loop {
                match self.loader.receiver().try_recv() {
                    Ok(evt) => {
                        dirty = true;
                        self.handle_load_event(evt);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        live.load = false;
                        break;
                    }
                }
            }
        }

        if live.search {
            loop {
                match self.search_engine.receiver().try_recv() {
                    Ok(evt) => {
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
                                engine,
                                indexed_entries,
                                ..
                            } => {
                                if indexed_entries > 0 {
                                    self.indexed_entries_count = indexed_entries;
                                }
                                if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                                    tab.finish_load_with_engine(
                                        generation, true, elapsed_ms, engine,
                                    );
                                }
                            }
                            SearchEvent::IndexStatus {
                                total_entries,
                                indexing,
                                ..
                            } => {
                                let was_indexing = self.indexing_in_progress;
                                self.indexed_entries_count = total_entries;
                                self.indexing_in_progress = indexing;
                                if was_indexing && !indexing && total_entries > 0 {
                                    self.toast_message = Some((
                                        current_strings().search_index_ready.to_string(),
                                        false,
                                    ));
                                }
                            }
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        live.search = false;
                        break;
                    }
                }
            }
        }

        if live.shell {
            loop {
                match self.shell_worker.receiver().try_recv() {
                    Ok(evt) => {
                        dirty = true;
                        match evt {
                            ShellEvent::Info {
                                message,
                                refresh_dir,
                                select_path,
                                auto_rename,
                            } => {
                                self.toast_message = Some((message, false));
                                if auto_rename && let Some(created) = select_path {
                                    self.pending_rename_path = Some(created);
                                }
                                if let Some(dir) = refresh_dir {
                                    if let Some(query) = self
                                        .workspace
                                        .active_tab()
                                        .deep_search_query()
                                        .map(str::to_string)
                                    {
                                        self.start_deep_search(&query, cx);
                                    } else if !self.workspace.active_tab().is_virtual()
                                        && self.workspace.active_tab().current_path == dir
                                    {
                                        self.trigger_active_reload();
                                    }
                                }
                            }
                            ShellEvent::Renamed {
                                from,
                                to,
                                origin,
                                message,
                                refresh_dir,
                            } => {
                                self.handle_rename_confirmed(from, to, origin);
                                self.toast_message = Some((message, false));
                                if let Some(dir) = refresh_dir {
                                    if let Some(query) = self
                                        .workspace
                                        .active_tab()
                                        .deep_search_query()
                                        .map(str::to_string)
                                    {
                                        self.start_deep_search(&query, cx);
                                    } else if !self.workspace.active_tab().is_virtual()
                                        && self.workspace.active_tab().current_path == dir
                                    {
                                        self.trigger_active_reload();
                                    }
                                }
                            }
                            ShellEvent::QuickAccessChanged { message } => {
                                self.toast_message = Some((message, false));
                                self.loader.request_sidebar_refresh();
                            }
                            ShellEvent::NavigateToDir {
                                tab_id,
                                expected_dir,
                                path,
                            } => {
                                self.pending_nav_dir = Some((tab_id, expected_dir, path));
                            }
                            ShellEvent::ContextMenuReady { session_id, items } => {
                                if let Some(ref mut menu) = self.context_menu
                                    && menu.session_id == session_id
                                {
                                    menu.native_items = Some(convert_native_menu_items(items));
                                    menu.native_error = None;
                                }
                            }
                            ShellEvent::ContextMenuFailed {
                                session_id,
                                message,
                            } => {
                                if let Some(ref mut menu) = self.context_menu
                                    && menu.session_id == session_id
                                {
                                    menu.native_items = Some(Vec::new());
                                    menu.native_error = Some(message);
                                }
                            }
                            ShellEvent::Error { message } => {
                                self.undo_in_flight = false;
                                self.toast_message = Some((message, true));
                            }
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        live.shell = false;
                        break;
                    }
                }
            }
        }

        if live.icon {
            loop {
                match self.icon_cache.receiver().try_recv() {
                    Ok(ready) => {
                        dirty = true;
                        self.icon_cache.insert_ready(ready);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        live.icon = false;
                        break;
                    }
                }
            }
        }

        let mut watch_needs_reload = false;
        if live.watch
            && let Some(ref watcher) = self.watcher
        {
            loop {
                match watcher.receiver().try_recv() {
                    Ok(change) => {
                        let tab = self.workspace.active_tab();
                        let watch_dir = tab
                            .active_zip_root
                            .as_deref()
                            .and_then(std::path::Path::parent)
                            .unwrap_or(tab.current_path.as_path());
                        if !tab.is_virtual()
                            && !tab.is_deep_search()
                            && change.directory == watch_dir
                        {
                            watch_needs_reload = true;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        live.watch = false;
                        break;
                    }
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
        live
    }

    fn handle_load_event(&mut self, evt: LoadEvent) {
        match evt {
            LoadEvent::Started {
                tab_id,
                generation,
                path,
                zip_root,
            } => {
                let matched = if let Some(tab) = self.workspace.tab_by_id_mut(tab_id)
                    && tab.active_generation == generation
                {
                    tab.active_zip_root = zip_root.clone();
                    true
                } else {
                    false
                };
                if matched
                    && self.workspace.active_tab().id == tab_id
                    && let Some(ref watcher) = self.watcher
                {
                    let target = zip_root
                        .as_deref()
                        .and_then(std::path::Path::parent)
                        .map_or(path, std::path::Path::to_path_buf);
                    watcher.watch(target);
                }
            }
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
                // If a newly created folder/file just appeared, immediately select, scroll into view,
                // and enter inline rename mode just like native Windows Explorer!
                if let Some(target) = self.pending_rename_path.clone()
                    && self.workspace.active_tab().id == tab_id
                {
                    let found_row = (0..self.workspace.active_tab().visible_len()).find(|&row| {
                        self.workspace
                            .active_tab()
                            .visible_entry(row)
                            .is_some_and(|e| e.path == target)
                    });
                    if let Some(row) = found_row {
                        self.pending_rename_path = None;
                        self.workspace
                            .active_tab_mut()
                            .select_row(row, rs_explorer_view::SelectionMode::Replace);
                        self.scroll_to_visible_row(row);
                        self.ready_rename_path = Some(target);
                    }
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
                        tab.location = TabLocation::Directory(fallback.clone());
                        tab.current_path = fallback.clone();
                        tab.begin_refresh(next_gen);
                    }
                    if let Some(ref watcher) = self.watcher {
                        watcher.watch(fallback.clone());
                    }
                    self.config.last_path = Some(fallback);
                    self.persist_config();
                    self.pending_title_sync = true;
                    self.toast_message =
                        Some((current_strings().fallback_home_toast.to_string(), true));
                } else if let Some(tab) = self.workspace.tab_by_id_mut(tab_id) {
                    tab.fail_load(generation, false, message);
                }
            }
            LoadEvent::OpenFileInstead {
                tab_id,
                generation,
                path,
            } => {
                // Path entered/clicked is a regular file (e.g. `.zip`/`.txt`): launch via Windows
                // Shell and cleanly return the tab to its previous location instead of erroring.
                self.shell_worker
                    .send(rs_explorer_shell::ShellRequest::Open {
                        hwnd: 0,
                        path,
                        tab_id: 0,
                        expected_dir: None,
                    });
                if let Some(tab) = self.workspace.tab_by_id_mut(tab_id)
                    && tab.active_generation == generation
                {
                    if let Some(prev) = tab.peek_back().cloned() {
                        let next_gen = match prev {
                            TabLocation::Directory(ref dir) => {
                                self.loader.request_load(tab_id, dir.clone())
                            }
                            _ => 0,
                        };
                        tab.go_back_location(next_gen);
                        self.pending_title_sync = true;
                    } else {
                        tab.is_loading = false;
                    }
                }
            }
            LoadEvent::DrivesUpdated(drives) => {
                self.drives = drives;
                self.pending_title_sync = true;
            }
            LoadEvent::QuickAccessUpdated(items) => self.quick_access = items,
            LoadEvent::RecentFilesUpdated(files) => self.recent_files = files,
            LoadEvent::ShellNewUpdated(entries) => self.shell_new_entries = entries,
            LoadEvent::IndexDirResolved(_) => {}
            LoadEvent::WslDistrosUpdated(distros) => self.wsl_distros = distros,
            LoadEvent::OneDriveUpdated(folders) => self.onedrive_folders = folders,
            LoadEvent::TreeChildrenLoaded {
                generation,
                parent,
                children,
            } => {
                if generation == self.tree_generation {
                    self.tree_children_cache.insert(parent, children);
                }
            }
            LoadEvent::SkinsUpdated(skins) => self.skins = skins,
        }
    }
}
