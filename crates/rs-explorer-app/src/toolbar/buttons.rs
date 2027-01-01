use gpui::{
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::*, px,
};

use crate::theme::{ExplorerTheme, fluent_icons};

pub(super) fn is_archive_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst"
    )
}

pub(super) fn nav_icon_btn(
    id: &'static str,
    glyph: &'static str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(32.0))
        .h(px(32.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .font_family(icon_font.clone())
        .text_size(px(13.0))
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .opacity(if enabled { 1.0 } else { 0.45 })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(glyph)
}

pub(super) fn cmd_icon_only(
    id: &'static str,
    glyph: &'static str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.0))
        .h(px(30.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .font_family(icon_font.clone())
        .text_size(px(14.0))
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .opacity(if enabled { 1.0 } else { 0.42 })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(glyph)
}

pub(super) fn cmd_dropdown_btn(
    id: &'static str,
    glyph: &'static str,
    label: &str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(30.0))
        .px_2()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .gap_1p5()
        .text_xs()
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .opacity(if enabled { 1.0 } else { 0.45 })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(
            div()
                .font_family(icon_font.clone())
                .text_size(px(13.0))
                .child(glyph),
        )
        .child(label.to_string())
        .child(
            div()
                .font_family(icon_font.clone())
                .text_size(px(8.0))
                .text_color(theme.text_muted)
                .child(fluent_icons::CHEVRON_DOWN),
        )
}

pub(super) fn divider(theme: &ExplorerTheme) -> impl IntoElement {
    div().w(px(1.0)).h(px(18.0)).mx_1().bg(theme.border_subtle)
}
