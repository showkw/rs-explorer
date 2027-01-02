use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    AnyElement, Bounds, Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    Point, ScrollHandle, Styled, Window, div, px,
};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::sort::GroupBy;
use rs_explorer_view::{DisplayRow, SelectionMode, build_display_rows};

static OLE_DRAG_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

use crate::explorer_view::ExplorerApp;
use crate::file_list::effective_col_widths;
use crate::file_list::marquee_geom::{
    intersect_details_slots, intersect_grid_indices, intersect_list_column_indices,
};
use crate::theme::ExplorerTheme;
use crate::views::grid_layout_metrics;

/// Active mouse rubber-band marquee multi-selection state.
#[derive(Debug, Clone)]
pub struct MarqueeState {
    pub start: Point<Pixels>,
    pub current: Point<Pixels>,
    pub additive: bool,
    pub initial_selected: HashSet<PathBuf>,
    pub active: bool,
}

/// Active titlebar tab drag-reordering & vertical detach state.
#[derive(Debug, Clone, Copy)]
pub struct TabDragState {
    pub tab_idx: usize,
    pub start_x: f32,
    pub start_y: f32,
    pub current_y: f32,
    pub active: bool,
}

/// Armed outgoing Windows OLE file/folder drag awaiting the 6px drag threshold.
#[derive(Debug, Clone)]
pub struct PendingFileDrag {
    pub start: Point<Pixels>,
    pub row_idx: usize,
    pub paths: Vec<PathBuf>,
    pub collapse_on_up: bool,
}

/// Unified interactive drag & resize state stored on [`ExplorerApp`].
#[derive(Debug, Default)]
pub struct DragUiState {
    pub resizing_col: Option<(usize, f32, f32)>,
    pub resizing_sidebar: Option<(f32, f32)>,
    pub resizing_preview_pane: Option<(f32, f32)>,
    pub marquee: Option<MarqueeState>,
    pub dragging_tab: Option<TabDragState>,
    pub pending_file_drag: Option<PendingFileDrag>,
    pub list_col_scroll_handle: ScrollHandle,
    pub list_rows_per_col: usize,
    /// Monotonic revision bumped whenever user modifies Explorer preference overrides so an
    /// in-flight async Windows registry re-sync can never clobber newer user edits.
    pub prefs_rev: u64,
}

impl ExplorerApp {
    pub fn begin_marquee_select(&mut self, pos: Point<Pixels>, additive: bool) {
        if self.workspace.active_tab().is_virtual() {
            return;
        }
        let initial_selected = if additive {
            self.workspace.active_tab().selected_paths.clone()
        } else {
            HashSet::new()
        };
        self.drag.marquee = Some(MarqueeState {
            start: pos,
            current: pos,
            additive,
            initial_selected,
            active: false,
        });
    }

