use std::path::Path;
use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, div, img, prelude::*, px,
    relative,
};
use rs_explorer_core::entry::{DriveInfo, DriveKind, format_size};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Faithful Windows 11 23H2 This PC ("此电脑" / "This PC") view with full drive storage cards.
pub fn render_this_pc_view(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let query = app
        .workspace
        .active_tab()
        .filter_query
        .trim()
        .to_lowercase();
    let drives: Vec<_> = app
        .drives
        .iter()
        .filter(|d| {
            query.is_empty()
                || d.display_name().to_lowercase().contains(&query)
                || d.letter.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    let drive_icons: Vec<_> = drives
        .iter()
        .map(|d| app.icon_cache.path_large_icon(&d.root_path))
        .collect();
    let selected_home = app.selected_home_item.as_ref().map(|(p, _)| p.clone());

    div()
        .id("thispc-scroll")
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .bg(theme.content_bg)
        .px_7()
        .py_5()
        .flex()
        .flex_col()
        .gap_4()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.selected_home_item = None;
                this.dismiss_context_menu(cx);
                this.focus_list(window, cx);
                cx.notify();
            }),
        )
        .child(section_header(s.devices_and_drives, &icon_font, theme))
        .child(render_drives_grid(
            &drives,
            &drive_icons,
            selected_home.as_deref(),
            theme,
            cx,
        ))
}

/// Faithful Windows 11 Network ("网络" / "Network") view showing mapped network drives or empty state.
pub fn render_network_view(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let net_drives: Vec<_> = app
        .drives
        .iter()
        .filter(|d| d.drive_kind == DriveKind::Network)
        .cloned()
        .collect();
    let drive_icons: Vec<_> = net_drives
        .iter()
        .map(|d| app.icon_cache.path_large_icon(&d.root_path))
        .collect();
    let selected_home = app.selected_home_item.as_ref().map(|(p, _)| p.clone());

    div()
        .id("network-scroll")
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .bg(theme.content_bg)
        .px_7()
        .py_5()
        .flex()
        .flex_col()
        .gap_4()
        .child(if net_drives.is_empty() {
            div()
                .flex_1()
                .py_12()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.text_muted)
                .child(s.empty_folder)
                .into_any_element()
        } else {
            render_drives_grid(
                &net_drives,
                &drive_icons,
                selected_home.as_deref(),
                theme,
                cx,
            )
            .into_any_element()
        })
}

/// Faithful Windows 11 Linux ("Linux" / WSL) view showing installed WSL distributions (`Ubuntu`, etc.).
pub fn render_linux_view(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let distros = app.wsl_distros.clone();
    let folder_icon = app
        .icon_cache
        .entry_large_icon_for_path(Path::new(""), "", true);
    let selected_home = app.selected_home_item.as_ref().map(|(p, _)| p.clone());
    let icon_font = theme.icon_font.clone();

    div()
        .id("linux-scroll")
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .bg(theme.content_bg)
        .px_7()
        .py_5()
        .child(if distros.is_empty() {
            div()
                .py_12()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.text_muted)
                .child(s.empty_folder)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(distros.into_iter().enumerate().map(|(ix, dist)| {
                    let is_selected = selected_home.as_ref() == Some(&dist.root_path);
                    let target = dist.root_path.clone();
                    let icon_opt = folder_icon.clone();
                    let font = icon_font.clone();
                    div()
                        .id(("wsl-card", ix))
                        .w(px(220.0))
                        .h(px(62.0))
                        .px_3()
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .bg(if is_selected {
                            theme.row_selected_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .hover(|st| st.bg(theme.row_hover_bg))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.selected_home_item = Some((target.clone(), true));
                                if event.click_count >= 2 {
                                    if event.modifiers.alt {
                                        this.show_properties_for(target.clone(), window);
                                    } else {
                                        this.navigate_active_tab(target.clone(), window, cx);
                                    }
                                } else {
                                    cx.notify();
                                }
                            }),
                        )
                        .child(if let Some(ic) = icon_opt {
                            img(ic)
                                .w(px(32.0))
                                .h(px(32.0))
                                .flex_none()
                                .into_any_element()
                        } else {
                            div()
                                .w(px(32.0))
                                .h(px(32.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .font_family(font)
                                .text_size(px(24.0))
                                .text_color(theme.folder_tint)
                                .child(fluent_icons::FOLDER)
                                .into_any_element()
                        })
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.text_primary)
                                .child(dist.name),
                        )
                }))
                .into_any_element()
        })
}

