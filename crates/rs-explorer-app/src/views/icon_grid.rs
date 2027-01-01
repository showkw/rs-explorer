use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Styled, Window, div, img, prelude::*, px, uniform_list,
};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::entry::{format_list_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_view::SelectionMode;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons, win11_checkbox_box};

/// Single source of truth for Icon Grid / Tiles / Content cell dimensions `(cell_w, row_h)`.
#[must_use]
pub const fn grid_cell_metrics(mode: ViewMode) -> (f32, f32) {
    match mode {
        ViewMode::ExtraLargeIcons => (144.0_f32, 140.0_f32),
        ViewMode::LargeIcons => (120.0_f32, 108.0_f32),
        ViewMode::MediumIcons => (102.0_f32, 86.0_f32),
        ViewMode::Tiles => (248.0_f32, 64.0_f32),
        ViewMode::Content => (560.0_f32, 60.0_f32),
        ViewMode::SmallIcons | ViewMode::List | ViewMode::Details => (220.0_f32, 30.0_f32),
    }
}

/// Renders Windows 11 Icon Grid / List / Tiles / Content views (all non-Details `ViewMode`s)
/// using row-virtualized `uniform_list` so folders with 100k+ items never truncate or stall,
/// while supporting inline F2 / auto-rename and right-click on surrounding empty background.
pub fn render_icon_grid(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let mode = app.config.view_mode;
    let tab = app.workspace.active_tab();
    let item_count = tab.visible_len();
    let error_message = tab.error_message.clone();
    let is_loading = tab.is_loading;
    let has_filter = !tab.filter_query.trim().is_empty() || tab.is_deep_search();

    if let Some(err) = error_message {
        return div()
            .flex_1()
            .h_full()
            .bg(theme.content_bg)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.danger)
                    .child(s.cannot_open_folder),
            )
            .child(div().text_xs().text_color(theme.text_secondary).child(err))
            .into_any_element();
    }

    if item_count == 0 {
        let empty_text = if is_loading {
            s.loading_folder
        } else if has_filter {
            s.no_matching_items
        } else {
            s.empty_folder
        };
        return div()
            .flex_1()
            .h_full()
            .bg(theme.content_bg)
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(theme.text_muted)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_background_context_menu(event.position, window, cx);
                }),
            )
            .child(empty_text)
            .into_any_element();
    }

    // Native Windows 11 `List` view: vertical column-major multi-column flow (fills top-to-bottom
    // down Column 1 first, then flows rightward into Column 2, 3...) — completely distinct from
    // `SmallIcons` which fills left-to-right across horizontal rows!
    if mode == ViewMode::List {
        let vp_h = f32::from(window.viewport_size().height);
        let avail_h = (vp_h - 160.0).max(160.0);
        let rows_per_col = ((avail_h / 25.0).floor() as usize).max(1);
        let col_count = item_count.div_ceil(rows_per_col);
        app.grid_cols = col_count;

        let mut columns: Vec<AnyElement> = Vec::with_capacity(col_count.min(64));
        for col in 0..col_count.min(64) {
            let start = col.saturating_mul(rows_per_col);
            let end = (start + rows_per_col).min(item_count);
            let mut col_items: Vec<AnyElement> = Vec::with_capacity(end - start);
            for row_idx in start..end {
                if let Some(card) = build_grid_card(app, row_idx, mode, theme, cx) {
                    col_items.push(card);
                }
            }
            columns.push(
                div()
                    .w(px(232.0))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .children(col_items)
                    .into_any_element(),
            );
        }

        return div()
            .id("icon-list-surface")
            .flex_1()
            .h_full()
            .bg(theme.content_bg)
            .overflow_x_scroll()
            .track_scroll(&app.drag.list_col_scroll_handle)
            .px_4()
            .py_2()
            .flex()
            .items_start()
            .gap_3()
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
            .into_any_element();
    }

    let (cell_w, row_h) = grid_cell_metrics(mode);
    let pane_w = if app.config.right_pane != RightPaneMode::None {
        app.config.preview_pane_width.clamp(220.0, 760.0) + 5.0
    } else {
        0.0
    };
    let avail_w = (f32::from(window.viewport_size().width)
        - app.config.sidebar_width.clamp(160.0, 420.0)
        - pane_w
        - 40.0)
        .max(cell_w);
    let cols = if mode == ViewMode::Content {
        1usize
    } else {
        ((avail_w / cell_w).floor() as usize).max(1)
    };
    app.grid_cols = cols;
    let row_count = item_count.div_ceil(cols);

    let theme_copy = theme.clone();
    let list = uniform_list(
        "icon-grid-list",
        row_count,
        cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
            let total = this.workspace.active_tab().visible_len();
            let mut rows = Vec::with_capacity(range.len());
            for grid_row in range {
                let start = grid_row.saturating_mul(cols);
                let end = (start + cols).min(total);
                let mut cards: Vec<AnyElement> = Vec::with_capacity(cols);
                for row_idx in start..end {
                    if let Some(card) = build_grid_card(this, row_idx, mode, &theme_copy, cx) {
                        cards.push(card);
                    }
                }
                rows.push(
                    div()
                        .w_full()
                        .h(px(row_h))
                        .px_5()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(cards)
                        .child(div().flex_1().h_full()),
                );
            }
            rows
        }),
    )
    .track_scroll(&app.grid_scroll_handle)
    .flex_1()
    .h_full();

    div()
        .id("icon-grid-surface")
        .flex_1()
        .h_full()
        .bg(theme.content_bg)
        .flex()
        .flex_col()
        .pt_2()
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
        .child(list)
        .into_any_element()
}

