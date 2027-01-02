use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, img, prelude::*, px,
};
use rs_explorer_core::config::ThemePreference;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::ActivePopover;

/// Faithful Windows 11 23H2 integrated tab bar with real drive/folder icons and Fluent chrome.
pub fn render_titlebar(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let active_idx = app.workspace.active_index();
    let is_maximized = window.is_maximized();
    let folder_icon = app.icon_cache.entry_icon("", true);
    let icon_font = theme.icon_font.clone();
    let tab_radius = px(theme.tab_radius);

    let tab_meta: Vec<_> = app
        .workspace
        .tabs()
        .iter()
        .map(|tab| {
            let title = app.display_title_for_location(&tab.location);
            let is_special = matches!(
                &tab.location,
                TabLocation::Directory(path)
                    if app.drives.iter().any(|d| d.root_path == *path)
                        || app.quick_access.iter().any(|q| q.path == *path)
            );
            (tab.id, tab.location.clone(), title, is_special)
        })
        .collect();
    let tab_views: Vec<_> = tab_meta
        .into_iter()
        .map(|(id, loc, title, is_special)| {
            let special_icon = match &loc {
                TabLocation::Directory(path) if is_special => app.icon_cache.path_small_icon(path),
                _ => None,
            };
            (id, loc, title, special_icon)
        })
        .collect();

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
                .children(tab_views.into_iter().enumerate().map(
                    |(ix, (tab_id, loc, title, drive_icon))| {
                        let active = ix == active_idx;
                        let is_dragging = app
                            .drag
                            .dragging_tab
                            .is_some_and(|d| d.active && d.tab_idx == ix);
                        let icon_opt = drive_icon.or_else(|| folder_icon.clone());
                        let icon_f = icon_font.clone();

                        let tab_icon = match loc {
                            TabLocation::Home => div()
                                .font_family(icon_f.clone())
                                .text_size(px(13.0))
                                .text_color(theme.accent)
                                .child(fluent_icons::HOME)
                                .into_any_element(),
                            TabLocation::ThisPc => div()
                                .font_family(icon_f.clone())
                                .text_size(px(13.0))
                                .text_color(theme.accent)
                                .child(fluent_icons::THIS_PC)
                                .into_any_element(),
                            TabLocation::Network => div()
                                .font_family(icon_f.clone())
                                .text_size(px(13.0))
                                .text_color(theme.accent)
                                .child(fluent_icons::GLOBE)
                                .into_any_element(),
                            TabLocation::Linux => div()
                                .font_family(icon_f.clone())
                                .text_size(px(13.0))
                                .text_color(theme.text_primary)
                                .child(fluent_icons::TERMINAL)
                                .into_any_element(),
                            TabLocation::Settings => div()
                                .font_family(icon_f.clone())
                                .text_size(px(13.0))
                                .text_color(theme.accent)
                                .child(fluent_icons::SETTINGS)
                                .into_any_element(),
                            TabLocation::Directory(_) => {
                                if let Some(icon) = icon_opt {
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
                                }
                            }
                        };

                        let tab_drop_dir = loc.directory_path().and_then(|p| {
                            rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(p)
                                .is_none()
                                .then(|| p.to_path_buf())
                        });

                        div()
                            .id(("tab", tab_id as usize))
                            .relative()
                            .h(px(32.0))
                            .min_w(px(164.0))
                            .max_w(px(236.0))
                            .px_2p5()
                            .rounded_t(tab_radius)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .cursor_pointer()
                            .when_some(tab_drop_dir, |el, dir| {
                                el.child(app.integrations.drop_zones.overlay(dir))
                            })
                            .bg(if active {
                                theme.tab_active_bg
                            } else {
                                ExplorerTheme::transparent()
                            })
                            .when(!active, |el| el.hover(|s| s.bg(theme.tab_hover_bg)))
                            .when(active || is_dragging, |el| {
                                el.border_t_1().border_l_1().border_r_1().border_color(
                                    if is_dragging {
                                        theme.accent
                                    } else {
                                        theme.border_subtle
                                    },
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                    this.switch_tab(ix, window, cx);
                                    this.begin_tab_drag(
                                        ix,
                                        ev.position.x.into(),
                                        ev.position.y.into(),
                                    );
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |this, _, window, cx| {
                                    this.close_tab_at(ix, window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.context_menu = None;
                                    this.active_popover = Some(ActivePopover::TabMenu {
                                        tab_idx: ix,
                                        position: event.position,
                                    });
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .overflow_hidden()
                                    .child(tab_icon)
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
                            .child(
                                div()
                                    .id(("tab-close", tab_id as usize))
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
                    },
                ))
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
        .child({
            let theme_glyph = match app.config.theme {
                ThemePreference::System => fluent_icons::THEME_AUTO,
                ThemePreference::Light => fluent_icons::THEME_LIGHT,
                ThemePreference::Dark => fluent_icons::THEME_DARK,
            };
            let skin_active = matches!(app.active_popover, Some(ActivePopover::SkinPicker));
            div()
                .h_full()
                .flex()
                .items_stretch()
                .child(
                    div()
                        .id("win-skin-btn")
                        .w(px(36.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .font_family(icon_font.clone())
                        .text_size(px(13.0))
                        .bg(if skin_active {
                            theme.tab_hover_bg
                        } else {
                            ExplorerTheme::transparent()
                        })
                        .text_color(if skin_active {
                            theme.accent
                        } else {
                            theme.text_secondary
                        })
                        .hover(|s| s.bg(theme.tab_hover_bg).text_color(theme.text_primary))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_popover(ActivePopover::SkinPicker, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.cycle_skin(cx);
                            }),
                        )
                        .child(fluent_icons::PALETTE),
                )
                .child(
                    div()
                        .id("win-theme-btn")
                        .w(px(36.0))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .font_family(icon_font.clone())
                        .text_size(px(13.0))
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.tab_hover_bg).text_color(theme.text_primary))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cycle_theme(cx);
                        }))
                        .child(theme_glyph),
                )
                .child(
                    div()
                        .w(px(1.0))
                        .h(px(16.0))
                        .my_auto()
                        .mx_0p5()
                        .bg(theme.border_subtle),
                )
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
                        .on_click(|_, window, _| {
                            rs_explorer_shell::clear_window_taskbar_identity(
                                crate::explorer_ops::extract_hwnd(window),
                            );
                            window.remove_window();
                        })
                        .child(fluent_icons::CHROME_CLOSE),
                )
        })
}
