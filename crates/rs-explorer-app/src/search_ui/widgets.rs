use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::search::SearchScope;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

pub(super) fn render_search_tips_row(
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let tips: [(&'static str, &'static str, &'static str, &'static str, bool); 5] = [
        (
            "tip-ext",
            s.tip_ext_label,
            "ext:pdf;docx",
            "ext:pdf;docx",
            true,
        ),
        ("tip-exc", s.tip_exclude_label, "!temp", "!temp", true),
        ("tip-or", s.tip_or_label, "A|B", "pdf|docx", true),
        ("tip-big", s.tip_large_label, ">50MB", "size:>50mb", true),
        ("tip-dir", s.tip_folder_label, "path:", "path:", false),
    ];
    div()
        .w_full()
        .px_2()
        .py_1p5()
        .rounded(px(5.0))
        .bg(theme.input_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .children(
            tips.into_iter()
                .map(|(id, label, badge, snippet, auto_run)| {
                    div()
                        .id(id)
                        .h(px(22.0))
                        .px_2()
                        .rounded(px(4.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .hover(|st| st.bg(theme.row_hover_bg).border_color(theme.accent_soft))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let cur = this.search_input.read(cx).text();
                            let next = if cur.trim().is_empty() {
                                snippet.to_string()
                            } else if cur
                                .split_whitespace()
                                .any(|t| t.eq_ignore_ascii_case(snippet))
                            {
                                cur
                            } else {
                                format!("{} {snippet}", cur.trim_end())
                            };
                            this.search_input
                                .update(cx, |f, cx| f.set_text(next.clone(), None, cx));
                            if auto_run {
                                this.start_deep_search(&next, cx);
                            } else {
                                let fh = this.search_input.read(cx).focus_handle.clone();
                                fh.focus(window, cx);
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_primary)
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(theme.text_muted)
                                .child(badge),
                        )
                }),
        )
        .child(
            div()
                .ml_1()
                .text_size(px(11.0))
                .text_color(theme.text_muted)
                .child(s.tip_pinyin_note),
        )
}

pub(super) fn render_history_row(
    history: Vec<String>,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let hist_font = theme.icon_font.clone();
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_1()
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(
                            div()
                                .font_family(hist_font)
                                .text_size(px(10.0))
                                .child(fluent_icons::HISTORY),
                        )
                        .child(s.search_history_label),
                )
                .children(history.into_iter().take(8).enumerate().map(|(ix, q)| {
                    let label = q.clone();
                    div()
                        .id(("sh-hist", ix))
                        .h(px(20.0))
                        .max_w(px(150.0))
                        .px_2()
                        .rounded(px(10.0))
                        .bg(theme.input_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.search_input
                                .update(cx, |f, cx| f.set_text(q.clone(), None, cx));
                            this.start_deep_search(&q, cx);
                        }))
                        .child(label)
                })),
        )
        .child(
            div()
                .id("sh-hist-clear")
                .flex_none()
                .px_1p5()
                .py_0p5()
                .rounded(px(4.0))
                .cursor_pointer()
                .text_size(px(10.5))
                .text_color(theme.text_muted)
                .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clear_search_history(cx);
                }))
                .child(s.search_history_clear),
        )
}

pub(super) fn scope_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    target: SearchScope,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    div()
        .id(id)
        .h(px(20.0))
        .px_2()
        .rounded(px(3.5))
        .flex()
        .items_center()
        .cursor_pointer()
        .text_size(px(11.0))
        .text_color(if active {
            theme.accent
        } else {
            theme.text_secondary
        })
        .bg(if active {
            theme.row_selected_bg
        } else {
            ExplorerTheme::transparent()
        })
        .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.search_scope = target;
            this.rerun_active_search(cx);
        }))
        .child(label)
}

pub(super) fn opt_chip(
    id: &'static str,
    label: &'static str,
    active: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(21.0))
        .px_2()
        .rounded(px(4.0))
        .border_1()
        .border_color(if active {
            theme.accent_soft
        } else {
            theme.border_subtle
        })
        .bg(if active {
            theme.row_selected_bg
        } else {
            theme.input_bg
        })
        .flex()
        .items_center()
        .cursor_pointer()
        .text_size(px(11.0))
        .text_color(if active {
            theme.accent
        } else {
            theme.text_secondary
        })
        .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn token_chip(
    id: &'static str,
    label: &'static str,
    token: &'static str,
    q_low: &str,
    group_prefixes: &'static [&'static str],
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> AnyElement {
    let active = q_low.split_whitespace().any(|t| t == token);
    opt_chip(
        id,
        label,
        active,
        theme,
        cx.listener(move |this, _, _, cx| {
            this.toggle_search_token(token, group_prefixes, cx);
        }),
    )
}

/// Insert, replace, or toggle off an Everything operator token inside the search text cleanly.
#[must_use]
pub fn apply_token_toggle(current: &str, token: &str, group_prefixes: &[&str]) -> String {
    let target_low = token.to_ascii_lowercase();
    let already_present = !target_low.is_empty()
        && current
            .split_whitespace()
            .any(|t| t.eq_ignore_ascii_case(&target_low));

    let mut kept: Vec<&str> = current
        .split_whitespace()
        .filter(|t| {
            let low = t.to_ascii_lowercase();
            !group_prefixes
                .iter()
                .any(|pref| low == *pref || low.starts_with(pref))
        })
        .collect();

    if !already_present && !token.is_empty() {
        kept.push(token);
    }
    kept.join(" ")
}

pub(super) fn format_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
