use std::path::PathBuf;

use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, img, prelude::*, px,
};
use rs_explorer_core::config::RightPaneMode;
use rs_explorer_core::entry::{FileEntry, format_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Cached non-blocking preview snippet loaded off the GPUI UI thread for the active selection.
#[derive(Debug, Clone, Default)]
pub struct PreviewState {
    pub path: Option<PathBuf>,
    pub text_snippet: Option<String>,
    pub is_binary: bool,
    pub loading: bool,
}

/// Render the native Windows 11 right-hand Preview Pane (`Alt+P`) or Details Pane (`Alt+Shift+P`),
/// never performing synchronous disk I/O on the UI thread.
pub fn render_side_pane(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let mode = app.config.right_pane;
    let icon_font = theme.icon_font.clone();

    let selected: Option<FileEntry> = if app.workspace.active_tab().is_virtual() {
        app.selected_home_item.as_ref().map(|(p, is_dir)| {
            let name = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            FileEntry::new(
                name,
                p.clone(),
                if *is_dir {
                    rs_explorer_core::entry::FileKind::Directory
                } else {
                    rs_explorer_core::entry::FileKind::File
                },
                None,
                None,
                Default::default(),
            )
        })
    } else {
        app.workspace.active_tab().focused_entry().cloned()
    };

    let header_title = match mode {
        RightPaneMode::Details => s.cmd_details_pane,
        _ => s.cmd_preview_pane,
    };

    let mut panel = div()
        .id("right-side-pane")
        .w(px(300.0))
        .flex_none()
        .h_full()
        .bg(theme.sidebar_bg)
        .border_l_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .h(px(34.0))
                .px_3()
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(header_title),
                )
                .child(
                    div()
                        .id("close-right-pane")
                        .w(px(22.0))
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_right_pane(RightPaneMode::None, cx);
                        }))
                        .child(fluent_icons::CLOSE),
                ),
        );

    let Some(entry) = selected else {
        return panel.child(
            div()
                .flex_1()
                .px_4()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme.text_muted)
                .child(s.preview_select_file),
        );
    };

    let icon_opt =
        app.icon_cache
            .entry_large_icon_for_path(&entry.path, &entry.extension, entry.is_dir());
    let type_label = app
        .icon_cache
        .entry_type_name_for_path(&entry.path, &entry.extension, entry.is_dir())
        .map_or_else(|| entry.type_label(), str::to_string);
    let size_text = entry
        .size
        .map(format_size)
        .unwrap_or_else(|| "—".to_string());
    let modified_text = format_timestamp(entry.modified_unix_secs);
    let attrs_text = format_attributes(&entry);
    let preview = app.preview_state.clone();
    let entry_path_str = entry.path.display().to_string();
    let copy_path = entry.path.clone();
    let prop_path = entry.path.clone();

    let body = div()
        .id("right-pane-scroll")
        .flex_1()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(if let Some(ic) = icon_opt {
                    img(ic)
                        .w(px(40.0))
                        .h(px(40.0))
                        .flex_none()
                        .into_any_element()
                } else {
                    div()
                        .w(px(40.0))
                        .h(px(40.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(icon_font)
                        .text_size(px(28.0))
                        .text_color(if entry.is_dir() {
                            theme.folder_tint
                        } else {
                            theme.text_secondary
                        })
                        .child(if entry.is_dir() {
                            fluent_icons::FOLDER
                        } else {
                            fluent_icons::DOCUMENT
                        })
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
                                .text_size(px(12.5))
                                .text_color(theme.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(entry.display_label().to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(type_label),
                        ),
                ),
        )
        .when(mode == RightPaneMode::Preview && !entry.is_dir(), |el| {
            let content_box = if preview.loading && preview.path.as_ref() == Some(&entry.path) {
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(theme.content_bg)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.loading_folder)
            } else if let Some(ref text) = preview.text_snippet
                && preview.path.as_ref() == Some(&entry.path)
            {
                div()
                    .p_2p5()
                    .rounded(px(6.0))
                    .bg(theme.content_bg)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .text_xs()
                    .text_color(theme.text_primary)
                    .child(text.clone())
            } else {
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(theme.content_bg)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.preview_binary)
            };
            el.child(content_box)
        })
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
        .child(detail_field(s.col_size, size_text, theme))
        .child(detail_field(s.col_modified, modified_text, theme))
        .child(detail_field(s.details_attributes, attrs_text, theme))
        .child(detail_field(s.details_path, entry_path_str, theme))
        .child(
            div()
                .pt_2()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("pane-copy-path")
                        .px_2p5()
                        .py_1()
                        .rounded(px(5.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(|st| st.bg(theme.row_hover_bg))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_paths_as_text(std::slice::from_ref(&copy_path), cx);
                        }))
                        .child(s.ctx_copy_path),
                )
                .child(
                    div()
                        .id("pane-open-props")
                        .px_2p5()
                        .py_1()
                        .rounded(px(5.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(|st| st.bg(theme.row_hover_bg))
                        .on_click(cx.listener(move |this, _, window, _| {
                            this.show_properties_for(prop_path.clone(), window);
                        }))
                        .child(s.ctx_properties),
                ),
        );

    panel = panel.child(body);
    panel
}

fn detail_field(label: &'static str, value: String, theme: &ExplorerTheme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(div().text_xs().text_color(theme.text_muted).child(label))
        .child(div().text_xs().text_color(theme.text_primary).child(value))
}

fn format_attributes(entry: &FileEntry) -> String {
    let mut parts = Vec::new();
    if entry.attributes.readonly {
        parts.push("R");
    }
    if entry.attributes.hidden {
        parts.push("H");
    }
    if entry.attributes.system {
        parts.push("S");
    }
    if entry.attributes.reparse_point {
        parts.push("L");
    }
    if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(" ")
    }
}
