use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::search::{SearchEngineKind, SearchScope};
use rs_explorer_view::TabContentMode;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Sleek, zero-VRAM, pure-flat Everything + Flow Launcher Query Studio Panel rendered directly
/// beneath the Command Bar when toggled (`Ctrl+Shift+F` / `Ctrl+K`) or during active deep search.
pub fn render_search_panel(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let scope = app.search_scope;
    let opts = app.search_options;
    let current_q = app.search_input.read(cx).text();
    let q_low = current_q.to_lowercase();
    let tab = app.workspace.active_tab();

    let engine_badge = if app.indexing_in_progress {
        s.search_first_indexing.to_string()
    } else if let TabContentMode::DeepSearch { engine, .. } = &tab.content_mode {
        if tab.is_loading {
            s.status_searching_deep.to_string()
        } else {
            let name = match engine {
                SearchEngineKind::NtfsMft => s.status_engine_mft,
                SearchEngineKind::EverythingIpc => s.search_engine_everything,
                SearchEngineKind::InstantIndex => s.search_engine_instant,
                SearchEngineKind::ParallelStream => s.status_engine_stream,
            };
            match tab.last_elapsed_ms {
                Some(ms) => format!("{name} · {ms} ms"),
                None => name.to_string(),
            }
        }
    } else if app.indexed_entries_count > 0 {
        format!(
            "{} · {}",
            s.search_engine_instant,
            format_count(app.indexed_entries_count)
        )
    } else {
        s.search_panel_title.to_string()
    };

    let type_group: &[&str] = &["folder:", "file:", "kind:"];
    let size_group: &[&str] = &["size:"];
    let date_group: &[&str] = &["dm:"];

    let has_any_type = q_low
        .split_whitespace()
        .any(|t| t == "folder:" || t == "file:" || t.starts_with("kind:"));

    div()
        .id("advanced-search-panel")
        .w_full()
        .px_3()
        .py_1p5()
        .bg(theme.commandbar_bg)
        .border_b_1()
        .border_color(theme.border_subtle)
        .flex()
        .flex_col()
        .gap_1p5()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // Row 1: Scope selector + Flow/Everything mode toggles + live telemetry + Rebuild Index
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        // Scope segmented group
                        .child(
                            div()
                                .p(px(2.0))
                                .rounded(px(5.0))
                                .bg(theme.input_bg)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .child(scope_pill(
                                    "sp-dir",
                                    s.search_scope_dir,
                                    scope == SearchScope::CurrentDir,
                                    SearchScope::CurrentDir,
                                    theme,
                                    cx,
                                ))
                                .child(scope_pill(
                                    "sp-drive",
                                    s.search_scope_drive,
                                    scope == SearchScope::CurrentDrive,
                                    SearchScope::CurrentDrive,
                                    theme,
                                    cx,
                                ))
                                .child(scope_pill(
                                    "sp-all",
                                    s.search_scope_all,
                                    scope == SearchScope::AllDrives,
                                    SearchScope::AllDrives,
                                    theme,
                                    cx,
                                )),
                        )
                        .child(div().w(px(1.0)).h(px(14.0)).mx_1().bg(theme.border_subtle))
                        // Mode toggles
                        .child(opt_chip(
                            "opt-fuzzy",
                            s.search_opt_fuzzy,
                            opts.fuzzy,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.search_options.fuzzy = !this.search_options.fuzzy;
                                this.rerun_active_search(cx);
                            }),
                        ))
                        .child(opt_chip(
                            "opt-path",
                            s.search_opt_path,
                            opts.match_path,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.search_options.match_path = !this.search_options.match_path;
                                this.rerun_active_search(cx);
                            }),
                        ))
                        .child(opt_chip(
                            "opt-case",
                            s.search_opt_case,
                            opts.case_sensitive,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.search_options.case_sensitive =
                                    !this.search_options.case_sensitive;
                                this.rerun_active_search(cx);
                            }),
                        ))
                        .child(opt_chip(
                            "opt-regex",
                            s.search_opt_regex,
                            opts.use_regex,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.search_options.use_regex = !this.search_options.use_regex;
                                this.rerun_active_search(cx);
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .px_2()
                                .h(px(22.0))
                                .rounded(px(4.0))
                                .bg(theme.input_bg)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .items_center()
                                .text_size(px(11.0))
                                .text_color(theme.accent)
                                .child(engine_badge),
                        )
                        .child(
                            div()
                                .id("search-rebuild-idx")
                                .h(px(22.0))
                                .px_2()
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.rebuild_current_drive_index(cx);
                                }))
                                .child(
                                    div()
                                        .font_family(icon_font.clone())
                                        .text_size(px(10.0))
                                        .child(fluent_icons::REFRESH),
                                )
                                .child(s.search_rebuild_index),
                        )
                        .child(
                            div()
                                .id("search-panel-close")
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .font_family(icon_font)
                                .text_size(px(9.0))
                                .text_color(theme.text_muted)
                                .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search_panel_open = false;
                                    this.focus_list(window, cx);
                                    cx.notify();
                                }))
                                .child(fluent_icons::CLOSE),
                        ),
                ),
        )
        // Row 2: One-click Everything + Flow Launcher quick filter chips + syntax legend
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .overflow_hidden()
                        .child(opt_chip(
                            "chip-all",
                            s.filter_all,
                            !has_any_type,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_search_token("", &["folder:", "file:", "kind:"], cx);
                            }),
                        ))
                        .child(token_chip(
                            "chip-folder",
                            s.search_chip_folders,
                            "folder:",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-file",
                            s.search_chip_files,
                            "file:",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-img",
                            s.filter_images,
                            "kind:image",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-vid",
                            s.filter_videos,
                            "kind:video",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-doc",
                            s.search_chip_docs,
                            "kind:doc",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-code",
                            s.search_chip_code,
                            "kind:code",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-zip",
                            s.search_chip_archives,
                            "kind:archive",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-exe",
                            s.search_chip_apps,
                            "kind:exe",
                            &q_low,
                            type_group,
                            theme,
                            cx,
                        ))
                        .child(div().w(px(1.0)).h(px(12.0)).mx_0p5().bg(theme.border_subtle))
                        .child(token_chip(
                            "chip-10m",
                            ">10MB",
                            "size:>10mb",
                            &q_low,
                            size_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-100m",
                            ">100MB",
                            "size:>100mb",
                            &q_low,
                            size_group,
                            theme,
                            cx,
                        ))
                        .child(div().w(px(1.0)).h(px(12.0)).mx_0p5().bg(theme.border_subtle))
                        .child(token_chip(
                            "chip-today",
                            s.search_chip_today,
                            "dm:today",
                            &q_low,
                            date_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-week",
                            s.search_chip_week,
                            "dm:thisweek",
                            &q_low,
                            date_group,
                            theme,
                            cx,
                        ))
                        .child(token_chip(
                            "chip-month",
                            s.search_chip_month,
                            "dm:thismonth",
                            &q_low,
                            date_group,
                            theme,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(10.5))
                        .text_color(theme.text_muted)
                        .whitespace_nowrap()
                        .child(s.search_syntax_hint),
                ),
        )
}

fn scope_pill(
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

fn opt_chip(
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
fn token_chip(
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

fn format_count(n: usize) -> String {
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
