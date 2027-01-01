use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, div, img, prelude::*, px, relative,
};
use rs_explorer_core::entry::{DriveKind, RecentFileItem, format_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Faithful Windows 11 23H2 Home ("主文件夹" / "Home") view featuring a 3-column Quick Access
/// card grid with real 32x32 Win32 Shell icons plus a Devices and Drives section.
pub fn render_home_view(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();

    let quick_items: Vec<_> = app
        .quick_access
        .iter()
        .filter(|q| q.id != "home")
        .cloned()
        .collect();
    let quick_icons: Vec<_> = quick_items
        .iter()
        .map(|q| app.icon_cache.path_large_icon(&q.path))
        .collect();
    let recent_files = app.recent_files.clone();
    let recent_icons: Vec<_> = recent_files
        .iter()
        .map(|r| {
            app.icon_cache
                .entry_icon_for_path(&r.path, &r.extension, false)
        })
        .collect();
    let drives = app.drives.clone();
    let drive_icons: Vec<_> = drives
        .iter()
        .map(|d| app.icon_cache.path_large_icon(&d.root_path))
        .collect();
    let selected_home = app.selected_home_item.as_ref().map(|(p, _)| p.clone());

    div()
        .id("home-scroll")
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .bg(theme.content_bg)
        .px_7()
        .py_5()
        .flex()
        .flex_col()
        .gap_6()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.selected_home_item = None;
                this.dismiss_context_menu(cx);
                this.focus_list(window, cx);
            }),
        )
        .child(section_header(s.quick_access, &icon_font, theme))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(quick_items.into_iter().enumerate().map(|(ix, item)| {
                    let is_selected = selected_home.as_ref() == Some(&item.path);
                    let target = item.path.clone();
                    let target_ctx = item.path.clone();
                    let icon_opt = quick_icons.get(ix).cloned().flatten();
                    let glyph = quick_folder_glyph(&item.id);
                    let label = item.label;
                    let subtitle = item.subtitle;
                    let is_pinned = item.is_pinned;
                    let font = icon_font.clone();

                    div()
                        .id(("home-qa", ix))
                        .w(px(244.0))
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
                                if event.click_count >= 2 {
                                    this.navigate_active_tab(target.clone(), window, cx);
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
                                this.open_path_context_menu(
                                    target_ctx.clone(),
                                    true,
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
                                .font_family(font.clone())
                                .text_size(px(24.0))
                                .text_color(theme.accent)
                                .child(glyph)
                                .into_any_element()
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_primary)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(subtitle),
                                )
                                .when(is_pinned, |el| {
                                    el.child(
                                        div()
                                            .font_family(font)
                                            .text_size(px(10.0))
                                            .text_color(theme.text_muted)
                                            .child(fluent_icons::PIN),
                                    )
                                }),
                        )
                })),
        )
        .when(!recent_files.is_empty(), |el| {
            el.child(section_header(s.recent_files, &icon_font, theme))
                .child(render_recent_table(
                    &recent_files,
                    &recent_icons,
                    selected_home.as_deref(),
                    theme,
                    cx,
                ))
        })
        .child(section_header(s.devices_and_drives, &icon_font, theme))
        .child(render_drives_grid(
            &drives,
            &drive_icons,
            selected_home.as_deref(),
            theme,
            cx,
        ))
}

/// Faithful Windows 11 23H2 This PC ("此电脑" / "This PC") view with full drive storage cards.
pub fn render_this_pc_view(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let drives = app.drives.clone();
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

fn section_header(
    title: &'static str,
    icon_font: &gpui::SharedString,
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

fn render_drives_grid(
    drives: &[rs_explorer_core::entry::DriveInfo],
    drive_icons: &[Option<std::sync::Arc<gpui::RenderImage>>],
    selected_path: Option<&std::path::Path>,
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
                        if event.click_count >= 2 {
                            this.navigate_active_tab(target.clone(), window, cx);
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
                        this.open_path_context_menu(
                            target_ctx.clone(),
                            true,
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

fn render_recent_table(
    files: &[RecentFileItem],
    icons: &[Option<std::sync::Arc<gpui::RenderImage>>],
    selected_path: Option<&std::path::Path>,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .h(px(28.0))
                .px_2()
                .flex()
                .items_center()
                .border_b_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_secondary)
                .child(div().flex_1().min_w(px(200.0)).child(s.col_name))
                .child(div().w(px(150.0)).flex_none().child(s.col_date_accessed))
                .child(div().w(px(260.0)).flex_none().child(s.col_file_location)),
        )
        .children(files.iter().enumerate().map(|(ix, rec)| {
            let is_selected = selected_path == Some(rec.path.as_path());
            let target = rec.path.clone();
            let target_ctx = rec.path.clone();
            let icon_opt = icons.get(ix).cloned().flatten();
            let font = icon_font.clone();
            let accessed = format_timestamp(rec.accessed_unix_secs);

            div()
                .id(("recent-row", ix))
                .h(px(32.0))
                .px_2()
                .rounded(px(4.0))
                .flex()
                .items_center()
                .cursor_pointer()
                .bg(if is_selected {
                    theme.row_selected_bg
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
                        this.selected_home_item = Some((target.clone(), false));
                        if event.click_count >= 2 {
                            this.open_entry_path(target.clone(), false, window, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.selected_home_item = Some((target_ctx.clone(), false));
                        this.open_path_context_menu(
                            target_ctx.clone(),
                            false,
                            event.position,
                            window,
                            cx,
                        );
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(200.0))
                        .pr_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .child(if let Some(icon) = icon_opt {
                            img(icon)
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_none()
                                .into_any_element()
                        } else {
                            div()
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_none()
                                .font_family(font)
                                .text_size(px(14.0))
                                .text_color(theme.text_secondary)
                                .child(fluent_icons::DOCUMENT)
                                .into_any_element()
                        })
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .child(rec.name.clone()),
                        ),
                )
                .child(
                    div()
                        .w(px(150.0))
                        .flex_none()
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .child(accessed),
                )
                .child(
                    div()
                        .w(px(260.0))
                        .flex_none()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(rec.location_label.clone()),
                )
        }))
}

fn quick_folder_glyph(id: &str) -> &'static str {
    match id {
        "desktop" => fluent_icons::DESKTOP,
        "downloads" => fluent_icons::DOWNLOAD,
        "documents" => fluent_icons::DOCUMENT,
        "pictures" => fluent_icons::PICTURES,
        "music" => fluent_icons::MUSIC,
        "videos" => fluent_icons::VIDEOS,
        _ => fluent_icons::FOLDER,
    }
}
