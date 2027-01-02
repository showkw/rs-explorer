mod buttons;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use rs_explorer_core::config::RightPaneMode;
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::{ActivePopover, render_breadcrumbs};

use self::buttons::{cmd_dropdown_btn, cmd_icon_only, divider, is_archive_ext, nav_icon_btn};

/// Faithful Windows 11 23H2 dual-row top area:
/// Row 1: Navigation buttons (with right-click history dropdown) + Breadcrumb Address Bar +
///        Interactive Search Box (with live clear `×`, filter panel & clickable `🔍` search)
/// Row 2: Command Bar (`New ⌄ | Cut Copy Paste Rename Share Delete | Sort ⌄ View ⌄ Options ⌄` ... `Preview | Settings`)
pub fn render_toolbar(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let tab = app.workspace.active_tab();
    let is_virtual = tab.is_virtual();
    let is_home = tab.location.is_home();
    let can_sort = !is_home && !tab.location.is_settings();
    let can_back = tab.can_go_back();
    let can_forward = tab.can_go_forward();
    let can_up = tab.can_go_up();
    let has_selection = !is_virtual && !tab.selected_paths.is_empty();
    let single_selection = !is_virtual && tab.selected_paths.len() == 1;
    let selected_archive = if single_selection {
        tab.selected_paths.iter().next().and_then(|sel| {
            tab.all_entries
                .iter()
                .find(|e| !e.is_dir() && &e.path == sel && is_archive_ext(&e.extension))
                .map(|e| e.path.clone())
        })
    } else {
        None
    }
    .or_else(|| (!is_virtual).then(|| tab.active_zip_root.clone()).flatten());
    let has_search_text = !tab.filter_query.trim().is_empty() || tab.is_deep_search();
    let preview_active = app.config.right_pane == RightPaneMode::Preview;
    let settings_active = tab.location.is_settings();
    let location = tab.location.clone();
    let drives = app.drives.clone();
    let radius = px(theme.corner_radius);
    let icon_font = theme.icon_font.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        // Row 1: Navigation + Breadcrumb Address Bar + Live Search Box
        .child(
            div()
                .h(px(44.0))
                .px_2p5()
                .bg(theme.toolbar_bg)
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            nav_icon_btn(
                                "nav-back",
                                fluent_icons::BACK,
                                &icon_font,
                                can_back,
                                theme,
                                cx.listener(|this, _, window, cx| this.go_back(window, cx)),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, _, _, cx| {
                                    if can_back {
                                        this.toggle_popover(ActivePopover::HistoryBack, cx);
                                    }
                                }),
                            ),
                        )
                        .child(
                            nav_icon_btn(
                                "nav-forward",
                                fluent_icons::FORWARD,
                                &icon_font,
                                can_forward,
                                theme,
                                cx.listener(|this, _, window, cx| this.go_forward(window, cx)),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, _, _, cx| {
                                    if can_forward {
                                        this.toggle_popover(ActivePopover::HistoryForward, cx);
                                    }
                                }),
                            ),
                        )
                        .child(nav_icon_btn(
                            "nav-up",
                            fluent_icons::UP,
                            &icon_font,
                            can_up,
                            theme,
                            cx.listener(|this, _, window, cx| this.go_up(window, cx)),
                        ))
                        .child(nav_icon_btn(
                            "nav-refresh",
                            fluent_icons::REFRESH,
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, window, cx| this.refresh_active_tab(window, cx)),
                        )),
                )
                .child(
                    div()
                        .id("address-bar")
                        .flex_1()
                        .h(px(32.0))
                        .px_2p5()
                        .rounded(radius)
                        .bg(theme.input_bg)
                        .border_1()
                        .border_color(if app.editing_address {
                            theme.accent
                        } else {
                            theme.border
                        })
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .when(app.editing_address, |el| {
                            el.child(app.address_input.clone())
                        })
                        .when(!app.editing_address, |el| {
                            el.cursor_text()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.begin_address_edit(window, cx);
                                }))
                                .child(render_breadcrumbs(
                                    &location,
                                    &drives,
                                    &icon_font,
                                    &app.integrations.drop_zones,
                                    theme,
                                    cx,
                                ))
                        }),
                )
                .child(
                    div()
                        .id("search-box-container")
                        .w(px(264.0))
                        .h(px(32.0))
                        .px_2p5()
                        .rounded(radius)
                        .bg(theme.input_bg)
                        .border_1()
                        .border_color(if tab.is_deep_search() {
                            theme.accent
                        } else {
                            theme.border
                        })
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                this.dismiss_context_menu(cx);
                                this.search_input
                                    .update(cx, |f, cx| f.focus_and_select_all(window, cx));
                            }),
                        )
                        .child(div().flex_1().h_full().child(app.search_input.clone()))
                        .when(has_search_text, |el| {
                            let clear_font = icon_font.clone();
                            el.child(
                                div()
                                    .id("search-clear-btn")
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .font_family(clear_font)
                                    .text_size(px(9.0))
                                    .text_color(theme.text_muted)
                                    .hover(|st| {
                                        st.bg(theme.row_hover_bg).text_color(theme.text_primary)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear_search(window, cx);
                                    }))
                                    .child(fluent_icons::CLOSE),
                            )
                        })
                        .child(
                            div()
                                .id("search-panel-toggle-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .font_family(icon_font.clone())
                                .text_size(px(11.0))
                                .bg(if app.search_panel_open {
                                    theme.row_selected_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .text_color(if app.search_panel_open {
                                    theme.accent
                                } else {
                                    theme.text_muted
                                })
                                .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search_panel_open = !this.search_panel_open;
                                    if this.search_panel_open {
                                        this.search_input
                                            .update(cx, |f, cx| f.focus_and_select_all(window, cx));
                                    }
                                    cx.notify();
                                }))
                                .child(fluent_icons::FILTER),
                        )
                        .child(
                            div()
                                .id("search-submit-btn")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .font_family(icon_font.clone())
                                .text_size(px(12.0))
                                .text_color(if tab.is_deep_search() {
                                    theme.accent
                                } else {
                                    theme.text_muted
                                })
                                .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let q = this.search_input.read(cx).text();
                                    if !q.trim().is_empty() {
                                        this.start_deep_search(&q, cx);
                                        this.focus_list(window, cx);
                                    } else {
                                        this.search_input
                                            .update(cx, |f, cx| f.focus_and_select_all(window, cx));
                                    }
                                }))
                                .child(fluent_icons::SEARCH),
                        ),
                ),
        )
        // Row 2: Command Bar with promoted side-by-side Options dropdown & independent Settings button
        .child(
            div()
                .h(px(44.0))
                .px_2p5()
                .bg(theme.commandbar_bg)
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(cmd_dropdown_btn(
                            "cmd-new",
                            fluent_icons::ADD_CIRCLE,
                            s.cmd_new,
                            &icon_font,
                            !is_virtual,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_popover(ActivePopover::New, cx);
                            }),
                        ))
                        .child(divider(theme))
                        .child(cmd_icon_only(
                            "cmd-cut",
                            fluent_icons::CUT,
                            &icon_font,
                            has_selection,
                            theme,
                            cx.listener(|this, _, window, cx| this.cut_selected(window, cx)),
                        ))
                        .child(cmd_icon_only(
                            "cmd-copy",
                            fluent_icons::COPY,
                            &icon_font,
                            has_selection,
                            theme,
                            cx.listener(|this, _, window, cx| this.copy_selected(window, cx)),
                        ))
                        .child(cmd_icon_only(
                            "cmd-paste",
                            fluent_icons::PASTE,
                            &icon_font,
                            !is_virtual && app.transfer.can_paste_files(),
                            theme,
                            cx.listener(|this, _, window, cx| this.paste_here(window, cx)),
                        ))
                        .child(cmd_icon_only(
                            "cmd-rename",
                            fluent_icons::RENAME,
                            &icon_font,
                            single_selection,
                            theme,
                            cx.listener(|this, _, window, cx| this.start_rename(window, cx)),
                        ))
                        .child(cmd_icon_only(
                            "cmd-share",
                            fluent_icons::SHARE,
                            &icon_font,
                            has_selection,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                let paths = this.selected_path_vec();
                                this.copy_paths_as_text(&paths, cx);
                            }),
                        ))
                        .child(cmd_icon_only(
                            "cmd-delete",
                            fluent_icons::DELETE,
                            &icon_font,
                            has_selection,
                            theme,
                            cx.listener(|this, _, window, cx| {
                                this.delete_selected(false, window, cx)
                            }),
                        ))
                        .child(divider(theme))
                        .child(cmd_dropdown_btn(
                            "cmd-sort",
                            fluent_icons::SORT,
                            s.cmd_sort,
                            &icon_font,
                            can_sort,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_popover(ActivePopover::Sort, cx);
                            }),
                        ))
                        .child(cmd_dropdown_btn(
                            "cmd-view",
                            fluent_icons::VIEW_LIST,
                            s.cmd_view,
                            &icon_font,
                            !settings_active,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_popover(ActivePopover::View, cx);
                            }),
                        ))
                        .child(
                            div()
                                .id("cmd-options-menu")
                                .h(px(30.0))
                                .px_2()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                        let x: f32 = ev.position.x.into();
                                        this.toggle_popover(
                                            ActivePopover::Overflow {
                                                x: (x - 24.0).max(240.0),
                                            },
                                            cx,
                                        );
                                    }),
                                )
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(13.0))
                                        .child(fluent_icons::SLIDERS),
                                )
                                .child(s.cmd_options.to_string())
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(8.0))
                                        .text_color(theme.text_muted)
                                        .child(fluent_icons::CHEVRON_DOWN),
                                ),
                        )
                        .when(is_home, |el| {
                            el.child(cmd_dropdown_btn(
                                "cmd-filter",
                                fluent_icons::FILTER,
                                s.cmd_filter,
                                &icon_font,
                                true,
                                theme,
                                cx.listener(|this, _, _, cx| {
                                    this.toggle_popover(ActivePopover::Filter, cx);
                                }),
                            ))
                        })
                        .when_some(selected_archive, |el, archive_path| {
                            let ext_font = icon_font.clone();
                            el.child(divider(theme)).child(
                                div()
                                    .id("cmd-extract-all")
                                    .h(px(30.0))
                                    .px_2p5()
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(theme.text_primary)
                                    .hover(|st| st.bg(theme.row_hover_bg))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.extract_archive_path(archive_path.clone());
                                    }))
                                    .child(
                                        div()
                                            .font_family(ext_font)
                                            .text_size(px(13.0))
                                            .text_color(theme.accent)
                                            .child(fluent_icons::EXTRACT),
                                    )
                                    .child(s.ctx_extract_all),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .id("cmd-preview-toggle")
                                .h(px(30.0))
                                .px_2p5()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .text_xs()
                                .bg(if preview_active && !settings_active {
                                    theme.row_selected_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .text_color(theme.text_primary)
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_preview_pane(cx);
                                }))
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(13.0))
                                        .text_color(if preview_active && !settings_active {
                                            theme.accent
                                        } else {
                                            theme.text_secondary
                                        })
                                        .child(fluent_icons::PREVIEW_PANE),
                                )
                                .child(s.cmd_preview_short),
                        )
                        .child(divider(theme))
                        .child(
                            div()
                                .id("cmd-settings-btn")
                                .h(px(30.0))
                                .px_2p5()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .text_xs()
                                .bg(if settings_active {
                                    theme.row_selected_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .text_color(theme.text_primary)
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_settings_tab(window, cx);
                                }))
                                .child(
                                    div()
                                        .font_family(icon_font)
                                        .text_size(px(13.0))
                                        .text_color(if settings_active {
                                            theme.accent
                                        } else {
                                            theme.text_secondary
                                        })
                                        .child(fluent_icons::SETTINGS),
                                )
                                .child(s.cmd_settings),
                        ),
                ),
        )
}
