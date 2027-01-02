use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use rs_explorer_core::config::{RightPaneMode, ViewMode};

use crate::explorer_view::ExplorerApp;
use crate::theme::ExplorerTheme;
use crate::views::build_grid_card;

/// Native Windows 11 `List` view: horizontally virtualized vertical column-major flow.
/// Renders only visible columns + buffer with spacers so folders with 100k+ items never truncate.
pub fn render_list_mode(
    app: &mut ExplorerApp,
    item_count: usize,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> AnyElement {
    const COL_W: f32 = 232.0;
    const COL_GAP: f32 = 12.0;
    const COL_STRIDE: f32 = COL_W + COL_GAP;
    let vp_h = f32::from(window.viewport_size().height);
    let avail_h = (vp_h - 160.0).max(160.0);
    let rows_per_col = ((avail_h / 25.0).floor() as usize).max(1);
    let col_count = item_count.div_ceil(rows_per_col);
    app.grid_cols = col_count;
    app.drag.list_rows_per_col = rows_per_col;

    let pane_w = if app.config.right_pane != RightPaneMode::None {
        app.config.preview_pane_width.clamp(220.0, 760.0) + 5.0
    } else {
        0.0
    };
    let avail_w = (f32::from(window.viewport_size().width)
        - app.config.sidebar_width.clamp(160.0, 420.0)
        - pane_w)
        .max(COL_STRIDE);
    let scroll_x = f32::from(-app.drag.list_col_scroll_handle.offset().x).max(0.0);
    let first_col = ((scroll_x / COL_STRIDE).floor() as usize)
        .saturating_sub(2)
        .min(col_count);
    let vis_cols = ((avail_w / COL_STRIDE).ceil() as usize + 5).max(8);
    let end_col = (first_col + vis_cols).min(col_count);
    let left_spacer = (first_col as f32) * COL_STRIDE;
    let right_spacer = (col_count.saturating_sub(end_col) as f32) * COL_STRIDE;

    let mut columns: Vec<AnyElement> = Vec::with_capacity(end_col - first_col + 2);
    if left_spacer > 0.0 {
        columns.push(
            div()
                .w(px((left_spacer - COL_GAP).max(0.0)))
                .h_full()
                .flex_none()
                .into_any_element(),
        );
    }
    for col in first_col..end_col {
        let start = col.saturating_mul(rows_per_col);
        let end = (start + rows_per_col).min(item_count);
        let mut col_items: Vec<AnyElement> = Vec::with_capacity(end - start);
        for row_idx in start..end {
            if let Some(card) = build_grid_card(app, row_idx, ViewMode::List, theme, cx) {
                col_items.push(card);
            }
        }
        columns.push(
            div()
                .w(px(COL_W))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .children(col_items)
                .into_any_element(),
        );
    }
    if right_spacer > 0.0 {
        columns.push(
            div()
                .w(px((right_spacer - COL_GAP).max(0.0)))
                .h_full()
                .flex_none()
                .into_any_element(),
        );
    }

    div()
        .id("icon-list-surface")
        .flex_1()
        .h_full()
        .bg(theme.content_bg)
        .overflow_x_scroll()
        .track_scroll(&app.drag.list_col_scroll_handle)
        .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
        .px_4()
        .py_2()
        .flex()
        .items_start()
        .gap(px(COL_GAP))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.dismiss_context_menu(cx);
                if !event.modifiers.control && !event.modifiers.shift {
                    this.workspace.active_tab_mut().clear_selection();
                }
                this.begin_marquee_select(event.position, event.modifiers.control);
                this.focus_list(window, cx);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.open_background_context_menu(event.position, window, cx);
            }),
        )
        .children(columns)
        .into_any_element()
}
