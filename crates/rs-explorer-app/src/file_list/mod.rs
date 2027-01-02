mod list_mode;
pub mod marquee_geom;
mod quick_look;
mod row;

use std::sync::Arc;

use gpui::{
    AnyElement, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::*, px, uniform_list,
};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::sort::{GroupBy, SortColumn, SortDirection};
use rs_explorer_view::{DisplayRow, build_display_rows};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons, win11_checkbox_box};
use crate::views::ActivePopover;

pub const EXTRA_CREATED_COL_W: f32 = 144.0;
pub const EXTRA_ATTRS_COL_W: f32 = 72.0;

pub use self::list_mode::render_list_mode;
pub use self::quick_look::render_quick_look;
use self::row::render_row;

/// Compute effective rendered column widths: preserves exact user-configured widths on normal
/// desktop windows (keeping generous white space on the right of `Size` for empty-space clicks
/// & background context menus, just like native Windows 11 Explorer), and scales proportionally
/// only when the viewport shrinks narrower than the total column span.
#[must_use]
pub fn effective_col_widths(configured: [f32; 4], pane_width: f32) -> [f32; 4] {
    let total: f32 = configured.iter().sum();
    let max_span = (pane_width - 36.0).max(320.0);
    if total <= max_span {
        return configured;
    }
    let scale = max_span / total;
    let mins = [120.0_f32, 76.0, 64.0, 56.0];
    [
        (configured[0] * scale).max(mins[0]),
        (configured[1] * scale).max(mins[1]),
        (configured[2] * scale).max(mins[2]),
        (configured[3] * scale).max(mins[3]),
    ]
}

/// High-FPS virtualized Details view faithfully matching Windows 11 File Explorer:
/// row hit-boxes span ONLY the 4 columns (`Name + Date + Type + Size`), leaving native white space
/// on the right and left gutter always free for deselecting & opening directory background menus.
pub fn render_file_list(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let tab = app.workspace.active_tab();
    let item_count = tab.visible_len();
    let sort_col = tab.sort_column;
    let sort_dir = tab.sort_direction;
    let error_message = tab.error_message.clone();
    let is_loading = tab.is_loading;
    let has_filter = !tab.filter_query.trim().is_empty() || tab.is_deep_search();
    let vp_w: f32 = window.viewport_size().width.into();
    let sidebar_w = app.config.sidebar_width.clamp(180.0, 340.0);
    let col_widths = effective_col_widths(app.config.col_widths, (vp_w - sidebar_w).max(360.0));
    let show_checks = app.config.item_checkboxes;
    let selected_count = tab.selected_paths.len();
    let all_selected = item_count > 0 && selected_count >= item_count;
    let partial_selected = selected_count > 0 && selected_count < item_count;
    let theme_copy = theme.clone();

    div()
        .flex_1()
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.content_bg)
        .overflow_hidden()
        .child(
            div()
                .h(px(32.0))
                .w_full()
                .pl(if show_checks { px(8.0) } else { px(20.0) })
                .pr(px(16.0))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(theme.border_subtle)
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.dismiss_context_menu(cx);
                        this.active_popover = Some(ActivePopover::ColumnPicker {
                            x: f32::from(event.position.x),
                        });
                        cx.notify();
                    }),
                )
                .when(show_checks, |el| {
                    el.child(
                        div()
                            .id("header-select-all-chk")
                            .w(px(24.0))
                            .h_full()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if all_selected {
                                        this.workspace.active_tab_mut().clear_selection();
                                    } else {
                                        this.workspace.active_tab_mut().select_all();
                                    }
                                    this.refresh_preview_for_selection(cx);
                                    cx.notify();
                                }),
                            )
                            .child(win11_checkbox_box(all_selected, partial_selected, theme)),
                    )
                })
                .child(sort_header(
                    "col-name",
                    0,
                    s.col_name,
                    SortColumn::Name,
                    sort_col,
                    sort_dir,
                    col_widths[0],
                    theme,
                    cx,
                ))
                .child(sort_header(
                    "col-modified",
                    1,
                    s.col_modified,
                    SortColumn::Modified,
                    sort_col,
                    sort_dir,
                    col_widths[1],
                    theme,
                    cx,
                ))
                .child(sort_header(
                    "col-kind",
                    2,
                    s.col_type,
                    SortColumn::Kind,
                    sort_col,
                    sort_dir,
                    col_widths[2],
                    theme,
                    cx,
                ))
                .child(sort_header(
                    "col-size",
                    3,
                    s.col_size,
                    SortColumn::Size,
                    sort_col,
                    sort_dir,
                    col_widths[3],
                    theme,
                    cx,
                ))
                .when(app.config.show_col_created && !tab.is_deep_search(), |el| {
                    let arrow = if sort_col == SortColumn::Created {
                        match sort_dir {
                            SortDirection::Asc => " ▲",
                            SortDirection::Desc => " ▼",
                        }
                    } else {
                        ""
                    };
                    el.child(
                        div()
                            .id("col-created")
                            .w(px(EXTRA_CREATED_COL_W))
                            .flex_none()
                            .h_full()
                            .px_2()
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .cursor_pointer()
                            .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sort(SortColumn::Created, cx);
                            }))
                            .child(format!("{}{arrow}", s.col_created)),
                    )
                })
                .when(app.config.show_col_attributes, |el| {
                    el.child(
                        div()
                            .w(px(EXTRA_ATTRS_COL_W))
                            .flex_none()
                            .h_full()
                            .px_2()
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(s.col_attributes),
                    )
                }),
        )
        .child(if let Some(err) = error_message {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .px_6()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.danger)
                        .child(s.cannot_open_folder),
                )
                .child(div().text_xs().text_color(theme.text_secondary).child(err))
                .into_any_element()
        } else if item_count == 0 {
            let empty_text = if is_loading {
                s.loading_folder
            } else if has_filter {
                s.no_matching_items
            } else {
                s.empty_folder
            };
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.text_muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.focus_list(window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.open_background_context_menu(event.position, window, cx);
                    }),
                )
                .child(empty_text)
                .into_any_element()
        } else {
            let grouped_rows: Option<Arc<Vec<DisplayRow>>> = (app.config.group_by != GroupBy::None)
                .then(|| {
                    Arc::new(build_display_rows(
                        &tab.all_entries,
                        &tab.visible_indices,
                        app.config.group_by,
                        &app.collapsed_groups,
                    ))
                });
            let list_len = grouped_rows.as_ref().map_or(item_count, |rows| rows.len());
            div()
                .flex_1()
                .w_full()
                .overflow_hidden()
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
                .child(
                    uniform_list(
                        "file-entries-list",
                        list_len,
                        cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                            let mut rows: Vec<AnyElement> = Vec::with_capacity(range.len());
                            for slot_idx in range {
                                let row_idx = if let Some(ref disp) = grouped_rows {
                                    match disp.get(slot_idx) {
                                        Some(DisplayRow::GroupHeader {
                                            key,
                                            label,
                                            count,
                                            collapsed,
                                        }) => {
                                            rows.push(render_group_header(
                                                slot_idx,
                                                key.clone(),
                                                label.clone(),
                                                *count,
                                                *collapsed,
                                                &theme_copy,
                                                cx,
                                            ));
                                            continue;
                                        }
                                        Some(DisplayRow::Entry { visible_row }) => *visible_row,
                                        None => continue,
                                    }
                                } else {
                                    slot_idx
                                };
                                let Some(entry) =
                                    this.workspace.active_tab().visible_entry(row_idx).cloned()
                                else {
                                    continue;
                                };
                                let icon = this.icon_cache.entry_icon_for_entry(&entry);
                                let type_label = this
                                    .icon_cache
                                    .entry_type_name_for_path(
                                        &entry.path,
                                        &entry.extension,
                                        entry.is_dir(),
                                    )
                                    .map_or_else(|| entry.type_label(), str::to_string);
                                let selected = this.workspace.active_tab().is_selected(&entry.path);
                                let focused =
                                    this.workspace.active_tab().focused_index == Some(row_idx);
                                let renaming = this.renaming_path.as_ref() == Some(&entry.path);
                                let menu_open = this.context_menu.is_some();
                                rows.push(
                                    render_row(
                                        this,
                                        row_idx,
                                        &entry,
                                        icon,
                                        type_label,
                                        selected,
                                        focused,
                                        renaming,
                                        menu_open,
                                        col_widths,
                                        &theme_copy,
                                        cx,
                                    )
                                    .into_any_element(),
                                );
                            }
                            rows
                        }),
                    )
                    .track_scroll(&app.list_scroll_handle)
                    .h_full()
                    .w_full(),
                )
                .into_any_element()
        })
}

