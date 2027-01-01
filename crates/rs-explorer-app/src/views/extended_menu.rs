use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, RenderImage, StatefulInteractiveElement, Styled, Window, div, img, prelude::*,
    px,
};
use image::{Frame, RgbaImage};
use rs_explorer_core::config::ThemePreference;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_shell::{IconPixels, NativeMenuItem};
use smallvec::smallvec;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::ContextMenuState;

/// GPUI-ready native Windows Shell context menu item with pre-uploaded `RenderImage` icon.
#[derive(Clone)]
pub struct UiNativeMenuItem {
    pub cmd_id: Option<u32>,
    pub label: String,
    pub is_separator: bool,
    pub disabled: bool,
    pub icon: Option<Arc<RenderImage>>,
    pub children: Vec<UiNativeMenuItem>,
}

/// Convert extracted Win32 Shell menu items & BGRA icon bitmaps into GPUI `RenderImage`s once.
#[must_use]
pub fn convert_native_menu_items(items: Vec<NativeMenuItem>) -> Vec<UiNativeMenuItem> {
    items
        .into_iter()
        .map(|it| UiNativeMenuItem {
            cmd_id: it.cmd_id,
            label: it.label,
            is_separator: it.is_separator,
            disabled: it.disabled,
            icon: it.icon.and_then(pixels_to_image),
            children: convert_native_menu_items(it.children),
        })
        .collect()
}

fn pixels_to_image(pixels: IconPixels) -> Option<Arc<RenderImage>> {
    let rgba = RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
    let frame = Frame::new(rgba);
    Some(Arc::new(RenderImage::new(smallvec![frame])))
}

