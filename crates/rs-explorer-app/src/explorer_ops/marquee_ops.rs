use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use gpui::{
    AnyElement, Bounds, Context, IntoElement, MouseButton, MouseMoveEvent, Pixels, Point,
    ScrollHandle, Styled, Window, div, px,
};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::sort::GroupBy;
use rs_explorer_view::{DisplayRow, build_display_rows};

use crate::explorer_view::ExplorerApp;
use crate::file_list::effective_col_widths;
use crate::theme::ExplorerTheme;
use crate::views::grid_cell_metrics;

/// Active mouse rubber-band marquee multi-selection state.
#[derive(Debug, Clone)]
pub struct MarqueeState {
    pub start: Point<Pixels>,
    pub current: Point<Pixels>,
    pub additive: bool,
    pub initial_selected: HashSet<PathBuf>,
    pub active: bool,
}

/// Active titlebar tab drag-reordering state.
#[derive(Debug, Clone, Copy)]
pub struct TabDragState {
    pub tab_idx: usize,
    pub start_x: f32,
    pub active: bool,
}

/// Unified interactive drag & resize state stored on [`ExplorerApp`].
#[derive(Debug, Default)]
pub struct DragUiState {
    pub resizing_col: Option<(usize, f32, f32)>,
    pub resizing_sidebar: Option<(f32, f32)>,
    pub resizing_preview_pane: Option<(f32, f32)>,
    pub marquee: Option<MarqueeState>,
    pub dragging_tab: Option<TabDragState>,
    pub list_col_scroll_handle: ScrollHandle,
}

/// Compute vertical slot indices intersected by a marquee box in Details view.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn intersect_details_slots(
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    row_left: f32,
    row_right: f32,
    list_top: f32,
    scroll_y: f32,
    row_h: f32,
    total_slots: usize,
) -> Option<RangeInclusive<usize>> {
    if total_slots == 0
        || row_h <= 1.0
        || max_x < row_left
        || min_x > row_right
        || max_y <= list_top
    {
        return None;
    }
    let vis_top = min_y.max(list_top);
    let content_top = (vis_top - list_top + scroll_y).max(0.0);
    let content_bot = max_y - list_top + scroll_y;
    if content_bot <= 0.0 || content_bot <= content_top {
        return None;
    }
    let first = (content_top / row_h).floor() as usize;
    let last = ((content_bot - 0.5).max(0.0) / row_h).floor() as usize;
    if first >= total_slots {
        return None;
    }
    Some(first..=last.min(total_slots - 1))
}

/// Compute visible item indices intersected by a marquee box in row-major Icon Grid / Tiles / Content views.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn intersect_grid_indices(
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    origin_x: f32,
    origin_y: f32,
    scroll_y: f32,
    cell_w: f32,
    row_h: f32,
    cols: usize,
    item_count: usize,
) -> Vec<usize> {
    if item_count == 0 || cols == 0 || row_h <= 1.0 || cell_w <= 1.0 || max_y <= origin_y {
        return Vec::new();
    }
    let vis_top = min_y.max(origin_y);
    let content_top = (vis_top - origin_y + scroll_y).max(0.0);
    let content_bot = max_y - origin_y + scroll_y;
    if content_bot <= 0.0 || content_bot <= content_top {
        return Vec::new();
    }
    let total_rows = item_count.div_ceil(cols);
    let first_row = (content_top / row_h).floor() as usize;
    if first_row >= total_rows {
        return Vec::new();
    }
    let last_row = (((content_bot - 0.5).max(0.0) / row_h).floor() as usize).min(total_rows - 1);

    let pad_x = 20.0_f32;
    let gap_x = 8.0_f32;
    let mut hits = Vec::new();
    for r in first_row..=last_row {
        for c in 0..cols {
            let idx = r.saturating_mul(cols) + c;
            if idx >= item_count {
                break;
            }
            let x0 = origin_x + pad_x + (c as f32) * (cell_w + gap_x);
            let x1 = x0 + cell_w;
            if max_x >= x0 && min_x <= x1 {
                hits.push(idx);
            }
        }
    }
    hits
}