    /// Unified left-click & drag-arm handler shared across Details, List, and Icon Grid views.
    /// Preserves multi-selection when pressing an already-selected item so dragging moves/copies
    /// the entire selection (collapsing to that item on mouse-up if no drag occurs).
    pub fn handle_entry_left_mouse_down(
        &mut self,
        row_idx: usize,
        entry_path: PathBuf,
        is_dir: bool,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_context_menu(cx);
        self.focus_list(window, cx);
        let is_double =
            event.click_count >= 2 && !event.modifiers.control && !event.modifiers.shift;
        if is_double {
            self.drag.pending_file_drag = None;
            self.workspace
                .active_tab_mut()
                .select_row(row_idx, SelectionMode::Replace);
            self.refresh_preview_for_selection(cx);
            if event.modifiers.alt {
                self.show_properties_for(entry_path, window);
            } else {
                self.open_entry_path(entry_path, is_dir, window, cx);
            }
            cx.notify();
            return;
        }

        let no_mods = !event.modifiers.shift && !event.modifiers.control;
        let already_multi = no_mods && {
            let tab = self.workspace.active_tab();
            tab.is_selected(&entry_path) && tab.selected_paths.len() > 1
        };
        if !already_multi {
            let mode = if event.modifiers.shift {
                SelectionMode::Range
            } else if event.modifiers.control {
                SelectionMode::Toggle
            } else {
                SelectionMode::Replace
            };
            self.workspace.active_tab_mut().select_row(row_idx, mode);
            self.refresh_preview_for_selection(cx);
        }

        // Arm native OLE outgoing drag for real filesystem items (including real `.zip`/`.7z`/`.rar`
        // files; only reject virtual member paths nested inside an archive like `a.zip/foo.txt`).
        let is_renaming = self.renaming_path.is_some();
        let is_archive = self.workspace.active_tab().active_zip_root.is_some();
        if no_mods && !is_renaming && !is_archive {
            let paths: Vec<PathBuf> = self
                .workspace
                .active_tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.path.clone())
                .filter(|p| {
                    p.is_absolute()
                        && rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(p)
                            .is_none_or(|(_, inner)| inner.is_empty())
                })
                .collect();
            if !paths.is_empty() {
                self.drag.pending_file_drag = Some(PendingFileDrag {
                    start: event.position,
                    row_idx,
                    paths,
                    collapse_on_up: already_multi,
                });
            }
        } else {
            self.drag.pending_file_drag = None;
        }
        cx.notify();
    }

    pub fn begin_tab_drag(&mut self, tab_idx: usize, start_x: f32, start_y: f32) {
        if self.workspace.tabs().len() > 1 {
            self.drag.dragging_tab = Some(TabDragState {
                tab_idx,
                start_x,
                start_y,
                current_y: start_y,
                active: false,
            });
        }
    }

    /// Unified mouse-move handler for column/pane resizing, tab drag reordering, and marquee selection.
    pub fn handle_drag_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((start_x, start_w)) = self.drag.resizing_sidebar {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag.resizing_sidebar = None;
                self.persist_config();
            } else {
                let cur_x: f32 = event.position.x.into();
                self.config.sidebar_width = (start_w + (cur_x - start_x)).clamp(176.0, 360.0);
            }
            cx.notify();
            return;
        }
        if let Some((start_x, start_w)) = self.drag.resizing_preview_pane {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag.resizing_preview_pane = None;
                self.persist_config();
            } else {
                let cur_x: f32 = event.position.x.into();
                let vp_w: f32 = window.viewport_size().width.into();
                let sidebar_w = self.config.sidebar_width.clamp(176.0, 360.0);
                let max_w = (vp_w - sidebar_w - 280.0).clamp(220.0, 760.0);
                self.config.preview_pane_width = (start_w + (start_x - cur_x)).clamp(220.0, max_w);
            }
            cx.notify();
            return;
        }
        if let Some((idx, start_x, start_w)) = self.drag.resizing_col {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag.resizing_col = None;
                self.persist_config();
            } else if idx < self.config.col_widths.len() {
                let cur_x: f32 = event.position.x.into();
                let vp_w: f32 = window.viewport_size().width.into();
                let sidebar_w = self.config.sidebar_width.clamp(176.0, 360.0);
                let pane_w = if self.config.right_pane != RightPaneMode::None {
                    self.config.preview_pane_width.clamp(220.0, 760.0) + 5.0
                } else {
                    0.0
                };
                let avail = (vp_w - sidebar_w - pane_w - 48.0).max(360.0);
                let others: f32 = self
                    .config
                    .col_widths
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &w)| (i != idx).then_some(w))
                    .sum();
                let min_w = if idx == 0 { 120.0 } else { 64.0 };
                let max_w = (avail - others).max(min_w).min(720.0);
                self.config.col_widths[idx] = (start_w + (cur_x - start_x)).clamp(min_w, max_w);
            }
            cx.notify();
            return;
        }
        if let Some(mut td) = self.drag.dragging_tab {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag.dragging_tab = None;
                cx.notify();
                return;
            }
            let cur_x: f32 = event.position.x.into();
            let cur_y: f32 = event.position.y.into();
            td.current_y = cur_y;
            let delta = cur_x - td.start_x;
            if !td.active && (delta.abs() >= 14.0 || (cur_y - td.start_y).abs() >= 24.0) {
                td.active = true;
            }
            if td.active {
                let count = self.workspace.tabs().len();
                let vp_w: f32 = window.viewport_size().width.into();
                let slot_w = ((vp_w - 300.0) / count.max(1) as f32).clamp(164.0, 236.0);
                let threshold = slot_w * 0.55;
                if delta >= threshold
                    && td.tab_idx + 1 < count
                    && self.workspace.move_tab(td.tab_idx, td.tab_idx + 1)
                {
                    td.tab_idx += 1;
                    td.start_x += slot_w;
                    self.sync_saved_tabs_config();
                    self.persist_config();
                } else if delta <= -threshold
                    && td.tab_idx > 0
                    && self.workspace.move_tab(td.tab_idx, td.tab_idx - 1)
                {
                    td.tab_idx -= 1;
                    td.start_x -= slot_w;
                    self.sync_saved_tabs_config();
                    self.persist_config();
                }
            }
            self.drag.dragging_tab = Some(td);
            cx.notify();
            return;
        }
        if let Some(ref pfd) = self.drag.pending_file_drag {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag.pending_file_drag = None;
                return;
            }
            let dx = f32::from(event.position.x) - f32::from(pfd.start.x);
            let dy = f32::from(event.position.y) - f32::from(pfd.start.y);
            if (dx.abs() >= 6.0 || dy.abs() >= 6.0)
                && let Some(armed) = self.drag.pending_file_drag.take()
                && !armed.paths.is_empty()
                && !OLE_DRAG_IN_PROGRESS.swap(true, Ordering::AcqRel)
            {
                struct DragInProgressGuard;
                impl Drop for DragInProgressGuard {
                    fn drop(&mut self) {
                        OLE_DRAG_IN_PROGRESS.store(false, Ordering::Release);
                    }
                }
                let drag_guard = DragInProgressGuard;
                let paths = armed.paths;
                // Launch Win32 `DoDragDrop` on the STA UI thread outside any GPUI `AppCell`
                // borrow so cross-window & subfolder `IDropTarget` callbacks never panic.
                cx.foreground_executor()
                    .spawn(async move {
                        let _guard = drag_guard;
                        if let Err(err) = rs_explorer_shell::start_ole_drag_files(paths) {
                            log::warn!("OLE drag-out ended with error: {err}");
                        }
                    })
                    .detach();
            }
            return;
        }
        if self.drag.marquee.is_some() {
            if event.pressed_button != Some(MouseButton::Left) {
                self.finish_marquee_select(cx);
                return;
            }
            self.update_marquee_select(event.position, window, cx);
        }
    }

    pub fn handle_drag_mouse_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.drag.resizing_col.take().is_some() {
            changed = true;
        }
        if self.drag.resizing_sidebar.take().is_some() {
            changed = true;
        }
        if self.drag.resizing_preview_pane.take().is_some() {
            changed = true;
        }
        if changed {
            self.persist_config();
            cx.notify();
        }
        if let Some(td) = self.drag.dragging_tab.take() {
            // Dragging a tab vertically below the 38px titlebar strip detaches it into a new window.
            if td.active && td.current_y - td.start_y > 48.0 && self.workspace.tabs().len() > 1 {
                self.detach_tab_to_new_window(td.tab_idx, window, cx);
            } else {
                cx.notify();
            }
        }
        if let Some(pfd) = self.drag.pending_file_drag.take()
            && pfd.collapse_on_up
        {
            self.workspace
                .active_tab_mut()
                .select_row(pfd.row_idx, SelectionMode::Replace);
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
        if self.drag.marquee.is_some() {
            self.finish_marquee_select(cx);
        }
    }

    fn finish_marquee_select(&mut self, cx: &mut Context<Self>) {
        if let Some(mq) = self.drag.marquee.take()
            && mq.active
        {
            self.refresh_preview_for_selection(cx);
            cx.notify();
        }
    }

    fn active_list_viewport_bounds(&self) -> Bounds<Pixels> {
        match self.config.view_mode {
            ViewMode::Details => self.list_scroll_handle.0.borrow().base_handle.bounds(),
            ViewMode::List => self.drag.list_col_scroll_handle.bounds(),
            _ => self.grid_scroll_handle.0.borrow().base_handle.bounds(),
        }
    }

    fn update_marquee_select(
        &mut self,
        pos: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (sx, sy, cx_f, cy_f, additive, initial) = {
            let Some(ref mut mq) = self.drag.marquee else {
                return;
            };
            mq.current = pos;
            let sx: f32 = mq.start.x.into();
            let sy: f32 = mq.start.y.into();
            let cx_f: f32 = pos.x.into();
            let cy_f: f32 = pos.y.into();
            if !mq.active && ((cx_f - sx).abs() >= 5.0 || (cy_f - sy).abs() >= 5.0) {
                mq.active = true;
            }
            if !mq.active {
                return;
            }
            (sx, sy, cx_f, cy_f, mq.additive, mq.initial_selected.clone())
        };

        let (min_x, max_x) = (sx.min(cx_f), sx.max(cx_f));
        let (min_y, max_y) = (sy.min(cy_f), sy.max(cy_f));
        let hits = self.compute_marquee_hit_rows(min_x, max_x, min_y, max_y, window);

        let tab = self.workspace.active_tab_mut();
        let mut next_selected = if additive { initial } else { HashSet::new() };
        let mut last_hit = None;
        for row_idx in hits {
            if let Some(entry) = tab.visible_entry(row_idx) {
                let p = entry.path.clone();
                if additive {
                    if !next_selected.remove(&p) {
                        next_selected.insert(p);
                    }
                } else {
                    next_selected.insert(p);
                }
                last_hit = Some(row_idx);
            }
        }
        tab.selected_paths = next_selected;
        if let Some(last) = last_hit {
            tab.focused_index = Some(last);
            tab.anchor_index = Some(last);
        } else if !additive {
            tab.focused_index = None;
            tab.anchor_index = None;
        }
        cx.notify();
    }

    fn compute_marquee_hit_rows(
        &self,
        min_x: f32,
        max_x: f32,
        min_y: f32,
        max_y: f32,
        window: &Window,
    ) -> Vec<usize> {
        let tab = self.workspace.active_tab();
        let item_count = tab.visible_len();
        if item_count == 0 {
            return Vec::new();
        }
        match self.config.view_mode {
            ViewMode::Details => {
                let state = self.list_scroll_handle.0.borrow();
                let bounds = state.base_handle.bounds();
                let scroll_y: f32 = (-state.base_handle.offset().y).into();
                let row_h = state
                    .last_item_size
                    .map(|s| f32::from(s.item.height))
                    .filter(|&h| h > 1.0)
                    .unwrap_or(if self.config.compact_mode { 26.0 } else { 30.0 });
                let show_checks = self.config.item_checkboxes;
                let gutter_w = if show_checks { 8.0 } else { 20.0 };
                let vp_w: f32 = window.viewport_size().width.into();
                let sidebar_w = self.config.sidebar_width.clamp(180.0, 340.0);
                let cols =
                    effective_col_widths(self.config.col_widths, (vp_w - sidebar_w).max(360.0));
                let row_left = f32::from(bounds.origin.x) + gutter_w;
                let extra_cols = if self.config.show_col_created && !tab.is_deep_search() {
                    crate::file_list::EXTRA_CREATED_COL_W
                } else {
                    0.0
                } + if self.config.show_col_attributes {
                    crate::file_list::EXTRA_ATTRS_COL_W
                } else {
                    0.0
                };
                let row_right = row_left
                    + cols.iter().sum::<f32>()
                    + extra_cols
                    + if show_checks { 24.0 } else { 0.0 };
                let grouped = (self.config.group_by != GroupBy::None).then(|| {
                    build_display_rows(
                        &tab.all_entries,
                        &tab.visible_indices,
                        self.config.group_by,
                        &self.collapsed_groups,
                    )
                });
                let total_slots = grouped.as_ref().map_or(item_count, Vec::len);
                let Some(range) = intersect_details_slots(
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    row_left,
                    row_right,
                    f32::from(bounds.origin.y),
                    scroll_y,
                    row_h,
                    total_slots,
                ) else {
                    return Vec::new();
                };
                if let Some(rows) = grouped {
                    range
                        .filter_map(|slot| match rows.get(slot) {
                            Some(DisplayRow::Entry { visible_row }) => Some(*visible_row),
                            _ => None,
                        })
                        .collect()
                } else {
                    range.collect()
                }
            }
            ViewMode::List => {
                let bounds = self.drag.list_col_scroll_handle.bounds();
                let scroll_x: f32 = (-self.drag.list_col_scroll_handle.offset().x).into();
                let vp_h = f32::from(window.viewport_size().height);
                let rows_per_col = (((vp_h - 160.0).max(160.0) / 25.0).floor() as usize).max(1);
                intersect_list_column_indices(
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    scroll_x,
                    rows_per_col,
                    item_count,
                )
            }
            mode => {
                let state = self.grid_scroll_handle.0.borrow();
                let bounds = state.base_handle.bounds();
                let scroll_y: f32 = (-state.base_handle.offset().y).into();
                let (card_w, gap_x, row_h) = grid_layout_metrics(mode);
                intersect_grid_indices(
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    scroll_y,
                    card_w,
                    gap_x,
                    row_h,
                    self.grid_cols.max(1),
                    item_count,
                )
            }
        }
    }

    /// Render the translucent Windows 11 Fluent rubber-band marquee overlay clipped to the list.
    pub fn render_marquee_overlay(&self, theme: &ExplorerTheme) -> Option<AnyElement> {
        let mq = self.drag.marquee.as_ref().filter(|m| m.active)?;
        let bounds = self.active_list_viewport_bounds();
        let bx0 = f32::from(bounds.origin.x);
        let by0 = f32::from(bounds.origin.y);
        let bx1 = bx0 + f32::from(bounds.size.width);
        let by1 = by0 + f32::from(bounds.size.height);
        if bx1 <= bx0 || by1 <= by0 {
            return None;
        }
        let sx: f32 = mq.start.x.into();
        let sy: f32 = mq.start.y.into();
        let cx_f: f32 = mq.current.x.into();
        let cy_f: f32 = mq.current.y.into();
        let x0 = sx.min(cx_f).clamp(bx0, bx1);
        let y0 = sy.min(cy_f).clamp(by0, by1);
        let x1 = sx.max(cx_f).clamp(bx0, bx1);
        let y1 = sy.max(cy_f).clamp(by0, by1);
        let w = (x1 - x0).max(1.0);
        let h = (y1 - y0).max(1.0);
        let mut fill = theme.accent;
        fill.a = 0.16;

        Some(
            div()
                .absolute()
                .left(px(x0))
                .top(px(y0))
                .w(px(w))
                .h(px(h))
                .rounded(px(2.0))
                .bg(fill)
                .border_1()
                .border_color(theme.accent)
                .into_any_element(),
        )
    }
}