fn build_grid_card(
    app: &mut ExplorerApp,
    row_idx: usize,
    mode: ViewMode,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Option<AnyElement> {
    let entry = app.workspace.active_tab().visible_entry(row_idx).cloned()?;
    let is_dir = entry.is_dir();
    let selected = app.workspace.active_tab().is_selected(&entry.path);
    let focused = app.workspace.active_tab().focused_index == Some(row_idx);
    let is_renaming = app.renaming_path.as_deref() == Some(entry.path.as_path());
    let hide_ext = app.config.hide_file_ext;
    let show_checks = app.config.item_checkboxes;
    let menu_open = app.context_menu.is_some();

    let use_large = matches!(
        mode,
        ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::MediumIcons | ViewMode::Tiles
    );
    let icon_px = match mode {
        ViewMode::ExtraLargeIcons => 96.0_f32,
        ViewMode::LargeIcons => 64.0_f32,
        ViewMode::MediumIcons => 44.0_f32,
        ViewMode::Tiles => 40.0_f32,
        ViewMode::Content => 32.0_f32,
        ViewMode::SmallIcons | ViewMode::List | ViewMode::Details => 16.0_f32,
    };

    let icon = if use_large {
        app.icon_cache
            .entry_large_icon_for_path(&entry.path, &entry.extension, is_dir)
    } else {
        app.icon_cache
            .entry_icon_for_path(&entry.path, &entry.extension, is_dir)
    };
    let type_label = app
        .icon_cache
        .entry_type_name_for_path(&entry.path, &entry.extension, is_dir)
        .map_or_else(|| entry.type_label(), str::to_string);
    let hide_never = !is_dir && matches!(entry.extension.as_str(), "lnk" | "url" | "pif" | "scf");
    let name = if !is_dir && (hide_ext || hide_never) {
        entry.name[..entry.rename_selection_end()].to_string()
    } else {
        entry.display_label().to_string()
    };
    let subtitle = if is_dir {
        type_label
    } else {
        let sz = entry.size.map(format_list_size).unwrap_or_default();
        if sz.is_empty() {
            type_label
        } else {
            format!("{type_label} · {sz}")
        }
    };
    let modified = format_timestamp(entry.modified_unix_secs);
    let entry_path = entry.path.clone();
    let icon_font = theme.icon_font.clone();
    let is_cut = app.cut_paths.contains(&entry.path);
    let opacity = if is_cut {
        0.46
    } else if entry.attributes.hidden {
        0.56
    } else {
        1.0
    };

    let icon_el = if let Some(ic) = icon {
        img(ic)
            .w(px(icon_px))
            .h(px(icon_px))
            .flex_none()
            .into_any_element()
    } else {
        div()
            .w(px(icon_px))
            .h(px(icon_px))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .font_family(icon_font)
            .text_size(px((icon_px * 0.72).max(14.0)))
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
    };

    let name_el = if is_renaming {
        div()
            .w_full()
            .min_w_0()
            .h(px(22.0))
            .px_1()
            .rounded(px(3.0))
            .bg(theme.input_bg)
            .border_1()
            .border_color(theme.accent)
            .flex()
            .items_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(app.rename_input.clone())
            .into_any_element()
    } else {
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(12.0))
            .text_color(theme.text_primary)
            .child(name)
            .into_any_element()
    };

    let base = div()
        .id(("grid-item", row_idx))
        .group("grid-card")
        .relative()
        .flex_none()
        .opacity(opacity)
        .rounded(px(6.0))
        .cursor_pointer()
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
        .hover(|st| {
            st.bg(if selected {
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
                let sel_mode = if event.modifiers.shift {
                    SelectionMode::Range
                } else if event.modifiers.control {
                    SelectionMode::Toggle
                } else {
                    SelectionMode::Replace
                };
                this.workspace
                    .active_tab_mut()
                    .select_row(row_idx, sel_mode);
                this.refresh_preview_for_selection(cx);
                if event.click_count >= 2 && !event.modifiers.control && !event.modifiers.shift {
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
        );

    let card = match mode {
        ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::MediumIcons => {
            let card_w = match mode {
                ViewMode::ExtraLargeIcons => 136.0,
                ViewMode::LargeIcons => 112.0,
                _ => 94.0,
            };
            base.w(px(card_w))
                .p_2()
                .flex()
                .flex_col()
                .items_center()
                .gap_1p5()
                .when(show_checks, |el| {
                    el.child(
                        div()
                            .id(("grid-chk", row_idx))
                            .absolute()
                            .top(px(4.0))
                            .left(px(4.0))
                            .opacity(if selected { 1.0 } else { 0.0 })
                            .group_hover("grid-card", |st| st.opacity(1.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.dismiss_context_menu(cx);
                                    this.focus_list(window, cx);
                                    this.workspace
                                        .active_tab_mut()
                                        .select_row(row_idx, SelectionMode::Toggle);
                                    this.refresh_preview_for_selection(cx);
                                    cx.notify();
                                }),
                            )
                            .child(win11_checkbox_box(selected, false, theme)),
                    )
                })
                .child(icon_el)
                .child(name_el)
                .into_any_element()
        }
        ViewMode::Tiles => base
            .w(px(236.0))
            .h(px(56.0))
            .px_2p5()
            .flex()
            .items_center()
            .gap_2p5()
            .child(icon_el)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(name_el)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(subtitle),
                    ),
            )
            .into_any_element(),
        ViewMode::Content => base
            .w(px(540.0))
            .h(px(52.0))
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(icon_el)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(name_el)
                            .child(div().text_xs().text_color(theme.text_muted).child(subtitle)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_secondary)
                    .child(modified),
            )
            .into_any_element(),
        ViewMode::SmallIcons | ViewMode::List | ViewMode::Details => base
            .w(if mode == ViewMode::List {
                px(230.0)
            } else {
                px(212.0)
            })
            .h(if mode == ViewMode::List {
                px(24.0)
            } else {
                px(28.0)
            })
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .when(show_checks, |el| {
                el.child(
                    div()
                        .id(("sm-chk", row_idx))
                        .flex_none()
                        .opacity(if selected { 1.0 } else { 0.0 })
                        .group_hover("grid-card", |st| st.opacity(1.0))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.dismiss_context_menu(cx);
                                this.focus_list(window, cx);
                                this.workspace
                                    .active_tab_mut()
                                    .select_row(row_idx, SelectionMode::Toggle);
                                this.refresh_preview_for_selection(cx);
                                cx.notify();
                            }),
                        )
                        .child(win11_checkbox_box(selected, false, theme)),
                )
            })
            .child(icon_el)
            .child(div().flex_1().min_w_0().child(name_el))
            .into_any_element(),
    };
    Some(card)
}
