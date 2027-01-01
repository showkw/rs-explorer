use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use rs_explorer_core::config::ThemePreference;
use rs_explorer_view::parse_breadcrumbs;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Faithful Windows 11 23H2 dual-row top area:
/// Row 1: Navigation controls + Breadcrumb Address Bar + Everything-style Search Box
/// Row 2: Fluent Command Bar (New Folder / Cut / Copy / Paste / Rename / Delete / Properties / Terminal / Skin)
pub fn render_toolbar(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let tab = app.workspace.active_tab();
    let can_back = tab.can_go_back();
    let can_forward = tab.can_go_forward();
    let can_up = tab.can_go_up();
    let has_selection = !tab.selected_paths.is_empty();
    let single_selection = tab.selected_paths.len() == 1;
    let breadcrumbs = parse_breadcrumbs(&tab.current_path);
    let radius = px(theme.corner_radius);
    let icon_font = theme.icon_font.clone();
    let mode_label = match app.config.theme {
        ThemePreference::System => "自动",
        ThemePreference::Light => "浅色",
        ThemePreference::Dark => "深色",
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        // Row 1: Navigation + Breadcrumb Address Bar + Search Box (Win11 23H2 top strip)
        .child(
            div()
                .h(px(46.0))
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
                        .child(nav_icon_btn(
                            "nav-back",
                            fluent_icons::BACK,
                            &icon_font,
                            can_back,
                            theme,
                            cx.listener(|this, _, window, cx| this.go_back(window, cx)),
                        ))
                        .child(nav_icon_btn(
                            "nav-forward",
                            fluent_icons::FORWARD,
                            &icon_font,
                            can_forward,
                            theme,
                            cx.listener(|this, _, window, cx| this.go_forward(window, cx)),
                        ))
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
                            let chev_font = icon_font.clone();
                            el.cursor_text()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.begin_address_edit(window, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_0p5()
                                        .overflow_hidden()
                                        .children(breadcrumbs.into_iter().enumerate().map(
                                            |(ix, seg)| {
                                                let target = seg.path.clone();
                                                let cf = chev_font.clone();
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_0p5()
                                                    .when(ix > 0, |s| {
                                                        s.child(
                                                            div()
                                                                .font_family(cf)
                                                                .text_size(px(9.0))
                                                                .text_color(theme.text_muted)
                                                                .px_0p5()
                                                                .child(fluent_icons::CHEVRON_RIGHT),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .id(("crumb", ix))
                                                            .px_1p5()
                                                            .py_0p5()
                                                            .rounded(px(4.0))
                                                            .cursor_pointer()
                                                            .text_sm()
                                                            .text_color(theme.text_primary)
                                                            .hover(|s| s.bg(theme.row_hover_bg))
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    cx.stop_propagation();
                                                                    this.navigate_active_tab(
                                                                        target.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(seg.label),
                                                    )
                                            },
                                        )),
                                )
                        }),
                )
                .child(
                    div()
                        .w(px(260.0))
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
                        .gap_2()
                        .child(
                            div()
                                .font_family(icon_font.clone())
                                .text_size(px(12.0))
                                .text_color(if tab.is_deep_search() {
                                    theme.accent
                                } else {
                                    theme.text_muted
                                })
                                .child(fluent_icons::SEARCH),
                        )
                        .child(div().flex_1().h_full().child(app.search_input.clone())),
                ),
        )
        // Row 2: Fluent Command Bar
        .child(
            div()
                .h(px(42.0))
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
                        .child(cmd_icon_text(
                            "cmd-new-folder",
                            fluent_icons::ADD,
                            "新建文件夹",
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, window, cx| this.create_new_folder(window, cx)),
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
                            true,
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
                        .child(cmd_icon_text(
                            "cmd-props",
                            fluent_icons::PROPERTIES,
                            "属性",
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, window, cx| this.show_properties(window, cx)),
                        ))
                        .child(cmd_icon_text(
                            "cmd-term",
                            fluent_icons::TERMINAL,
                            "终端",
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, _, _| {
                                let dir = this.workspace.active_tab().current_path.clone();
                                this.shell_worker
                                    .send(rs_explorer_shell::ShellRequest::OpenTerminal { dir });
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(cmd_icon_text(
                            "cmd-hidden",
                            fluent_icons::EYE,
                            if app.workspace.show_hidden {
                                "隐藏项: 开"
                            } else {
                                "隐藏项: 关"
                            },
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, _, cx| this.toggle_hidden(cx)),
                        ))
                        .child(cmd_icon_text(
                            "cmd-skin",
                            fluent_icons::PALETTE,
                            &format!("皮肤: {}", theme.skin_name),
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, _, cx| this.cycle_skin(cx)),
                        ))
                        .child(cmd_icon_text(
                            "cmd-mode",
                            fluent_icons::THEME_DARK,
                            mode_label,
                            &icon_font,
                            true,
                            theme,
                            cx.listener(|this, _, _, cx| this.cycle_theme(cx)),
                        )),
                ),
        )
}

fn nav_icon_btn(
    id: &'static str,
    glyph: &'static str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.0))
        .h(px(32.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .font_family(icon_font.clone())
        .text_size(px(13.0))
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(glyph)
}

fn cmd_icon_only(
    id: &'static str,
    glyph: &'static str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.0))
        .h(px(30.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .font_family(icon_font.clone())
        .text_size(px(14.0))
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(glyph)
}

fn cmd_icon_text(
    id: &'static str,
    glyph: &'static str,
    label: &str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(30.0))
        .px_2()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .gap_1p5()
        .text_xs()
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(
            div()
                .font_family(icon_font.clone())
                .text_size(px(13.0))
                .child(glyph),
        )
        .child(label.to_string())
}

fn divider(theme: &ExplorerTheme) -> impl IntoElement {
    div().w(px(1.0)).h(px(18.0)).mx_1().bg(theme.border_subtle)
}