/// Render the GPUI-themed "Show more options" extended Shell menu + cascading submenu overlay,
/// fully honoring the active skin and light/dark mode without popping a legacy Win32 gray menu.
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
    let max_h = (vp_h - 28.0).clamp(180.0, 560.0);

    let est_h = match &state.native_items {
        Some(items) => (items.len() as f32 * 28.0 + 16.0).min(max_h),
        None => 52.0,
    };
    let raw_x: f32 = state.position.x.into();
    let raw_y: f32 = state.position.y.into();
    let left = raw_x.min((vp_w - menu_w - 8.0).max(8.0)).max(8.0);
    let top = raw_y.min((vp_h - est_h - 8.0).max(8.0)).max(8.0);

    let mut list = div()
        .id("extended-menu-scroll")
        .max_h(px(max_h))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_0p5();

    match (&state.native_error, &state.native_items) {
        (Some(err), _) => {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(12.0))
                    .text_color(theme.danger)
                    .child(err.clone()),
            );
        }
        (None, None) => {
            list = list.child(
                div()
                    .h(px(30.0))
                    .px_3()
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
                    .h(px(30.0))
                    .px_3()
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
                    list = list.child(div().h(px(1.0)).w_full().my_0p5().bg(theme.border_subtle));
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
                        .h(px(30.0))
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
                                .gap_2p5()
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
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_xs()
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

    let submenu_el = state
        .hovered_submenu
        .and_then(|sub_ix| {
            state
                .native_items
                .as_ref()
                .and_then(|items| items.get(sub_ix))
                .filter(|it| !it.children.is_empty())
                .map(|parent| (sub_ix, parent.children.clone()))
        })
        .map(|(sub_ix, children)| {
            let sub_w = 244.0_f32;
            let sub_left = if left + menu_w + sub_w + 12.0 <= vp_w {
                left + menu_w - 4.0
            } else {
                (left - sub_w + 4.0).max(8.0)
            };
            let sub_est_h = (children.len() as f32 * 28.0 + 16.0).min(max_h);
            let sub_top = (top + sub_ix as f32 * 28.0)
                .min((vp_h - sub_est_h - 8.0).max(8.0))
                .max(8.0);

            div()
                .id("extended-submenu")
                .absolute()
                .left(px(sub_left))
                .top(px(sub_top))
                .w(px(sub_w))
                .max_h(px(max_h))
                .overflow_y_scroll()
                .p_1()
                .rounded(px(8.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_0p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .children(children.into_iter().enumerate().map(|(cix, child)| {
                    if child.is_separator {
                        return div()
                            .h(px(1.0))
                            .w_full()
                            .my_0p5()
                            .bg(theme.border_subtle)
                            .into_any_element();
                    }
                    let cmd_id = child.cmd_id;
                    let disabled = child.disabled;
                    div()
                        .id(("ext-sub-item", cix))
                        .h(px(28.0))
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap_2()
                        .opacity(if disabled { 0.45 } else { 1.0 })
                        .when(!disabled, |el| {
                            el.cursor_pointer()
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(id) = cmd_id {
                                        this.invoke_native_menu_command(session_id, id, cx);
                                    }
                                }))
                        })
                        .child(if let Some(ref ic) = child.icon {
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
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(child.label),
                        )
                        .into_any_element()
                }))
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
                .left(px(left))
                .top(px(top))
                .w(px(menu_w))
                .p_1()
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

/// Clean GPUI Fluent overflow popover triggered by `⋯` on the Command Bar, keeping native
/// Windows 11 chrome free of developer badges while preserving instant skin/hidden/mode toggles.
pub fn render_overflow_menu(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let mode_label = match app.config.theme {
        ThemePreference::System => s.theme_auto,
        ThemePreference::Light => s.theme_light,
        ThemePreference::Dark => s.theme_dark,
    };
    let hidden_label = if app.workspace.show_hidden {
        s.cmd_hidden_on
    } else {
        s.cmd_hidden_off
    };
    let compact_label = format!(
        "{}: {}",
        s.cmd_compact,
        if app.config.compact_mode {
            "✓"
        } else {
            "—"
        }
    );
    let skin_label = format!("{}: {}", s.cmd_skin_prefix, theme.skin_name);

    div()
        .id("overflow-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.overflow_menu_open = false;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("command-overflow-menu")
                .absolute()
                .left(px(336.0))
                .top(px(124.0))
                .w(px(236.0))
                .p_1()
                .rounded(px(8.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_0p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(overflow_row(
                    "ov-hidden",
                    fluent_icons::EYE,
                    hidden_label.to_string(),
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.overflow_menu_open = false;
                        this.toggle_hidden(cx);
                    }),
                ))
                .child(overflow_row(
                    "ov-compact",
                    fluent_icons::SORT,
                    compact_label,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.overflow_menu_open = false;
                        this.toggle_compact_mode(cx);
                    }),
                ))
                .child(div().h(px(1.0)).w_full().my_0p5().bg(theme.border_subtle))
                .child(overflow_row(
                    "ov-skin",
                    fluent_icons::PALETTE,
                    skin_label,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.cycle_skin(cx);
                    }),
                ))
                .child(overflow_row(
                    "ov-theme",
                    fluent_icons::THEME_DARK,
                    mode_label.to_string(),
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.cycle_theme(cx);
                    }),
                ))
                .child(div().h(px(1.0)).w_full().my_0p5().bg(theme.border_subtle))
                .child(overflow_row(
                    "ov-term",
                    fluent_icons::TERMINAL,
                    s.ctx_open_terminal.to_string(),
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.overflow_menu_open = false;
                        let dir = this.workspace.active_tab().current_path.clone();
                        this.shell_worker
                            .send(rs_explorer_shell::ShellRequest::OpenTerminal { dir });
                        cx.notify();
                    }),
                ))
                .child(overflow_row(
                    "ov-props",
                    fluent_icons::PROPERTIES,
                    s.cmd_properties.to_string(),
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.overflow_menu_open = false;
                        this.show_properties(window, cx);
                        cx.notify();
                    }),
                )),
        )
}

fn overflow_row(
    id: &'static str,
    glyph: &'static str,
    label: String,
    icon_font: &gpui::SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(30.0))
        .px_2p5()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .gap_2p5()
        .cursor_pointer()
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_click(on_click)
        .child(
            div()
                .w(px(16.0))
                .font_family(icon_font.clone())
                .text_size(px(13.0))
                .text_color(theme.text_secondary)
                .child(glyph),
        )
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_xs()
                .text_color(theme.text_primary)
                .child(label),
        )
}
