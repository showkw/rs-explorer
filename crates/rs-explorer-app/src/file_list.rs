use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    RenderImage, StatefulInteractiveElement, Styled, div, img, prelude::*, px, uniform_list,
};
use rs_explorer_core::entry::{FileEntry, format_size, format_timestamp};
use rs_explorer_core::sort::{SortColumn, SortDirection};
use rs_explorer_view::SelectionMode;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// High-FPS virtualized Details view faithfully matching Windows 11 File Explorer,
/// rendering real cached Windows Shell icons and Win11 left selection accent bars.
pub fn render_file_list(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let tab = app.workspace.active_tab();
    let item_count = tab.visible_len();
    let sort_col = tab.sort_column;
    let sort_dir = tab.sort_direction;
    let error_message = tab.error_message.clone();
    let is_loading = tab.is_loading;
    let has_filter = !tab.filter_query.trim().is_empty() || tab.is_deep_search();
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
                .px_3()
                .flex()
                .items_center()
                .border_b_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_secondary)
                .child(sort_header(
                    "col-name",
                    "名称",
                    SortColumn::Name,
                    sort_col,
                    sort_dir,
                    None,
                    true,
                    theme,
                    cx,
                ))
                .child(sort_header(
                    "col-modified",
                    "修改日期",
                    SortColumn::Modified,
                    sort_col,
                    sort_dir,
                    Some(150.0),
                    false,
                    theme,
                    cx,
                ))
                .child(sort_header(
                    "col-kind",
                    "类型",
                    SortColumn::Kind,
                    sort_col,
                    sort_dir,
                    Some(130.0),
                    false,
                    theme,
                    cx,
                ))
                .child(sort_header(
                    "col-size",
                    "大小",
                    SortColumn::Size,
                    sort_col,
                    sort_dir,
                    Some(104.0),
                    false,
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
                        .child("无法打开此目录"),
                )
                .child(div().text_xs().text_color(theme.text_secondary).child(err))
                .into_any_element()
        } else if item_count == 0 {
            let empty_text = if is_loading {
                "正在高速加载..."
            } else if has_filter {
                "没有匹配条件的项目（按 Enter 可深度搜索全部子目录）"
            } else {
                "此文件夹为空"
            };
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.text_muted)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, window, cx| {
                        this.open_background_context_menu(window, cx);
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
                    cx.listener(|this, _, window, cx| {
                        this.focus_list(window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, window, cx| {
                        this.open_background_context_menu(window, cx);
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
                                let icon = this
                                    .icon_cache
                                    .icon_for_entry(&entry.extension, entry.is_dir());
                                let selected = this.workspace.active_tab().is_selected(&entry.path);
                                let focused =
                                    this.workspace.active_tab().focused_index == Some(row_idx);
                                let renaming = this.renaming_path.as_ref() == Some(&entry.path);
                                rows.push(render_row(
                                    this,
                                    row_idx,
                                    &entry,
                                    icon,
                                    selected,
                                    focused,
                                    renaming,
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
    label: &'static str,
    column: SortColumn,
    active_col: SortColumn,
    active_dir: SortDirection,
    fixed_width: Option<f32>,
    flex_grow: bool,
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
        .id(id)
        .h_full()
        .px_2()
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(|s| s.bg(theme.row_hover_bg).text_color(theme.text_primary))
        .when(flex_grow, |el| el.flex_1().min_w(px(180.0)))
        .when_some(fixed_width, |el, w| el.w(px(w)).flex_none())
        .when(column == SortColumn::Size, |el| el.justify_end())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.toggle_sort(column, cx);
        }))
        .child(format!("{label}{arrow}"))
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    app: &ExplorerApp,
    row_idx: usize,
    entry: &FileEntry,
    icon: Option<Arc<RenderImage>>,
    selected: bool,
    focused: bool,
    renaming: bool,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let is_dir = entry.is_dir();
    let hidden_opacity = if entry.attributes.hidden { 0.58 } else { 1.0 };
    let size_text = entry.size.map(format_size).unwrap_or_default();
    let modified_text = format_timestamp(entry.modified_unix_secs);
    let kind_text = entry.type_label();
    let entry_path = entry.path.clone();

    div()
        .id(("row", row_idx))
        .h(px(theme.row_height))
        .w_full()
        .px_2()
        .flex()
        .items_center()
        .opacity(hidden_opacity)
        .rounded(px(4.0))
        .bg(if selected {
            theme.row_selected_bg
        } else {
            ExplorerTheme::transparent()
        })
        .border_1()
        .border_color(if focused {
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
                this.focus_list(window, cx);
                let mode = if event.modifiers.shift {
                    SelectionMode::Range
                } else if event.modifiers.control {
                    SelectionMode::Toggle
                } else {
                    SelectionMode::Replace
                };
                this.workspace.active_tab_mut().select_row(row_idx, mode);
                if event.click_count >= 2 && !event.modifiers.control && !event.modifiers.shift {
                    this.open_entry_path(entry_path.clone(), is_dir, window, cx);
                }
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.open_row_context_menu(row_idx, window, cx);
            }),
        )
        // Windows 11 left selection indicator pill
        .child(
            div()
                .w(px(3.0))
                .h(px(16.0))
                .mr_1p5()
                .rounded(px(2.0))
                .bg(if selected {
                    theme.accent
                } else {
                    ExplorerTheme::transparent()
                }),
        )
        // Column 1: Real Windows system icon + Name (or inline rename input)
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .pr_2()
                .flex()
                .items_center()
                .gap_2()
                .overflow_hidden()
                .child(if let Some(sys_icon) = icon {
                    img(sys_icon)
                        .w(px(16.0))
                        .h(px(16.0))
                        .flex_none()
                        .into_any_element()
                } else {
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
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
                })
                .child(if renaming {
                    div()
                        .flex_1()
                        .h(px(24.0))
                        .px_1p5()
                        .rounded(px(4.0))
                        .bg(theme.input_bg)
                        .border_1()
                        .border_color(theme.accent)
                        .child(app.rename_input.clone())
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_sm()
                        .text_color(theme.text_primary)
                        .child(entry.name.clone())
                        .into_any_element()
                }),
        )
        .child(
            div()
                .w(px(150.0))
                .flex_none()
                .px_2()
                .whitespace_nowrap()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(modified_text),
        )
        .child(
            div()
                .w(px(130.0))
                .flex_none()
                .px_2()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(kind_text),
        )
        .child(
            div()
                .w(px(104.0))
                .flex_none()
                .px_2()
                .flex()
                .justify_end()
                .whitespace_nowrap()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(size_text),
        )
}
