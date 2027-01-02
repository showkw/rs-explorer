use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    RenderImage, Styled, div, img, prelude::*, px, rgba,
};
use rs_explorer_core::entry::{CloudSyncState, FileEntry, format_list_size, format_timestamp};
use rs_explorer_view::SelectionMode;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons, win11_checkbox_box};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_row(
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
    let is_cut = app.cut_paths.contains(&entry.path);
    let hidden_opacity = if is_cut {
        0.46
    } else if entry.attributes.hidden {
        0.56
    } else {
        1.0
    };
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
    let show_created = app.config.show_col_created && !app.workspace.active_tab().is_deep_search();
    let show_attrs = app.config.show_col_attributes;
    let created_text = if show_created {
        format_timestamp(entry.created_unix_secs)
    } else {
        String::new()
    };
    let attrs_text = if show_attrs {
        format_compact_attrs(entry)
    } else {
        String::new()
    };
    let entry_path = entry.path.clone();
    let cols_span: f32 = col_widths.iter().sum::<f32>()
        + if show_created {
            super::EXTRA_CREATED_COL_W
        } else {
            0.0
        }
        + if show_attrs {
            super::EXTRA_ATTRS_COL_W
        } else {
            0.0
        };

    let show_checks = app.config.item_checkboxes;
    let gutter_w = if show_checks { 8.0 } else { 20.0 };
    let row_span = cols_span + if show_checks { 24.0 } else { 0.0 };

    // Native Windows 11 layout: left gutter + interactive checkbox (hover/selected) + 4-col hit-box
    // + right-side white space kept always free for deselecting & background context menus.
    div()
        .id(("row-line", row_idx))
        .h(px(row_height))
        .w_full()
        .flex()
        .items_center()
        .child(div().w(px(gutter_w)).h_full().flex_none())
        .child(
            div()
                .id(("row", row_idx))
                .group("details-row")
                .w(px(row_span))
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
                            if event.modifiers.alt {
                                this.show_properties_for(entry_path.clone(), window);
                            } else {
                                this.open_entry_path(entry_path.clone(), is_dir, window, cx);
                            }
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
                // Native Win11 item checkbox column: hidden until row hover unless selected;
                // clicking toggles multi-select directly without clearing existing selections!
                .when(show_checks, |el| {
                    el.child(
                        div()
                            .id(("row-chk", row_idx))
                            .w(px(24.0))
                            .h_full()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .opacity(if selected { 1.0 } else { 0.0 })
                            .group_hover("details-row", |st| st.opacity(1.0))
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
                // Column 1: Real Windows system icon + Localized Name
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
                                .when(
                                    entry.attributes.cloud_state != CloudSyncState::None,
                                    |el| {
                                        let (glyph, col) = match entry.attributes.cloud_state {
                                            CloudSyncState::CloudOnly => {
                                                (fluent_icons::CLOUD, rgba(0x0078_D4FF))
                                            }
                                            CloudSyncState::LocallyAvailable => {
                                                (fluent_icons::CHECKMARK, rgba(0x107C_10FF))
                                            }
                                            CloudSyncState::AlwaysPinned => {
                                                (fluent_icons::CHECK_SOLID, rgba(0x107C_10FF))
                                            }
                                            CloudSyncState::None => ("", rgba(0x0000_0000)),
                                        };
                                        el.child(
                                            div()
                                                .flex_none()
                                                .font_family(theme.icon_font.clone())
                                                .text_size(px(11.0))
                                                .text_color(col)
                                                .child(glyph),
                                        )
                                    },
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
                )
                .when(show_created, |el| {
                    el.child(
                        div()
                            .w(px(super::EXTRA_CREATED_COL_W))
                            .flex_none()
                            .px_2()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(created_text),
                    )
                })
                .when(show_attrs, |el| {
                    el.child(
                        div()
                            .w(px(super::EXTRA_ATTRS_COL_W))
                            .flex_none()
                            .px_2()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(attrs_text),
                    )
                }),
        )
        .child(div().flex_1().h_full())
}

fn format_compact_attrs(entry: &FileEntry) -> String {
    let mut s = String::with_capacity(4);
    if entry.attributes.readonly {
        s.push('R');
    }
    if entry.attributes.hidden {
        s.push('H');
    }
    if entry.attributes.system {
        s.push('S');
    }
    if entry.attributes.reparse_point {
        s.push('L');
    }
    if s.is_empty() { "—".to_string() } else { s }
}
