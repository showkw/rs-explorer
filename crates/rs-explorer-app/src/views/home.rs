use std::path::Path;
use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    RenderImage, StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};
use rs_explorer_core::entry::{RecentFileItem, format_timestamp};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::search::SearchQuery;
use rs_explorer_core::sort::compute_pinyin_initials;
use rs_explorer_core::win_profile::format_location_subtitle;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::this_pc::{render_drives_grid, section_header};

/// Native Windows 11 Home bottom pill selector matching stock Explorer ("最近使用的文件" / "收藏夹" / "已共享").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HomeSubTab {
    #[default]
    Recent,
    Favorites,
    Shared,
}

fn matches_home_item(name: &str, ext: &str, parsed: &SearchQuery) -> bool {
    if parsed.is_empty() {
        return true;
    }
    if parsed.size_filter.is_some() {
        return false;
    }
    let low = name.to_lowercase();
    let py = compute_pinyin_initials(name);
    parsed.matches_parts(&low, &py, ext)
}

/// Faithful Windows 11 23H2 Home ("主文件夹" / "Home") view featuring a 3-column Quick Access
/// card grid, Recent / Favorites / Shared segmented pill tabs, real-time search & category filter,
/// and Devices and Drives cards.
pub fn render_home_view(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let query = app.workspace.active_tab().filter_query.trim().to_string();
    let parsed = SearchQuery::parse(&query);
    let home_tab = app.home_tab;

    let quick_items: Vec<_> = app
        .quick_access
        .iter()
        .filter(|q| {
            q.id != "home" && (parsed.terms.is_empty() || matches_home_item(&q.label, "", &parsed))
        })
        .cloned()
        .collect();
    let quick_icons: Vec<_> = quick_items
        .iter()
        .map(|q| app.icon_cache.path_large_icon(&q.path))
        .collect();

    let recent_files: Vec<_> = app
        .recent_files
        .iter()
        .filter(|r| matches_home_item(&r.name, &r.extension, &parsed))
        .cloned()
        .collect();
    let recent_icons: Vec<_> = recent_files
        .iter()
        .map(|r| {
            app.icon_cache
                .entry_icon_for_path(&r.path, &r.extension, false)
        })
        .collect();

    let mut seen_favs = std::collections::HashSet::new();
    let app_favs = app.config.favorites.iter().map(|p| {
        let is_dir_hint = p.extension().is_none()
            || app.quick_access.iter().any(|qa| qa.path == *p)
            || app.drives.iter().any(|d| d.root_path == *p);
        (p, is_dir_hint)
    });
    let native_favs = app
        .nav_extras
        .native_favorites
        .iter()
        .map(|(p, is_dir)| (p, *is_dir));
    let favorite_rows: Vec<RecentFileItem> = app_favs
        .chain(native_favs)
        .filter_map(|(p, is_dir)| {
            let key = p.to_string_lossy().to_ascii_lowercase();
            if !seen_favs.insert(key) {
                return None;
            }
            let name = p.file_name()?.to_string_lossy().into_owned();
            let ext = if is_dir {
                String::new()
            } else {
                p.extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
            };
            if !matches_home_item(&name, &ext, &parsed) {
                return None;
            }
            Some(RecentFileItem {
                name,
                path: p.clone(),
                extension: ext,
                location_label: format_location_subtitle(p, &app.drives),
                accessed_unix_secs: None,
                is_dir,
            })
        })
        .collect();
    let favorite_icons: Vec<_> = favorite_rows
        .iter()
        .map(|r| {
            app.icon_cache
                .entry_icon_for_path(&r.path, &r.extension, r.is_dir)
        })
        .collect();

    let drives: Vec<_> = app
        .drives
        .iter()
        .filter(|d| query.is_empty() || d.display_name().to_lowercase().contains(&query))
        .cloned()
        .collect();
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
        .gap_5()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.selected_home_item = None;
                this.dismiss_context_menu(cx);
                this.focus_list(window, cx);
                cx.notify();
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
                                            .child(fluent_icons::PIN_SOLID),
                                    )
                                }),
                        )
                })),
        )
        // Native Windows 11 pill switcher: Recent / Favorites / Shared
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(home_pill(
                    "home-pill-recent",
                    fluent_icons::REFRESH,
                    s.recent_files,
                    home_tab == HomeSubTab::Recent,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeSubTab::Recent;
                        cx.notify();
                    }),
                ))
                .child(home_pill(
                    "home-pill-fav",
                    fluent_icons::STAR,
                    s.favorites,
                    home_tab == HomeSubTab::Favorites,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeSubTab::Favorites;
                        cx.notify();
                    }),
                ))
                .child(home_pill(
                    "home-pill-shared",
                    fluent_icons::PEOPLE,
                    s.shared,
                    home_tab == HomeSubTab::Shared,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.home_tab = HomeSubTab::Shared;
                        cx.notify();
                    }),
                )),
        )
        .child(match home_tab {
            HomeSubTab::Recent => {
                if recent_files.is_empty() {
                    div()
                        .py_3()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(if query.is_empty() {
                            s.empty_folder
                        } else {
                            s.no_matching_items
                        })
                        .into_any_element()
                } else {
                    render_recent_table(
                        &recent_files,
                        &recent_icons,
                        selected_home.as_deref(),
                        theme,
                        cx,
                    )
                    .into_any_element()
                }
            }
            HomeSubTab::Favorites => {
                if favorite_rows.is_empty() {
                    div()
                        .py_3()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(s.no_favorites)
                        .into_any_element()
                } else {
                    render_recent_table(
                        &favorite_rows,
                        &favorite_icons,
                        selected_home.as_deref(),
                        theme,
                        cx,
                    )
                    .into_any_element()
                }
            }
            HomeSubTab::Shared => div()
                .py_3()
                .text_xs()
                .text_color(theme.text_muted)
                .child(s.empty_folder)
                .into_any_element(),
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

#[allow(clippy::too_many_arguments)]
fn home_pill(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    active: bool,
    icon_font: &gpui::SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(30.0))
        .px_3()
        .rounded(px(15.0))
        .flex()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .text_size(px(12.0))
        .bg(if active {
            theme.accent
        } else {
            theme.row_hover_bg
        })
        .text_color(if active {
            gpui::white()
        } else {
            theme.text_primary
        })
        .on_click(on_click)
        .child(
            div()
                .font_family(icon_font.clone())
                .text_size(px(12.0))
                .child(glyph),
        )
        .child(label)
}

fn render_recent_table(
    files: &[RecentFileItem],
    icons: &[Option<Arc<RenderImage>>],
    selected_path: Option<&Path>,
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
            let is_dir = rec.is_dir;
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
                        this.selected_home_item = Some((target.clone(), is_dir));
                        this.refresh_preview_for_selection(cx);
                        if event.click_count >= 2 {
                            if event.modifiers.alt {
                                this.show_properties_for(target.clone(), window);
                            } else {
                                this.open_entry_path(target.clone(), is_dir, window, cx);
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
                        this.selected_home_item = Some((target_ctx.clone(), is_dir));
                        this.open_path_context_menu(
                            target_ctx.clone(),
                            is_dir,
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
                                .text_color(if is_dir {
                                    theme.folder_tint
                                } else {
                                    theme.text_secondary
                                })
                                .child(if is_dir {
                                    fluent_icons::FOLDER
                                } else {
                                    fluent_icons::DOCUMENT
                                })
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
