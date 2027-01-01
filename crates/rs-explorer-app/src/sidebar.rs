use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};
use rs_explorer_core::entry::DriveKind;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Faithful Windows 11 23H2 navigation pane:
/// Top "Home", pinned Quick Access folders with async real Win32 icons & pin glyphs,
/// and collapsible "This PC" with compact single-line drive entries.
pub fn render_sidebar(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let active_loc = app.workspace.active_tab().location.clone();
    let is_home = active_loc.is_home();
    let is_this_pc = active_loc.is_this_pc();
    let width = app.config.sidebar_width.clamp(180.0, 340.0);
    let icon_font = theme.icon_font.clone();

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
        .gap_2()
        // Top Home ("主文件夹" / "Home") entry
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
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
        // Pinned Quick Access folders with authentic Win32 icons & pin indicator
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .children(quick_items.into_iter().enumerate().map(|(ix, item)| {
                    let is_current = active_loc.directory_path() == Some(item.path.as_path());
                    let target = item.path.clone();
                    let target_ctx = item.path.clone();
                    let glyph = quick_access_glyph(&item.id);
                    let icon_opt = quick_icons.get(ix).cloned().flatten();
                    let label = item.label;
                    let is_pinned = item.is_pinned;
                    let font = icon_font.clone();

                    div()
                        .id(("qa-side", ix))
                        .h(px(28.0))
                        .pl(px(26.0))
                        .pr_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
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
                                    .child(fluent_icons::PIN),
                            )
                        })
                })),
        )
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
        // This PC header + compact single-line drives (capacity bars live in Home / This PC cards)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .id("nav-this-pc")
                        .h(px(28.0))
                        .pl(px(10.0))
                        .pr_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .bg(if is_this_pc {
                            theme.row_hover_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .hover(|st| st.bg(theme.row_hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.navigate_location(TabLocation::ThisPc, window, cx);
                        }))
                        .child(
                            div()
                                .font_family(icon_font.clone())
                                .text_size(px(9.0))
                                .text_color(theme.text_muted)
                                .child(fluent_icons::CHEVRON_DOWN),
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
                .children(drives.into_iter().enumerate().map(|(ix, drive)| {
                    let is_current = active_loc.directory_path() == Some(drive.root_path.as_path());
                    let target = drive.root_path.clone();
                    let target_ctx = drive.root_path.clone();
                    let icon_opt = drive_icons.get(ix).cloned().flatten();
                    let fallback_glyph = match drive.drive_kind {
                        DriveKind::Removable => fluent_icons::USB_DRIVE,
                        DriveKind::Network => fluent_icons::NETWORK_DRIVE,
                        _ => fluent_icons::HARD_DRIVE,
                    };
                    let font = icon_font.clone();

                    div()
                        .id(("drive", ix))
                        .h(px(28.0))
                        .pl(px(20.0))
                        .pr_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap_1p5()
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
                                .font_family(font.clone())
                                .text_size(px(9.0))
                                .text_color(theme.text_muted)
                                .child(fluent_icons::CHEVRON_RIGHT),
                        )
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
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(drive.display_name()),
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