fn render_group_header(
    slot_idx: usize,
    key: String,
    label: String,
    count: usize,
    collapsed: bool,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> AnyElement {
    div()
        .id(("grp-hdr", slot_idx))
        .h(px(30.0))
        .w_full()
        .pl(px(16.0))
        .pr(px(24.0))
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_group_collapsed(key.clone(), cx);
            }),
        )
        .child(
            div()
                .font_family(theme.icon_font.clone())
                .text_size(px(9.0))
                .text_color(theme.text_muted)
                .child(if collapsed {
                    fluent_icons::CHEVRON_RIGHT
                } else {
                    fluent_icons::CHEVRON_DOWN
                }),
        )
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.accent)
                .whitespace_nowrap()
                .child(format!("{label} ({count})")),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme.border_subtle))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn sort_header(
    id: &'static str,
    col_idx: usize,
    label: &'static str,
    column: SortColumn,
    active_col: SortColumn,
    active_dir: SortDirection,
    width: f32,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let arrow = if active_col == column {
        match active_dir {
            SortDirection::Asc => " ▲",
            SortDirection::Desc => " ▼",
        }
    } else {
        ""
    };

    div()
        .w(px(width))
        .flex_none()
        .h_full()
        .flex()
        .items_center()
        .child(
            div()
                .id(id)
                .flex_1()
                .min_w_0()
                .h_full()
                .px_2()
                .flex()
                .items_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg).text_color(theme.text_primary))
                .when(column == SortColumn::Size, |el| el.justify_end())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_sort(column, cx);
                }))
                .child(format!("{label}{arrow}")),
        )
        .child(
            div()
                .id(("col-resize", col_idx))
                .w(px(6.0))
                .h_full()
                .flex_none()
                .cursor(CursorStyle::ResizeLeftRight)
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let start_x: f32 = event.position.x.into();
                        let start_w = this.config.col_widths[col_idx];
                        this.drag.resizing_col = Some((col_idx, start_x, start_w));
                        cx.notify();
                    }),
                )
                .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border_subtle)),
        )
}
