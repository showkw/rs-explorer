use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, img, prelude::*, px,
};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Faithful Windows 11 23H2 integrated tab bar with Segoe Fluent Icons caption controls.
pub fn render_titlebar(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let active_idx = app.workspace.active_index();
    let is_maximized = window.is_maximized();
    let tab_count = app.workspace.tabs().len();
    let folder_icon = app.icon_cache.icon_for_entry("", true);
    let icon_font = theme.icon_font.clone();
    let tab_radius = px(theme.tab_radius);

    div()
        .h(px(38.0))
        .w_full()
        .flex()
        .items_end()
        .justify_between()
        .bg(theme.titlebar_bg)
        .pl_2()
        .child(
            div()
                .flex()
                .items_end()
                .gap_1()
                .h_full()
                .pt_1p5()
                .overflow_hidden()
                .children(app.workspace.tabs().iter().enumerate().map(|(ix, tab)| {
                    let active = ix == active_idx;
                    let title = tab.title();
                    let icon_opt = folder_icon.clone();
                    let icon_f = icon_font.clone();

                    div()
                        .id(("tab", tab.id as usize))
                        .h(px(32.0))
                        .min_w(px(140.0))
                        .max_w(px(230.0))
                        .px_2p5()
                        .rounded_t(tab_radius)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .cursor_pointer()
                        .bg(if active {
                            theme.tab_active_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .when(!active, |el| el.hover(|s| s.bg(theme.tab_hover_bg)))
                        .when(active, |el| {
                            el.border_t_1()
                                .border_l_1()
                                .border_r_1()
                                .border_color(theme.border_subtle)
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.switch_tab(ix, window, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |this, _, window, cx| {
                                this.close_tab_at(ix, window, cx);
                            }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .child(if let Some(icon) = icon_opt {
                                    img(icon)
                                        .w(px(15.0))
                                        .h(px(15.0))
                                        .flex_none()
                                        .into_any_element()
                                } else {
                                    div()
                                        .font_family(icon_f.clone())
                                        .text_xs()
                                        .text_color(theme.folder_tint)
                                        .child(fluent_icons::FOLDER)
                                        .into_any_element()
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_xs()
                                        .text_color(if active {
                                            theme.text_primary
                                        } else {
                                            theme.text_secondary
                                        })
                                        .child(title),
                                ),
                        )
                        .when(tab_count > 1, |el| {
                            el.child(
                                div()
                                    .id(("tab-close", tab.id as usize))
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font_family(icon_f)
                                    .text_size(px(9.0))
                                    .text_color(theme.text_muted)
                                    .hover(|s| {
                                        s.bg(theme.tab_hover_bg).text_color(theme.text_primary)
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.close_tab_at(ix, window, cx);
                                        }),
                                    )
                                    .child(fluent_icons::CLOSE),
                            )
                        })
                }))
                .child(
                    div()
                        .id("new-tab-btn")
                        .w(px(28.0))
                        .h(px(28.0))
                        .mb_0p5()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .font_family(icon_font.clone())
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.tab_hover_bg).text_color(theme.text_primary))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_new_tab(window, cx);
                        }))
                        .child(fluent_icons::ADD),
                ),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(
            div()
                .h_full()
                .flex()
                .items_stretch()
                .child(
                    div()
                        .id("win-min")
                        .w(px(46.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(icon_font.clone())
                        .text_size(px(10.0))
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.tab_hover_bg).text_color(theme.text_primary))
                        .window_control_area(WindowControlArea::Min)
                        .on_click(|_, window, _| window.minimize_window())
                        .child(fluent_icons::CHROME_MIN),
                )
                .child(
                    div()
                        .id("win-max")
                        .w(px(46.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(icon_font.clone())
                        .text_size(px(10.0))
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.tab_hover_bg).text_color(theme.text_primary))
                        .window_control_area(WindowControlArea::Max)
                        .on_click(|_, window, _| window.zoom_window())
                        .child(if is_maximized {
                            fluent_icons::CHROME_RESTORE
                        } else {
                            fluent_icons::CHROME_MAX
                        }),
                )
                .child(
                    div()
                        .id("win-close")
                        .w(px(46.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(icon_font)
                        .text_size(px(10.0))
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.close_hover_bg).text_color(gpui::white()))
                        .window_control_area(WindowControlArea::Close)
                        .on_click(|_, window, _| window.remove_window())
                        .child(fluent_icons::CHROME_CLOSE),
                ),
        )
}