pub(super) fn section_header(
    title: &'static str,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(theme.text_primary)
        .child(
            div()
                .font_family(icon_font.clone())
                .text_size(px(10.0))
                .text_color(theme.text_secondary)
                .child(fluent_icons::CHEVRON_DOWN),
        )
        .child(title)
}

pub(super) fn render_drives_grid(
    drives: &[DriveInfo],
    drive_icons: &[Option<Arc<RenderImage>>],
    selected_path: Option<&Path>,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();

    if drives.is_empty() {
        return div()
            .py_4()
            .text_sm()
            .text_color(theme.text_muted)
            .child(s.no_drives_found)
            .into_any_element();
    }

    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(drives.iter().enumerate().map(|(ix, drive)| {
            let is_selected = selected_path == Some(drive.root_path.as_path());
            let target = drive.root_path.clone();
            let target_ctx = drive.root_path.clone();
            let ratio = drive.used_ratio();
            let fill_color = if ratio >= 0.90 {
                theme.drive_warn
            } else {
                theme.drive_fill
            };
            let space_text = if drive.total_bytes > 0 {
                s.free_of_total(
                    &format_size(drive.free_bytes),
                    &format_size(drive.total_bytes),
                )
            } else {
                drive.drive_kind.default_label().to_string()
            };
            let icon_opt = drive_icons.get(ix).cloned().flatten();
            let glyph = match drive.drive_kind {
                DriveKind::Removable => fluent_icons::USB_DRIVE,
                DriveKind::Network => fluent_icons::NETWORK_DRIVE,
                _ => fluent_icons::HARD_DRIVE,
            };
            let font = icon_font.clone();

            div()
                .id(("drive-card", ix))
                .w(px(268.0))
                .h(px(72.0))
                .px_3()
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .bg(if is_selected {
                    theme.row_selected_bg
                } else {
                    ExplorerTheme::transparent()
                })
                .border_1()
                .border_color(if is_selected {
                    theme.accent_soft
                } else {
                    ExplorerTheme::transparent()
                })
                .hover(|st| {
                    st.bg(if is_selected {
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
                        this.selected_home_item = Some((target.clone(), true));
                        this.refresh_preview_for_selection(cx);
                        if event.click_count >= 2 {
                            if event.modifiers.alt {
                                this.show_properties_for(target.clone(), window);
                            } else {
                                this.navigate_active_tab(target.clone(), window, cx);
                            }
                        } else {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.selected_home_item = Some((target_ctx.clone(), true));
                        this.open_drive_context_menu(
                            target_ctx.clone(),
                            false,
                            event.position,
                            window,
                            cx,
                        );
                    }),
                )
                .child(if let Some(icon) = icon_opt {
                    img(icon)
                        .w(px(32.0))
                        .h(px(32.0))
                        .flex_none()
                        .into_any_element()
                } else {
                    div()
                        .w(px(32.0))
                        .h(px(32.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(font)
                        .text_size(px(24.0))
                        .text_color(theme.text_secondary)
                        .child(glyph)
                        .into_any_element()
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(drive.display_name()),
                        )
                        .when(drive.total_bytes > 0, |el| {
                            el.child(
                                div()
                                    .h(px(12.0))
                                    .w_full()
                                    .rounded(px(2.0))
                                    .bg(theme.drive_track)
                                    .border_1()
                                    .border_color(theme.border)
                                    .overflow_hidden()
                                    .child(div().h_full().w(relative(ratio)).bg(fill_color)),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(space_text),
                        ),
                )
        }))
        .into_any_element()
}
