use std::sync::Arc;

use gpui::{
    Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, RenderImage, StatefulInteractiveElement, Styled, Window, div, img, prelude::*,
    px, uniform_list,
};
use rs_explorer_core::entry::{FileEntry, format_list_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::sort::{SortColumn, SortDirection};
use rs_explorer_view::SelectionMode;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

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
                .pl(px(20.0))
                .pr(px(16.0))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(theme.border_subtle)
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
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
                )),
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
                        item_count,
                        cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                            let mut rows = Vec::with_capacity(range.len());
                            for row_idx in range {
                                let Some(entry) =
                                    this.workspace.active_tab().visible_entry(row_idx).cloned()
                                else {
                                    continue;
                                };
                                let icon = this.icon_cache.entry_icon_for_path(
                                    &entry.path,
                                    &entry.extension,
                                    entry.is_dir(),
                                );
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
                                rows.push(render_row(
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
                                ));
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
                        this.resizing_col = Some((col_idx, start_x, start_w));
                        cx.notify();
                    }),
                )
                .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border_subtle)),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    app: &ExplorerApp,
    row_idx: usize,
    entry: &FileEntry,
    icon: Option<Arc<RenderImage>>,
    kind_text: String,
    selected: bool,
    focused: bool,
    renaming: bool,
    menu_open: bool,
    col_widths: [f32; 4],
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let is_dir = entry.is_dir();
    let hidden_opacity = if entry.attributes.hidden { 0.56 } else { 1.0 };
    let row_height = if app.config.compact_mode {
        (theme.row_height - 4.0).max(24.0)
    } else {
        theme.row_height
    };
    let hide_never_show_ext =
        !is_dir && matches!(entry.extension.as_str(), "lnk" | "url" | "pif" | "scf");
    let display_name = if !is_dir && (app.config.hide_file_ext || hide_never_show_ext) {
        entry.name[..entry.rename_selection_end()].to_string()
    } else {
        entry.display_label().to_string()
    };
    let size_text = entry.size.map(format_list_size).unwrap_or_default();
    let modified_text = format_timestamp(entry.modified_unix_secs);
    let entry_path = entry.path.clone();
    let cols_span: f32 = col_widths.iter().sum();

    // Native Windows 11 layout: left 20px gutter + exact 4-column interactive hit-box +
    // right-side white space that NEVER swallows empty-space clicks or background context menus.
    div()
        .id(("row-line", row_idx))
        .h(px(row_height))
        .w_full()
        .flex()
        .items_center()
        .child(div().w(px(20.0)).h_full().flex_none())
        .child(
            div()
                .id(("row", row_idx))
                .w(px(cols_span))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .opacity(hidden_opacity)
                .rounded(px(4.0))
                .bg(if selected {
                    if menu_open {
                        theme.row_hover_bg
                    } else {
                        theme.row_selected_bg
                    }
                } else {
                    ExplorerTheme::transparent()
                })
                .border_1()
                .border_color(if focused && !menu_open {
                    theme.accent_soft
                } else {
                    ExplorerTheme::transparent()
                })
                .hover(|s| {
                    s.bg(if selected {
                        theme.row_selected_hover_bg
                    } else {
                        theme.row_hover_bg
                    })
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.dismiss_context_menu(cx);
                        this.focus_list(window, cx);
                        let mode = if event.modifiers.shift {
                            SelectionMode::Range
                        } else if event.modifiers.control {
                            SelectionMode::Toggle
                        } else {
                            SelectionMode::Replace
                        };
                        this.workspace.active_tab_mut().select_row(row_idx, mode);
                        this.refresh_preview_for_selection(cx);
                        if event.click_count >= 2
                            && !event.modifiers.control
                            && !event.modifiers.shift
                        {
                            this.open_entry_path(entry_path.clone(), is_dir, window, cx);
                        }
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_row_context_menu(row_idx, event.position, window, cx);
                    }),
                )
                // Column 1: Optional Checkbox + Real Windows system icon + Localized Name
                .child(
                    div()
                        .w(px(col_widths[0]))
                        .flex_none()
                        .pl_1()
                        .pr_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .when(app.config.item_checkboxes, |el| {
                            el.child(
                                div()
                                    .font_family(theme.icon_font.clone())
                                    .text_size(px(12.0))
                                    .text_color(if selected {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .child(if selected {
                                        fluent_icons::CHECKBOX_CHECKED
                                    } else {
                                        fluent_icons::CHECKBOX
                                    }),
                            )
                        })
                        .child(
                            div()
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(if let Some(sys_icon) = icon {
                                    img(sys_icon)
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .flex_none()
                                        .into_any_element()
                                } else {
                                    div()
                                        .font_family(theme.icon_font.clone())
                                        .text_size(px(14.0))
                                        .text_color(if is_dir {
                                            theme.folder_tint
                                        } else {
                                            theme.text_secondary
                                        })
                                        .child(if is_dir {
                                            fluent_icons::FOLDER
                                        } else {
                                            fluent_icons::DOCUMENT
                                        })
                                        .into_any_element()
                                }),
                        )
                        .child(if renaming {
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(24.0))
                                .px_1()
                                .flex()
                                .items_center()
                                .rounded(px(4.0))
                                .bg(theme.input_bg)
                                .border_1()
                                .border_color(theme.accent)
                                .child(app.rename_input.clone())
                                .into_any_element()
                        } else {
                            let parent_hint = app.workspace.active_tab().is_deep_search().then(|| {
                                entry
                                    .path
                                    .parent()
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            });
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_primary)
                                        .whitespace_nowrap()
                                        .child(display_name),
                                )
                                .when_some(
                                    parent_hint.filter(|p| !p.is_empty()),
                                    |el, parent| {
                                        el.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child(parent),
                                        )
                                    },
                                )
                                .into_any_element()
                        }),
                )
                .child(
                    div()
                        .w(px(col_widths[1]))
                        .flex_none()
                        .px_2()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(modified_text),
                )
                .child(
                    div()
                        .w(px(col_widths[2]))
                        .flex_none()
                        .px_2()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(kind_text),
                )
                .child(
                    div()
                        .w(px(col_widths[3]))
                        .flex_none()
                        .px_2()
                        .flex()
                        .justify_end()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(size_text),
                ),
        )
        .child(div().flex_1().h_full())
}
