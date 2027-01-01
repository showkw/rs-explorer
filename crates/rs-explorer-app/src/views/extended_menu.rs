use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, img, prelude::*, px,
};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::ContextMenuState;
use crate::views::menu_geom::{
    EXT_ROW_H, EXT_SEP_H, MENU_PAD, compute_menu_geometry, compute_submenu_geometry, item_offset_y,
    measure_items_height, render_cascading_submenu,
};

/// Render the GPUI-themed "Show more options" extended Shell menu + pixel-aligned cascading submenu,
/// guaranteed to stay cleanly above the bottom status bar with zero row squishing or clipping.
pub fn render_extended_context_menu(
    state: &ContextMenuState,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let session_id = state.session_id;
    let menu_w = 276.0_f32;
    let vp = window.viewport_size();
    let vp_w: f32 = vp.width.into();
    let vp_h: f32 = vp.height.into();
    let raw_x: f32 = state.position.x.into();
    let raw_y: f32 = state.position.y.into();

    let content_h = match (&state.native_error, &state.native_items) {
        (Some(_), _) => 40.0,
        (None, None) => EXT_ROW_H + 8.0,
        (None, Some(items)) if items.is_empty() => EXT_ROW_H + 8.0,
        (None, Some(items)) => measure_items_height(items),
    };
    let geom = compute_menu_geometry(raw_x, raw_y, menu_w, content_h, vp_w, vp_h);

    let mut list = div()
        .id("extended-menu-scroll")
        .track_scroll(&state.scroll_handle)
        .h(px(geom.list_h))
        .w_full()
        .overflow_y_scroll()
        .flex()
        .flex_col();

    match (&state.native_error, &state.native_items) {
        (Some(err), _) => {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(theme.danger)
                    .child(err.clone()),
            );
        }
        (None, None) => {
            list = list.child(
                div()
                    .h(px(EXT_ROW_H))
                    .px_3()
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child(s.loading_folder),
            );
        }
        (None, Some(items)) if items.is_empty() => {
            list = list.child(
                div()
                    .h(px(EXT_ROW_H))
                    .px_3()
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child(s.empty_folder),
            );
        }
        (None, Some(items)) => {
            for (ix, item) in items.iter().enumerate() {
                if item.is_separator {
                    list = list.child(
                        div()
                            .h(px(EXT_SEP_H))
                            .w_full()
                            .flex_none()
                            .flex()
                            .items_center()
                            .child(div().h(px(1.0)).w_full().bg(theme.border_subtle)),
                    );
                    continue;
                }
                let has_sub = !item.children.is_empty();
                let active_sub = state.hovered_submenu == Some(ix);
                let cmd_id = item.cmd_id;
                let disabled = item.disabled;
                let font = icon_font.clone();

                list = list.child(
                    div()
                        .id(("ext-menu-item", ix))
                        .h(px(EXT_ROW_H))
                        .w_full()
                        .flex_none()
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .bg(if active_sub {
                            theme.row_hover_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .opacity(if disabled { 0.45 } else { 1.0 })
                        .when(!disabled, |el| {
                            el.cursor_pointer()
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_mouse_move(cx.listener(
                                    move |this, _: &MouseMoveEvent, _, cx| {
                                        this.set_hovered_submenu(has_sub.then_some(ix), cx);
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if has_sub {
                                        this.set_hovered_submenu(Some(ix), cx);
                                    } else if let Some(id) = cmd_id {
                                        this.invoke_native_menu_command(session_id, id, cx);
                                    }
                                }))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .child(if let Some(ref ic) = item.icon {
                                    img(ic.clone())
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .flex_none()
                                        .into_any_element()
                                } else {
                                    div().w(px(16.0)).h(px(16.0)).flex_none().into_any_element()
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_primary)
                                        .child(item.label.clone()),
                                ),
                        )
                        .when(has_sub, |el| {
                            el.child(
                                div()
                                    .font_family(font)
                                    .text_size(px(9.0))
                                    .text_color(theme.text_muted)
                                    .child(fluent_icons::CHEVRON_RIGHT),
                            )
                        }),
                );
            }
        }
    }

    let submenu_el = state.hovered_submenu.and_then(|sub_ix| {
        let items = state.native_items.as_ref()?;
        let parent = items.get(sub_ix)?;
        if parent.children.is_empty() {
            return None;
        }
        let row_y = item_offset_y(items, sub_ix);
        let scroll_y: f32 = state.scroll_handle.offset().y.into();
        let sub_w = 244.0_f32;
        let sub_geom = compute_submenu_geometry(
            geom.left,
            geom.top,
            menu_w,
            geom.box_h,
            row_y,
            scroll_y,
            sub_w,
            measure_items_height(&parent.children),
            vp_w,
            vp_h,
        );
        Some(render_cascading_submenu(
            session_id,
            parent.children.clone(),
            sub_geom,
            sub_w,
            theme,
            cx,
        ))
    });

    div()
        .id("extended-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| this.dismiss_context_menu(cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _: &MouseDownEvent, _, cx| this.dismiss_context_menu(cx)),
        )
        .child(
            div()
                .id("extended-context-menu")
                .absolute()
                .left(px(geom.left))
                .top(px(geom.top))
                .w(px(menu_w))
                .p(px(MENU_PAD))
                .rounded(px(8.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(list),
        )
        .when_some(submenu_el, |el, sub| el.child(sub))
}
