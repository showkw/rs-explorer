use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, RenderImage, SharedString, Styled, div, img, px,
};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::win_profile::WindowsLibrary;
use rs_explorer_view::TabLocation;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Read-only Windows Libraries & native `%USERPROFILE%\Links` Favorites cached off the UI thread.
#[derive(Debug, Clone)]
pub struct NavExtras {
    pub libraries: Vec<WindowsLibrary>,
    pub libraries_expanded: bool,
    pub native_favorites: Vec<(PathBuf, bool)>,
}

impl Default for NavExtras {
    fn default() -> Self {
        Self {
            libraries: Vec::new(),
            libraries_expanded: true,
            native_favorites: Vec::new(),
        }
    }
}

/// Build collapsible Windows Libraries sidebar rows (`库` / `Libraries`) strictly read-only.
pub fn build_libraries_section(
    app: &mut ExplorerApp,
    active_loc: &TabLocation,
    folder_icon: &Option<Arc<RenderImage>>,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    if !app.config.show_libraries || app.nav_extras.libraries.is_empty() {
        return Vec::new();
    }
    let s = current_strings();
    let expanded = app.nav_extras.libraries_expanded;
    let icon_font = theme.icon_font.clone();
    let libs = app.nav_extras.libraries.clone();
    let lib_icons: Vec<_> = libs
        .iter()
        .map(|l| app.icon_cache.path_small_icon(&l.primary_folder))
        .collect();

    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(
        div()
            .id("nav-libraries-root")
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
            .hover(|st| st.bg(theme.row_hover_bg))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.nav_extras.libraries_expanded = !this.nav_extras.libraries_expanded;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(18.0))
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(icon_font.clone())
                    .text_size(px(9.0))
                    .text_color(theme.text_muted)
                    .child(if expanded {
                        fluent_icons::CHEVRON_DOWN
                    } else {
                        fluent_icons::CHEVRON_RIGHT
                    }),
            )
            .child(
                div()
                    .font_family(icon_font)
                    .text_size(px(14.0))
                    .text_color(theme.accent)
                    .child(fluent_icons::FOLDER_OPEN),
            )
            .child(s.libraries)
            .into_any_element(),
    );

    if expanded {
        for (ix, lib) in libs.iter().enumerate() {
            let icon_opt = lib_icons.get(ix).cloned().flatten();
            push_tree_node(
                &mut rows,
                app,
                "lib",
                &lib.primary_folder,
                lib.name.clone(),
                icon_opt,
                fluent_icons::FOLDER,
                1,
                active_loc,
                folder_icon,
                theme,
                cx,
            );
            for extra_dir in lib.folders.iter().skip(1) {
                let extra_label = extra_dir.file_name().map_or_else(
                    || extra_dir.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let extra_icon = app.icon_cache.path_small_icon(extra_dir);
                push_tree_node(
                    &mut rows,
                    app,
                    "lib",
                    extra_dir,
                    extra_label,
                    extra_icon,
                    fluent_icons::FOLDER,
                    2,
                    active_loc,
                    folder_icon,
                    theme,
                    cx,
                );
            }
        }
    }
    rows
}

const MAX_TREE_DEPTH: usize = 4;
const MAX_VISIBLE_TREE_CHILDREN: usize = 120;

/// Recursively append an expandable left-sidebar tree node (drive / OneDrive / subdirectory)
/// using asynchronously loaded `tree_children_cache` without ever touching disk on the UI thread.
#[allow(clippy::too_many_arguments)]
pub fn push_tree_node(
    out: &mut Vec<AnyElement>,
    app: &ExplorerApp,
    id_prefix: &'static str,
    path: &Path,
    label: String,
    icon_opt: Option<Arc<RenderImage>>,
    fallback_glyph: &'static str,
    depth: usize,
    active_loc: &TabLocation,
    folder_icon: &Option<Arc<RenderImage>>,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) {
    let can_expand = depth < MAX_TREE_DEPTH;
    let is_current = active_loc.directory_path() == Some(path);
    let expanded = can_expand && app.expanded_tree_dirs.contains(path);
    let indent = 6.0 + depth as f32 * 14.0;
    let target = path.to_path_buf();
    let target_ctx = path.to_path_buf();
    let target_chev = path.to_path_buf();
    let target_drop = path.to_path_buf();
    let font = theme.icon_font.clone();
    let node_id = out.len();

    out.push(
        div()
            .id(SharedString::from(format!("{id_prefix}-node-{node_id}")))
            .relative()
            .h(px(26.0))
            .pl(px(indent))
            .pr_2()
            .rounded(px(5.0))
            .flex()
            .items_center()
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
            .child(app.integrations.drop_zones.overlay(target_drop))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.navigate_active_tab(target.clone(), window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if id_prefix == "pc" && depth == 1 {
                        this.open_drive_context_menu(
                            target_ctx.clone(),
                            true,
                            event.position,
                            window,
                            cx,
                        );
                    } else {
                        this.open_path_context_menu(
                            target_ctx.clone(),
                            true,
                            event.position,
                            window,
                            cx,
                        );
                    }
                }),
            )
            .child(if can_expand {
                div()
                    .id(SharedString::from(format!("{id_prefix}-chev-{node_id}")))
                    .w(px(16.0))
                    .h(px(20.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(font.clone())
                    .text_size(px(9.0))
                    .text_color(theme.text_muted)
                    .hover(|st| st.bg(theme.tab_hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_sidebar_tree_node(target_chev.clone(), cx);
                        }),
                    )
                    .child(if expanded {
                        fluent_icons::CHEVRON_DOWN
                    } else {
                        fluent_icons::CHEVRON_RIGHT
                    })
                    .into_any_element()
            } else {
                div().w(px(16.0)).h(px(20.0)).into_any_element()
            })
            .child(if let Some(icon) = icon_opt {
                img(icon)
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex_none()
                    .into_any_element()
            } else {
                div()
                    .w(px(16.0))
                    .flex_none()
                    .font_family(font)
                    .text_size(px(14.0))
                    .text_color(if depth > 1 {
                        theme.folder_tint
                    } else {
                        theme.accent
                    })
                    .child(fallback_glyph)
                    .into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(label),
            )
            .into_any_element(),
    );

    if expanded && let Some(children) = app.tree_children_cache.get(path) {
        for (child_name, child_path) in children.iter().take(MAX_VISIBLE_TREE_CHILDREN) {
            push_tree_node(
                out,
                app,
                id_prefix,
                child_path,
                child_name.clone(),
                folder_icon.clone(),
                fluent_icons::FOLDER,
                depth + 1,
                active_loc,
                folder_icon,
                theme,
                cx,
            );
        }
        if children.len() > MAX_VISIBLE_TREE_CHILDREN {
            let overflow_target = path.to_path_buf();
            let remaining = children.len() - MAX_VISIBLE_TREE_CHILDREN;
            let suffix = if children.len() >= 2_000 { "+" } else { "" };
            let more_id = out.len();
            out.push(
                div()
                    .id(SharedString::from(format!("{id_prefix}-more-{more_id}")))
                    .h(px(24.0))
                    .pl(px(indent + 30.0))
                    .pr_2()
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .hover(|st| st.bg(theme.row_hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.navigate_active_tab(overflow_target.clone(), window, cx);
                        }),
                    )
                    .child(format!("... (+{remaining}{suffix})"))
                    .into_any_element(),
            );
        }
    }
}
