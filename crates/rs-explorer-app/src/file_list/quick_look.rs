use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, img, prelude::*, px, rgba,
};
use rs_explorer_core::entry::{format_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::{render_highlighted_code_preview, render_markdown_preview};

/// Centered Win11 Fluent Quick Look preview overlay triggered via `Space` on any selected item.
/// Reuses `app.preview_state` (zero extra image decoding or VRAM duplication) and supports
/// seamless `Up`/`Down` navigation while open.
pub fn render_quick_look(
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let entry = app.workspace.active_tab().focused_entry().cloned();
    let Some(entry) = entry else {
        return div().into_any_element();
    };
    let is_dir = entry.is_dir();
    let path = entry.path.clone();
    let icon = app
        .icon_cache
        .entry_icon_for_path(&entry.path, &entry.extension, is_dir);
    let size_text = entry.size.map(format_size).unwrap_or_default();
    let mod_text = format_timestamp(entry.modified_unix_secs);
    let meta_line = if size_text.is_empty() {
        format!("{} · {mod_text}", entry.type_label())
    } else {
        format!("{} · {size_text} · {mod_text}", entry.type_label())
    };
    let vp = window.viewport_size();
    let modal_w = (f32::from(vp.width) - 120.0).clamp(480.0, 860.0);
    let modal_h = (f32::from(vp.height) - 110.0).clamp(360.0, 640.0);

    let preview_matches = app.preview_state.path.as_ref() == Some(&path);
    let body = if app.preview_state.loading && preview_matches {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(theme.text_muted)
            .child(s.loading_folder)
            .into_any_element()
    } else if preview_matches && let Some((ref image, w, h)) = app.preview_state.image_preview {
        div()
            .flex_1()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p_4()
            .overflow_hidden()
            .child(
                img(image.clone())
                    .max_w_full()
                    .max_h(px((modal_h - 120.0).max(200.0)))
                    .object_fit(ObjectFit::Contain),
            )
            .child(div().text_xs().text_color(theme.text_muted).child({
                let (dw, dh) = app.preview_state.source_dimensions.unwrap_or((w, h));
                format!("{dw} × {dh} px")
            }))
            .into_any_element()
    } else if preview_matches && let Some(ref text) = app.preview_state.text_snippet {
        if app.preview_state.is_markdown {
            div()
                .id("ql-md-scroll")
                .flex_1()
                .size_full()
                .overflow_y_scroll()
                .p_5()
                .child(render_markdown_preview(text, theme))
                .into_any_element()
        } else if let Some(ref lines) = app.preview_state.highlighted_lines {
            div()
                .id("ql-txt-scroll")
                .flex_1()
                .size_full()
                .overflow_y_scroll()
                .p_4()
                .child(render_highlighted_code_preview(lines, theme))
                .into_any_element()
        } else {
            div()
                .id("ql-txt-scroll")
                .flex_1()
                .size_full()
                .overflow_y_scroll()
                .p_5()
                .text_xs()
                .text_color(theme.text_primary)
                .child(text.clone())
                .into_any_element()
        }
    } else {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .child(if let Some(ic) = icon.clone() {
                img(ic).w(px(56.0)).h(px(56.0)).into_any_element()
            } else {
                div()
                    .font_family(theme.icon_font.clone())
                    .text_size(px(42.0))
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
                    .text_sm()
                    .text_color(theme.text_primary)
                    .child(entry.display_label().to_string()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(if is_dir {
                        entry.path.display().to_string()
                    } else {
                        s.preview_binary.to_string()
                    }),
            )
            .into_any_element()
    };

    let open_path = path;
    div()
        .id("quick-look-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x0000_0055))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                this.quick_look_open = false;
                this.focus_list(window, cx);
                cx.notify();
            }),
        )
        .child(
            div()
                .id("quick-look-modal")
                .w(px(modal_w))
                .h(px(modal_h))
                .rounded(px(10.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .h(px(44.0))
                        .px_4()
                        .bg(theme.commandbar_bg)
                        .border_b_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .child(if let Some(ic) = icon {
                                    img(ic)
                                        .w(px(18.0))
                                        .h(px(18.0))
                                        .flex_none()
                                        .into_any_element()
                                } else {
                                    div()
                                        .font_family(theme.icon_font.clone())
                                        .text_size(px(14.0))
                                        .text_color(theme.accent)
                                        .child(fluent_icons::EYE)
                                        .into_any_element()
                                })
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .whitespace_nowrap()
                                        .child(entry.display_label().to_string()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .whitespace_nowrap()
                                        .child(meta_line),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .id("ql-open-btn")
                                        .h(px(26.0))
                                        .px_2p5()
                                        .rounded(px(5.0))
                                        .bg(theme.input_bg)
                                        .border_1()
                                        .border_color(theme.border)
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .hover(|st| st.bg(theme.row_hover_bg))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.quick_look_open = false;
                                            this.open_entry_path(
                                                open_path.clone(),
                                                is_dir,
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(s.ctx_open),
                                )
                                .child(
                                    div()
                                        .id("ql-close-btn")
                                        .h(px(26.0))
                                        .px_2p5()
                                        .rounded(px(5.0))
                                        .bg(theme.input_bg)
                                        .border_1()
                                        .border_color(theme.border)
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(theme.text_secondary)
                                        .hover(|st| st.bg(theme.row_hover_bg))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.quick_look_open = false;
                                            this.focus_list(window, cx);
                                            cx.notify();
                                        }))
                                        .child(s.quick_look_close),
                                ),
                        ),
                )
                .child(body),
        )
        .into_any_element()
}
