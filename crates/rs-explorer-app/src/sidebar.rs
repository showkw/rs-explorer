use std::path::PathBuf;

use gpui::{
    AnyElement, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};
use rs_explorer_core::entry::DriveKind;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::{build_libraries_section, push_tree_node};

/// Faithful Windows 11 23H2 navigation pane:
/// Top "Home" / "Gallery" / "OneDrive", user's real Quick Access pins, and collapsible
/// "This PC" (with async expandable directory tree), "Network", and "Linux (WSL)".
pub fn render_sidebar(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let active_loc = app.workspace.active_tab().location.clone();
    let is_home = active_loc.is_home();
    let is_this_pc = active_loc.is_this_pc();
    let is_network = matches!(active_loc, TabLocation::Network);
    let is_linux = matches!(active_loc, TabLocation::Linux);
    let width = app.config.sidebar_width.clamp(176.0, 360.0);
    let icon_font = theme.icon_font.clone();
    let this_pc_expanded = app.this_pc_expanded;
    let linux_expanded = app.linux_expanded;

    let pictures_path = app
        .quick_access
        .iter()
        .find(|q| q.id == "pictures")
        .map(|q| q.path.clone())
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Pictures")));
    let is_gallery = pictures_path
        .as_deref()
        .is_some_and(|p| active_loc.directory_path() == Some(p));

    let onedrives = app.onedrive_folders.clone();
    let onedrive_icons: Vec<_> = onedrives
        .iter()
        .map(|od| app.icon_cache.path_small_icon(&od.path))
        .collect();
    let quick_items: Vec<_> = app
        .quick_access
        .iter()
        .filter(|q| q.id != "home")
        .cloned()
        .collect();
    let quick_icons: Vec<_> = quick_items
        .iter()
        .map(|q| app.icon_cache.path_small_icon(&q.path))
        .collect();
    let drives = app.drives.clone();
    let drive_icons: Vec<_> = drives
        .iter()
        .map(|d| app.icon_cache.path_small_icon(&d.root_path))
        .collect();
    let wsl_distros = app.wsl_distros.clone();
    let folder_icon = app.icon_cache.entry_icon("", true);

    let mut tree_rows: Vec<AnyElement> = Vec::new();
    if this_pc_expanded {
        for (ix, drive) in drives.iter().enumerate() {
            let icon_opt = drive_icons.get(ix).cloned().flatten();
            let fallback_glyph = match drive.drive_kind {
                DriveKind::Removable => fluent_icons::USB_DRIVE,
                DriveKind::Network => fluent_icons::NETWORK_DRIVE,
                _ => fluent_icons::HARD_DRIVE,
            };
            push_tree_node(
                &mut tree_rows,
                app,
                "pc",
                &drive.root_path,
                drive.display_name(),
                icon_opt,
                fallback_glyph,
                1,
                &active_loc,
                &folder_icon,
                theme,
                cx,
            );
        }
    }

    let library_rows = build_libraries_section(app, &active_loc, &folder_icon, theme, cx);

    let mut onedrive_rows: Vec<AnyElement> = Vec::new();
    for (ix, od) in onedrives.iter().enumerate() {
        let icon_opt = onedrive_icons.get(ix).cloned().flatten();
        push_tree_node(
            &mut onedrive_rows,
            app,
            "od",
            &od.path,
            od.label.clone(),
            icon_opt,
            fluent_icons::CLOUD,
            0,
            &active_loc,
            &folder_icon,
            theme,
            cx,
        );
    }

    div()
        .h_full()
        .flex_none()
        .flex()
        .child(
            div()
                .id("sidebar-scroll")
                .w(px(width))
                .flex_none()
                .h_full()
                .overflow_y_scroll()
                .bg(theme.sidebar_bg)
                .px_2()
                .py_2()
                .flex()
                .flex_col()
                .gap_2()
                // Top section: Home, Gallery, OneDrive
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .id("nav-home")
                                .h(px(28.0))
                                .pl(px(26.0))
                                .pr_2()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .bg(if is_home {
                                    theme.row_hover_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.navigate_location(TabLocation::Home, window, cx);
                                }))
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(14.0))
                                        .text_color(theme.accent)
                                        .child(fluent_icons::HOME),
                                )
                                .child(s.home),
                        )
                        .when_some(pictures_path, |el, pic_path| {
                            let pic_drop = pic_path.clone();
                            el.child(
                                div()
                                    .id("nav-gallery")
                                    .relative()
                                    .h(px(28.0))
                                    .pl(px(26.0))
                                    .pr_2()
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_primary)
                                    .bg(if is_gallery {
                                        theme.row_hover_bg
                                    } else {
                                        ExplorerTheme::transparent()
                                    })
                                    .hover(|st| st.bg(theme.row_hover_bg))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.navigate_active_tab(pic_path.clone(), window, cx);
                                    }))
                                    .child(app.integrations.drop_zones.overlay(pic_drop))
                                    .child(
                                        div()
                                            .font_family(icon_font.clone())
                                            .text_size(px(14.0))
                                            .text_color(theme.accent)
                                            .child(fluent_icons::PICTURES),
                                    )
                                    .child(s.gallery),
                            )
                        })
                        .children(onedrive_rows),
                )
                .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
                // Quick Access pinned & frequent folders
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .children(quick_items.into_iter().enumerate().map(|(ix, item)| {
                            let is_current =
                                active_loc.directory_path() == Some(item.path.as_path());
                            let target = item.path.clone();
                            let target_ctx = item.path.clone();
                            let target_drop = item.path.clone();
                            let icon_opt = quick_icons.get(ix).cloned().flatten();
                            let glyph = quick_access_glyph(&item.id);
                            let label = item.label;
                            let is_pinned = item.is_pinned;
                            let font = icon_font.clone();

                            div()
                                .id(("qa", ix))
                                .relative()
                                .h(px(28.0))
                                .pl(px(26.0))
                                .pr_2()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_1()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .bg(if is_current {
                                    theme.row_hover_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.navigate_active_tab(target.clone(), window, cx);
                                }))
                                .child(app.integrations.drop_zones.overlay(target_drop))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.open_path_context_menu(
                                            target_ctx.clone(),
                                            true,
                                            event.position,
                                            window,
                                            cx,
                                        );
                                    }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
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
                                                .font_family(font.clone())
                                                .text_size(px(14.0))
                                                .text_color(theme.accent)
                                                .child(glyph)
                                                .into_any_element()
                                        })
                                        .child(
                                            div()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .child(label),
                                        ),
                                )
                                .when(is_pinned, |el| {
                                    el.child(
                                        div()
                                            .font_family(font)
                                            .text_size(px(10.0))
                                            .text_color(theme.text_muted)
                                            .child(fluent_icons::PIN_SOLID),
                                    )
                                })
                        })),
                )
                .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
                .when(!library_rows.is_empty(), |el| {
                    el.child(div().flex().flex_col().gap_0p5().children(library_rows))
                        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
                })
                // Collapsible This PC + expandable directory tree + Network + Linux (WSL)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .id("nav-this-pc")
                                .h(px(28.0))
                                .pl(px(6.0))
                                .pr_2()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .bg(if is_this_pc {
                                    theme.row_hover_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                        if is_this_pc || event.click_count >= 2 {
                                            this.this_pc_expanded = !this.this_pc_expanded;
                                            cx.notify();
                                        } else {
                                            this.navigate_location(TabLocation::ThisPc, window, cx);
                                        }
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.open_this_pc_context_menu(event.position, window, cx);
                                    }),
                                )
                                .child(
                                    div()
                                        .id("nav-this-pc-chev")
                                        .w(px(18.0))
                                        .h(px(22.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_family(icon_font.clone())
                                        .text_size(px(9.0))
                                        .text_color(theme.text_muted)
                                        .hover(|st| st.bg(theme.tab_hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.this_pc_expanded = !this.this_pc_expanded;
                                                cx.notify();
                                            }),
                                        )
                                        .child(if this_pc_expanded {
                                            fluent_icons::CHEVRON_DOWN
                                        } else {
                                            fluent_icons::CHEVRON_RIGHT
                                        }),
                                )
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(14.0))
                                        .text_color(theme.accent)
                                        .child(fluent_icons::THIS_PC),
                                )
                                .child(s.this_pc),
                        )
                        .children(tree_rows)
                        .child(
                            div()
                                .id("nav-network")
                                .h(px(28.0))
                                .pl(px(6.0))
                                .pr_2()
                                .rounded(px(5.0))
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .bg(if is_network {
                                    theme.row_hover_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.navigate_location(TabLocation::Network, window, cx);
                                }))
                                .child(
                                    div()
                                        .w(px(18.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_family(icon_font.clone())
                                        .text_size(px(9.0))
                                        .text_color(theme.text_muted)
                                        .child(fluent_icons::CHEVRON_RIGHT),
                                )
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(14.0))
                                        .text_color(theme.accent)
                                        .child(fluent_icons::GLOBE),
                                )
                                .child(s.network),
                        )
                        .when(!wsl_distros.is_empty(), |el| {
                            let lf = icon_font.clone();
                            el.child(
                                div()
                                    .id("nav-linux")
                                    .h(px(28.0))
                                    .pl(px(6.0))
                                    .pr_2()
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_primary)
                                    .bg(if is_linux {
                                        theme.row_hover_bg
                                    } else {
                                        ExplorerTheme::transparent()
                                    })
                                    .hover(|st| st.bg(theme.row_hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                            if is_linux || event.click_count >= 2 {
                                                this.linux_expanded = !this.linux_expanded;
                                                cx.notify();
                                            } else {
                                                this.navigate_location(
                                                    TabLocation::Linux,
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                    )
                                    .child(
                                        div()
                                            .id("nav-linux-chev")
                                            .w(px(18.0))
                                            .h(px(22.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .font_family(lf.clone())
                                            .text_size(px(9.0))
                                            .text_color(theme.text_muted)
                                            .hover(|st| st.bg(theme.tab_hover_bg))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.linux_expanded = !this.linux_expanded;
                                                    cx.notify();
                                                }),
                                            )
                                            .child(if linux_expanded {
                                                fluent_icons::CHEVRON_DOWN
                                            } else {
                                                fluent_icons::CHEVRON_RIGHT
                                            }),
                                    )
                                    .child(
                                        div()
                                            .font_family(lf)
                                            .text_size(px(14.0))
                                            .text_color(theme.text_primary)
                                            .child(fluent_icons::TERMINAL),
                                    )
                                    .child(s.linux_wsl),
                            )
                            .when(linux_expanded, |el2| {
                                el2.children(wsl_distros.iter().enumerate().map(|(ix, dist)| {
                                    let target = dist.root_path.clone();
                                    let target_drop = dist.root_path.clone();
                                    let is_cur = active_loc.directory_path()
                                        == Some(dist.root_path.as_path());
                                    let df = icon_font.clone();
                                    div()
                                        .id(("wsl-side", ix))
                                        .relative()
                                        .h(px(26.0))
                                        .pl(px(30.0))
                                        .pr_2()
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_primary)
                                        .bg(if is_cur {
                                            theme.row_hover_bg
                                        } else {
                                            ExplorerTheme::transparent()
                                        })
                                        .hover(|st| st.bg(theme.row_hover_bg))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.navigate_active_tab(target.clone(), window, cx);
                                        }))
                                        .child(app.integrations.drop_zones.overlay(target_drop))
                                        .child(
                                            div()
                                                .font_family(df)
                                                .text_size(px(13.0))
                                                .text_color(theme.folder_tint)
                                                .child(fluent_icons::FOLDER),
                                        )
                                        .child(dist.name.clone())
                                }))
                            })
                        }),
                ),
        )
        .child(
            div()
                .id("sidebar-resize-handle")
                .w(px(4.0))
                .h_full()
                .flex_none()
                .cursor(CursorStyle::ResizeLeftRight)
                .border_r_1()
                .border_color(theme.border_subtle)
                .hover(|st| st.bg(theme.row_hover_bg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let start_x: f32 = event.position.x.into();
                        this.drag.resizing_sidebar = Some((start_x, this.config.sidebar_width));
                        cx.notify();
                    }),
                ),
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