/// Compute visible item indices intersected by a marquee box in column-major `ViewMode::List`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn intersect_list_column_indices(
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    origin_x: f32,
    origin_y: f32,
    scroll_x: f32,
    rows_per_col: usize,
    item_count: usize,
) -> Vec<usize> {
    if item_count == 0 || rows_per_col == 0 || max_x <= origin_x || max_y <= origin_y {
        return Vec::new();
    }
    let vis_min_x = min_x.max(origin_x);
    let vis_min_y = min_y.max(origin_y);
    let col_w = 232.0_f32;
    let col_gap = 12.0_f32;
    let pad_x = 16.0_f32;
    let pad_y = 8.0_f32;
    let row_h = 25.0_f32;
    let total_cols = item_count.div_ceil(rows_per_col).min(64);
    let mut hits = Vec::new();

    for col in 0..total_cols {
        let x0 = origin_x + pad_x - scroll_x + (col as f32) * (col_w + col_gap);
        let x1 = x0 + col_w;
        if max_x < x0 || vis_min_x > x1 {
            continue;
        }
        let rel_top = (vis_min_y - origin_y - pad_y).max(0.0);
        let rel_bot = max_y - origin_y - pad_y;
        if rel_bot <= 0.0 || rel_bot <= rel_top {
            continue;
        }
        let first_r = (rel_top / row_h).floor() as usize;
        let last_r = (((rel_bot - 0.5).max(0.0) / row_h).floor() as usize).min(rows_per_col - 1);
        for r in first_r..=last_r {
            let idx = col.saturating_mul(rows_per_col) + r;
            if idx < item_count {
                hits.push(idx);
            }
        }
    }
    hits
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

    pub fn begin_tab_drag(&mut self, tab_idx: usize, start_x: f32) {
        if self.workspace.tabs().len() > 1 {
            self.drag.dragging_tab = Some(TabDragState {
                tab_idx,
                start_x,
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
            let delta = cur_x - td.start_x;
            if !td.active && delta.abs() >= 14.0 {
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
        if self.drag.marquee.is_some() {
            if event.pressed_button != Some(MouseButton::Left) {
                self.finish_marquee_select(cx);
                return;
            }
            self.update_marquee_select(event.position, window, cx);
        }
    }

    pub fn handle_drag_mouse_up(&mut self, cx: &mut Context<Self>) {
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
        if self.drag.dragging_tab.take().is_some() {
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
                let row_right =
                    row_left + cols.iter().sum::<f32>() + if show_checks { 24.0 } else { 0.0 };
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
                let (cell_w, row_h) = grid_cell_metrics(mode);
                intersect_grid_indices(
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    scroll_y,
                    cell_w,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_marquee_intersects_exact_rows_and_ignores_right_whitespace() {
        let miss = intersect_details_slots(
            700.0, 820.0, 140.0, 260.0, 244.0, 660.0, 120.0, 0.0, 30.0, 20,
        );
        assert_eq!(miss, None);

        let hit = intersect_details_slots(
            300.0, 720.0, 155.0, 235.0, 244.0, 660.0, 120.0, 60.0, 30.0, 20,
        );
        // content_top = 155-120+60 = 95 (slot 3), content_bot = 235-120+60 = 175 (slot 5)
        assert_eq!(hit, Some(3..=5));

        // Dragging wholly above the scrolled list header must never select scrolled-off rows.
        let above_header = intersect_details_slots(
            300.0, 500.0, 40.0, 90.0, 244.0, 660.0, 120.0, 300.0, 30.0, 20,
        );
        assert_eq!(above_header, None);
    }

    #[test]
    fn grid_and_list_marquee_intersect_expected_tiles() {
        let grid_hits = intersect_grid_indices(
            260.0, 420.0, 130.0, 260.0, 224.0, 120.0, 0.0, 120.0, 108.0, 4, 10,
        );
        assert_eq!(grid_hits, vec![0, 1, 4, 5]);

        let list_hits =
            intersect_list_column_indices(240.0, 500.0, 130.0, 180.0, 224.0, 120.0, 0.0, 5, 12);
        assert_eq!(list_hits, vec![0, 1, 2, 5, 6, 7]);
    }
}
