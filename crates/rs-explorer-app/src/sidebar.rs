use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, img, prelude::*, px, relative,
};
use rs_explorer_core::entry::{DriveKind, format_size};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Faithful Windows 11 navigation pane with Segoe Fluent Icons & real Win32 drive icons.
pub fn render_sidebar(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let active_path = app.workspace.active_tab().current_path.clone();
    let width = app.config.sidebar_width.clamp(170.0, 360.0);
    let icon_font = theme.icon_font.clone();
    let drive_icons: Vec<_> = app
        .drives
        .iter()
        .map(|d| app.icon_cache.icon_for_drive(&d.root_path))
        .collect();

    div()
        .id("sidebar-scroll")
        .w(px(width))
        .flex_none()
        .h_full()
        .overflow_y_scroll()
        .bg(theme.sidebar_bg)
        .border_r_1()
        .border_color(theme.border_subtle)
        .px_2()
        .py_2()
        .flex()
        .flex_col()
        .gap_2p5()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(
                            div()
                                .font_family(icon_font.clone())
                                .text_size(px(12.0))
                                .child(fluent_icons::HOME),
                        )
                        .child("快速访问"),
                )
                .children(app.quick_access.iter().map(|item| {
                    let is_current = active_path == item.path;
                    let target = item.path.clone();
                    let glyph = quick_access_glyph(item.id);
                    let font = icon_font.clone();

                    div()
                        .id(item.id)
                        .h(px(30.0))
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(theme.text_primary)
                        .bg(if is_current {
                            theme.row_selected_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .hover(|s| s.bg(theme.row_hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate_active_tab(target.clone(), window, cx);
                        }))
                        .when(is_current, |el| {
                            el.child(
                                div()
                                    .w(px(3.0))
                                    .h(px(14.0))
                                    .rounded(px(2.0))
                                    .bg(theme.accent),
                            )
                        })
                        .child(
                            div()
                                .font_family(font)
                                .text_size(px(14.0))
                                .text_color(theme.accent)
                                .child(glyph),
                        )
                        .child(item.label)
                })),
        )
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(
                            div()
                                .font_family(icon_font.clone())
                                .text_size(px(12.0))
                                .child(fluent_icons::THIS_PC),
                        )
                        .child("此电脑"),
                )
                .children(app.drives.iter().enumerate().map(|(ix, drive)| {
                    let is_current = active_path == drive.root_path;
                    let target = drive.root_path.clone();
                    let ratio = drive.used_ratio();
                    let fill_color = if ratio >= 0.90 {
                        theme.drive_warn
                    } else {
                        theme.drive_fill
                    };
                    let space_text = if drive.total_bytes > 0 {
                        format!(
                            "可用 {}，共 {}",
                            format_size(drive.free_bytes),
                            format_size(drive.total_bytes)
                        )
                    } else {
                        drive.drive_kind.default_label().to_string()
                    };
                    let icon_opt = drive_icons.get(ix).cloned().flatten();
                    let fallback_glyph = match drive.drive_kind {
                        DriveKind::Removable => fluent_icons::USB_DRIVE,
                        DriveKind::Network => fluent_icons::NETWORK_DRIVE,
                        _ => fluent_icons::HARD_DRIVE,
                    };
                    let font = icon_font.clone();

                    div()
                        .id(("drive", ix))
                        .px_2()
                        .py_1p5()
                        .rounded(px(5.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .cursor_pointer()
                        .bg(if is_current {
                            theme.row_selected_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .hover(|s| s.bg(theme.row_hover_bg))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate_active_tab(target.clone(), window, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_sm()
                                .text_color(theme.text_primary)
                                .child(if let Some(icon) = icon_opt {
                                    img(icon)
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .flex_none()
                                        .into_any_element()
                                } else {
                                    div()
                                        .font_family(font)
                                        .text_size(px(14.0))
                                        .text_color(theme.text_secondary)
                                        .child(fallback_glyph)
                                        .into_any_element()
                                })
                                .child(drive.display_name()),
                        )
                        .when(drive.total_bytes > 0, |el| {
                            el.child(
                                div()
                                    .h(px(5.0))
                                    .w_full()
                                    .rounded(px(2.5))
                                    .bg(theme.drive_track)
                                    .overflow_hidden()
                                    .child(div().h_full().w(relative(ratio)).bg(fill_color)),
                            )
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(space_text),
                        )
                })),
        )
}

fn quick_access_glyph(id: &str) -> &'static str {
    match id {
        "desktop" => fluent_icons::DESKTOP,
        "downloads" => fluent_icons::DOWNLOAD,
        "documents" => fluent_icons::DOCUMENT,
        "pictures" => fluent_icons::PICTURES,
        "music" => fluent_icons::MUSIC,
        "videos" => fluent_icons::VIDEOS,
        _ => fluent_icons::HOME,
    }
}
