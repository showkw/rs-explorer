use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    Context, CursorStyle, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, RenderImage, StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};
use rs_explorer_core::config::RightPaneMode;
use rs_explorer_core::entry::{FileEntry, format_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::preview::{CodeSpan, ExifMetadata, MediaMetadata};

use crate::actions::integrations::render_media_metadata_fields;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::md_preview::{render_highlighted_code_preview, render_markdown_preview};

/// Cached non-blocking preview payload loaded off the GPUI UI thread for the active selection.
#[derive(Clone, Default)]
pub struct PreviewState {
    pub path: Option<PathBuf>,
    pub image_preview: Option<(Arc<RenderImage>, u32, u32)>,
    /// True source pixel dimensions parsed from image file headers (e.g. `3840 × 2160`).
    pub source_dimensions: Option<(u32, u32)>,
    /// Camera & capture EXIF metadata parsed safely from JPEG APP1 headers.
    pub exif: Option<ExifMetadata>,
    /// Pure-Rust bounded audio/video/image media metadata (duration, bitrate, ID3/MP4 tags).
    pub media_meta: Option<MediaMetadata>,
    /// `None` = fit to pane width/height; `Some(z)` = explicit zoom multiplier (`0.25..=3.0`).
    pub image_zoom: Option<f32>,
    pub text_snippet: Option<String>,
    /// Background-precomputed syntax-highlighted code lines (zero tokenization during render).
    pub highlighted_lines: Option<Arc<Vec<Vec<CodeSpan>>>>,
    pub is_markdown: bool,
    pub is_binary: bool,
    pub loading: bool,
}

/// Render the native Windows 11 right-hand Preview Pane (`Alt+P`) or Details Pane (`Alt+Shift+P`),
/// with a draggable left-edge resizer (`220px..=760px`), native Windows thumbnail rendering
/// (images / videos / PDFs), and rich Markdown rendering — strictly zero UI-thread disk I/O.
pub fn render_side_pane(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let mode = app.config.right_pane;
    let pane_w = app.config.preview_pane_width.clamp(220.0, 760.0);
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

    let resizer = div()
        .id("preview-pane-resizer")
        .w(px(5.0))
        .h_full()
        .flex_none()
        .cursor(CursorStyle::ResizeLeftRight)
        .bg(theme.border_subtle)
        .hover(|st| st.bg(theme.accent))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let start_x: f32 = event.position.x.into();
                this.drag.resizing_preview_pane =
                    Some((start_x, this.config.preview_pane_width.clamp(220.0, 760.0)));
            }),
        );

    let mut panel = div()
        .id("right-side-pane")
        .w(px(pane_w))
        .flex_none()
        .h_full()
        .bg(theme.sidebar_bg)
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
        panel = panel.child(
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
        return div()
            .h_full()
            .flex_none()
            .flex()
            .child(resizer)
            .child(panel);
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
    let preview_matches = preview.path.as_ref() == Some(&entry.path);
    let entry_path_str = entry.path.display().to_string();
    let copy_path = entry.path.clone();
    let prop_path = entry.path.clone();
    let max_img_w = (pane_w - 40.0).max(160.0);
    let max_img_h = 460.0_f32;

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
                                .child(type_label.clone()),
                        ),
                ),
        )
        .when(!entry.is_dir(), |el| {
            if preview_matches && let Some((ref render_img, iw, ih)) = preview.image_preview {
                let fit_scale = (max_img_w / (iw.max(1) as f32))
                    .min(max_img_h / (ih.max(1) as f32))
                    .min(1.0);
                let eff_scale = preview.image_zoom.unwrap_or(fit_scale).clamp(0.2, 3.0);
                let disp_w = (iw as f32 * eff_scale).max(32.0);
                let disp_h = (ih as f32 * eff_scale).max(32.0);
                let pct = (eff_scale * 100.0).round() as u32;
                let ext_badge = if entry.extension.is_empty() {
                    type_label.clone()
                } else {
                    entry.extension.to_ascii_uppercase()
                };
                return el.child(
                    div()
                        .w_full()
                        .rounded(px(6.0))
                        .bg(theme.content_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .when(mode == RightPaneMode::Preview, |box_el| {
                            box_el.child(
                                div()
                                    .h(px(32.0))
                                    .px_2()
                                    .border_b_1()
                                    .border_color(theme.border_subtle)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .text_color(theme.text_secondary)
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(zoom_btn(
                                                "preview-zoom-fit",
                                                "Fit",
                                                preview.image_zoom.is_none(),
                                                theme,
                                                cx.listener(|this, _, _, cx| {
                                                    this.preview_state.image_zoom = None;
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(zoom_btn(
                                                "preview-zoom-1to1",
                                                "1:1",
                                                preview.image_zoom == Some(1.0),
                                                theme,
                                                cx.listener(|this, _, _, cx| {
                                                    this.preview_state.image_zoom = Some(1.0);
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(zoom_btn(
                                                "preview-zoom-out",
                                                "−",
                                                false,
                                                theme,
                                                cx.listener(move |this, _, _, cx| {
                                                    let cur = this
                                                        .preview_state
                                                        .image_zoom
                                                        .unwrap_or(fit_scale);
                                                    this.preview_state.image_zoom =
                                                        Some((cur / 1.25).clamp(0.2, 3.0));
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(zoom_btn(
                                                "preview-zoom-in",
                                                "+",
                                                false,
                                                theme,
                                                cx.listener(move |this, _, _, cx| {
                                                    let cur = this
                                                        .preview_state
                                                        .image_zoom
                                                        .unwrap_or(fit_scale);
                                                    this.preview_state.image_zoom =
                                                        Some((cur * 1.25).clamp(0.2, 3.0));
                                                    cx.notify();
                                                }),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(theme.text_muted)
                                            .child(format!("{pct}%")),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .id("preview-img-stage")
                                .w_full()
                                .min_h(px(200.0))
                                .max_h(px(480.0))
                                .overflow_scroll()
                                .p_2p5()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(img(render_img.clone()).w(px(disp_w)).h(px(disp_h))),
                        )
                        .child(
                            div()
                                .px_2p5()
                                .py_1p5()
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(meta_pill(ext_badge, theme))
                                .child(meta_pill(size_text.clone(), theme))
                                .child(meta_pill(
                                    {
                                        let (dw, dh) =
                                            preview.source_dimensions.unwrap_or((iw, ih));
                                        format!("{dw} × {dh} px")
                                    },
                                    theme,
                                )),
                        ),
                );
            }
            if mode != RightPaneMode::Preview {
                return el;
            }
            let content_box = if preview.loading && preview_matches {
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(theme.content_bg)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.loading_folder)
                    .into_any_element()
            } else if preview_matches && let Some(ref text) = preview.text_snippet {
                if preview.is_markdown {
                    div()
                        .p_3()
                        .rounded(px(6.0))
                        .bg(theme.content_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .child(render_markdown_preview(text, theme))
                        .into_any_element()
                } else if let Some(ref lines) = preview.highlighted_lines {
                    render_highlighted_code_preview(lines, theme)
                } else {
                    div()
                        .p_2()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(text.clone())
                        .into_any_element()
                }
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
                    .into_any_element()
            };
            el.child(content_box)
        })
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
        .when_some(
            (preview_matches)
                .then_some(preview.source_dimensions)
                .flatten(),
            |el, (dw, dh)| {
                el.child(detail_field(
                    s.details_dimensions,
                    format!("{dw} × {dh} px"),
                    theme,
                ))
            },
        )
        .when_some(
            preview_matches.then(|| preview.exif.clone()).flatten(),
            |el, exif| {
                el.when_some(exif.camera, |e, v| {
                    e.child(detail_field(s.exif_camera, v, theme))
                })
                .when_some(exif.date_taken, |e, v| {
                    e.child(detail_field(s.exif_date_taken, v, theme))
                })
                .when_some(exif.exposure, |e, v| {
                    e.child(detail_field(s.exif_exposure, v, theme))
                })
                .when_some(exif.focal_length, |e, v| {
                    e.child(detail_field(s.exif_focal, v, theme))
                })
            },
        )
        .when_some(
            preview_matches
                .then(|| preview.media_meta.clone())
                .flatten(),
            |el, meta| el.children(render_media_metadata_fields(&meta, theme)),
        )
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
    div()
        .h_full()
        .flex_none()
        .flex()
        .child(resizer)
        .child(panel)
}

fn zoom_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(22.0))
        .px_1p5()
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(11.0))
        .bg(if active {
            theme.row_selected_bg
        } else {
            ExplorerTheme::transparent()
        })
        .border_1()
        .border_color(if active {
            theme.accent_soft
        } else {
            theme.border_subtle
        })
        .text_color(theme.text_primary)
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_click(on_click)
        .child(label)
}

fn meta_pill(text: String, theme: &ExplorerTheme) -> impl IntoElement {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(10.0))
        .bg(theme.surface_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .text_size(px(10.5))
        .text_color(theme.text_secondary)
        .child(text)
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
