use std::path::PathBuf;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use rs_explorer_core::entry::DriveInfo;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_view::{TabLocation, normalize_user_input, parse_breadcrumbs};

use crate::actions::dnd_zones::DropZoneCollector;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Native Windows 11 breadcrumb path bar (`This PC > Local Disk (C:) > ... >`).
pub fn render_breadcrumbs(
    location: &TabLocation,
    drives: &[DriveInfo],
    icon_font: &SharedString,
    drop_zones: &DropZoneCollector,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let chev = |font: SharedString| {
        div()
            .font_family(font)
            .text_size(px(9.0))
            .text_color(theme.text_muted)
            .px_0p5()
            .child(fluent_icons::CHEVRON_RIGHT)
    };

    match location {
        TabLocation::Home => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::HOME),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.home),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::ThisPc => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::THIS_PC),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.this_pc),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::Network => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::GLOBE),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.network),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::Linux => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::TERMINAL),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.linux_wsl),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::Settings => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.accent)
                    .child(fluent_icons::SETTINGS),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.cmd_settings),
            )
            .into_any_element(),
        TabLocation::Directory(path) => {
            let breadcrumbs = parse_breadcrumbs(path);
            let chev_font = icon_font.clone();
            div()
                .flex()
                .items_center()
                .gap_0p5()
                .overflow_hidden()
                .child(
                    div()
                        .font_family(icon_font.clone())
                        .text_size(px(13.0))
                        .text_color(theme.text_secondary)
                        .px_1()
                        .child(fluent_icons::THIS_PC),
                )
                .child(chev(icon_font.clone()))
                .child(
                    div()
                        .id("crumb-thispc")
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .hover(|st| st.bg(theme.row_hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.navigate_location(TabLocation::ThisPc, window, cx);
                        }))
                        .child(s.this_pc),
                )
                .children(breadcrumbs.into_iter().enumerate().map(|(ix, seg)| {
                    let target = seg.path.clone();
                    let chevron_parent = if ix == 0 {
                        None
                    } else {
                        seg.path.parent().map(std::path::PathBuf::from)
                    };
                    let label = if ix == 0 {
                        drives
                            .iter()
                            .find(|d| d.root_path == seg.path)
                            .map_or(seg.label, DriveInfo::display_name)
                    } else {
                        seg.label
                    };
                    let crumb_drop_dir =
                        rs_explorer_core::archive_fs::split_zip_virtual_path_lexical(&seg.path)
                            .is_none()
                            .then(|| seg.path.clone());
                    let cf = chev_font.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .child(
                            div()
                                .id(("crumb-chev", ix))
                                .w(px(18.0))
                                .h(px(22.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .font_family(cf)
                                .text_size(px(9.0))
                                .text_color(theme.text_muted)
                                .hover(|st| {
                                    st.bg(theme.row_hover_bg).text_color(theme.text_primary)
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let x: f32 = ev.position.x.into();
                                        this.open_breadcrumb_menu(chevron_parent.clone(), x, cx);
                                    }),
                                )
                                .child(fluent_icons::CHEVRON_RIGHT),
                        )
                        .child(
                            div()
                                .id(("crumb", ix))
                                .relative()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.navigate_active_tab(target.clone(), window, cx);
                                }))
                                .when_some(crumb_drop_dir, |el, dir| {
                                    el.child(drop_zones.overlay(dir))
                                })
                                .child(label),
                        )
                }))
                .child({
                    let tail_parent = Some(path.clone());
                    div()
                        .id("crumb-chev-tail")
                        .w(px(18.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .font_family(icon_font.clone())
                        .text_size(px(9.0))
                        .text_color(theme.text_muted)
                        .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let x: f32 = ev.position.x.into();
                                this.open_breadcrumb_menu(tail_parent.clone(), x, cx);
                            }),
                        )
                        .child(fluent_icons::CHEVRON_RIGHT)
                })
                .into_any_element()
        }
    }
}

/// Split an address bar draft (e.g. `C:\Win`, `%USERPROFILE%\Doc`, or relative `src\ui`)
/// into `(parent_dir, prefix)` resolved against `base_dir` (matching address submission).
#[must_use]
pub fn split_address_prefix(raw: &str, base_dir: &std::path::Path) -> Option<(PathBuf, String)> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.len() < 2 {
        return None;
    }
    let normalized = normalize_user_input(trimmed, base_dir);
    let text = normalized.to_string_lossy();
    if text.ends_with('\\') || text.ends_with('/') {
        return Some((PathBuf::from(text.as_ref()), String::new()));
    }
    let sep = text.rfind(['\\', '/'])?;
    let parent_str = if sep == 2 && text.as_bytes().get(1) == Some(&b':') {
        format!("{}\\", &text[..2])
    } else {
        text[..sep].to_string()
    };
    let prefix = text[sep + 1..].to_ascii_lowercase();
    Some((PathBuf::from(parent_str), prefix))
}

/// Compute the current address bar auto-complete directory matches (single source of truth
/// shared by both keyboard `Up`/`Down`/`Enter` navigation and dropdown rendering).
#[must_use]
pub fn address_autocomplete_matches(app: &ExplorerApp) -> Vec<(String, PathBuf)> {
    if !app.editing_address {
        return Vec::new();
    }
    let tab = app.workspace.active_tab();
    let base_dir = if tab.is_virtual() {
        std::path::Path::new("")
    } else {
        tab.current_path.as_path()
    };
    let Some((parent, prefix)) = split_address_prefix(&app.address_draft, base_dir) else {
        return Vec::new();
    };
    let Some(children) = app.tree_children_cache.get(&parent) else {
        return Vec::new();
    };
    children
        .iter()
        .filter(|(name, _)| prefix.is_empty() || name.to_ascii_lowercase().starts_with(&prefix))
        .take(8)
        .cloned()
        .collect()
}

/// Render Windows 11 Fluent real-time directory auto-complete dropdown beneath the address bar.
pub fn render_address_autocomplete(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Option<AnyElement> {
    let matches = address_autocomplete_matches(app);
    if matches.is_empty() {
        return None;
    }
    let active_ix = app.address_ac_index;
    let font = theme.icon_font.clone();
    Some(
        div()
            .id("addr-autocomplete-box")
            .absolute()
            .left(px(152.0))
            .top(px(80.0))
            .w(px(520.0))
            .p_1()
            .rounded(px(8.0))
            .bg(theme.surface_bg)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(matches.into_iter().enumerate().map(|(ix, (_, target))| {
                let display = target.display().to_string();
                let is_hi = active_ix == Some(ix);
                let f = font.clone();
                div()
                    .id(("addr-ac", ix))
                    .h(px(28.0))
                    .px_2p5()
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .bg(if is_hi {
                        theme.row_selected_bg
                    } else {
                        ExplorerTheme::transparent()
                    })
                    .hover(|st| st.bg(theme.row_hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.editing_address = false;
                            this.address_draft.clear();
                            this.address_ac_index = None;
                            this.navigate_active_tab(target.clone(), window, cx);
                            this.focus_list(window, cx);
                        }),
                    )
                    .child(
                        div()
                            .font_family(f)
                            .text_size(px(13.0))
                            .text_color(theme.folder_tint)
                            .child(fluent_icons::FOLDER),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(12.0))
                            .text_color(theme.text_primary)
                            .child(display),
                    )
            }))
            .into_any_element(),
    )
}
