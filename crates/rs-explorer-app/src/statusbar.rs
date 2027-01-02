use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::*, px,
};
use rs_explorer_core::config::ViewMode;
use rs_explorer_core::entry::format_size;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::search::SearchEngineKind;
use rs_explorer_view::{TabContentMode, TabLocation};

use crate::explorer_view::ExplorerApp;
use crate::theme::ExplorerTheme;

/// Bottom Windows 11-style status bar localized to the active Windows UI language.
pub fn render_statusbar(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let tab = app.workspace.active_tab();
    let summary = app.workspace.status_summary();
    let view_mode = app.config.view_mode;
    let is_details = view_mode == ViewMode::Details;

    let count_text = if tab.location.is_settings() {
        format!("{} v{}", s.app_display_name, env!("CARGO_PKG_VERSION"))
    } else {
        let total_count = match tab.location {
            TabLocation::Home => {
                app.quick_access.iter().filter(|q| q.id != "home").count()
                    + app.recent_files.len()
                    + app.drives.len()
            }
            TabLocation::ThisPc => app.drives.len(),
            TabLocation::Network => app
                .drives
                .iter()
                .filter(|d| d.drive_kind == rs_explorer_core::entry::DriveKind::Network)
                .count(),
            TabLocation::Linux => app.wsl_distros.len(),
            TabLocation::Settings => 0,
            TabLocation::Directory(_) => summary.total_items,
        };
        s.items_count(total_count)
    };

    let selection_text = if !tab.is_virtual() && summary.selected_count > 0 {
        let sz = (summary.selected_bytes > 0).then(|| format_size(summary.selected_bytes));
        s.selected_items(summary.selected_count, sz.as_deref())
    } else {
        String::new()
    };

    let status_hint = if tab.is_virtual() {
        String::new()
    } else {
        match &tab.content_mode {
            TabContentMode::DeepSearch { engine, .. } => {
                if app.indexing_in_progress {
                    if summary.total_items > 0 {
                        format!("{} ({})", s.search_first_indexing, summary.total_items)
                    } else {
                        s.search_first_indexing.to_string()
                    }
                } else if summary.is_loading {
                    if summary.total_items > 0 {
                        format!("{} ({})", s.status_searching_deep, summary.total_items)
                    } else {
                        s.status_searching_deep.to_string()
                    }
                } else {
                    let label = match engine {
                        SearchEngineKind::NtfsMft => s.status_engine_mft,
                        SearchEngineKind::EverythingIpc => s.search_engine_everything,
                        SearchEngineKind::InstantIndex => s.search_engine_instant,
                        SearchEngineKind::ParallelStream => s.status_engine_stream,
                    };
                    match summary.elapsed_ms {
                        Some(ms) => format!(
                            "{label} · {} ({})",
                            crate::search_ui::format_elapsed_ms(ms),
                            s.status_esc_return
                        ),
                        None => format!("{label} ({})", s.status_esc_return),
                    }
                }
            }
            TabContentMode::Directory => {
                if summary.is_loading {
                    s.status_loading.to_string()
                } else {
                    String::new()
                }
            }
        }
    };

    div()
        .h(px(26.0))
        .w_full()
        .px_3()
        .flex()
        .items_center()
        .justify_between()
        .bg(theme.commandbar_bg)
        .border_t_1()
        .border_color(theme.border_subtle)
        .text_xs()
        .text_color(theme.text_secondary)
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(count_text)
                .when(!selection_text.is_empty(), |el| {
                    el.child(div().w(px(1.0)).h(px(12.0)).bg(theme.border))
                        .child(selection_text)
                })
                .when_some(app.toast_message.as_ref(), |el, (msg, is_err)| {
                    let color = if *is_err { theme.danger } else { theme.accent };
                    el.child(div().w(px(1.0)).h(px(12.0)).bg(theme.border))
                        .child(div().text_color(color).child(msg.clone()))
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(!status_hint.is_empty(), |el| {
                    el.child(div().text_color(theme.text_muted).child(status_hint))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .id("status-view-details")
                                .w(px(22.0))
                                .h(px(20.0))
                                .rounded(px(2.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .bg(if is_details {
                                    theme.row_selected_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .border_1()
                                .border_color(if is_details {
                                    theme.accent
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_view_mode(ViewMode::Details, cx);
                                }))
                                .child(
                                    // Native Win11 Details icon: 4 crisp horizontal lines.
                                    div()
                                        .w(px(11.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(div().w_full().h(px(1.0)).bg(theme.text_primary))
                                        .child(div().w_full().h(px(1.0)).bg(theme.text_primary))
                                        .child(div().w_full().h(px(1.0)).bg(theme.text_primary))
                                        .child(div().w_full().h(px(1.0)).bg(theme.text_primary)),
                                ),
                        )
                        .child(
                            div()
                                .id("status-view-thumbnails")
                                .w(px(22.0))
                                .h(px(20.0))
                                .rounded(px(2.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .bg(if !is_details {
                                    theme.row_selected_bg
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .border_1()
                                .border_color(if !is_details {
                                    theme.accent
                                } else {
                                    ExplorerTheme::transparent()
                                })
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_view_mode(ViewMode::LargeIcons, cx);
                                }))
                                .child(
                                    // Native Win11 Large Thumbnails icon: square frame + bottom label bar.
                                    div()
                                        .w(px(11.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .w(px(11.0))
                                                .h(px(8.0))
                                                .border_1()
                                                .border_color(theme.text_primary),
                                        )
                                        .child(div().w_full().h(px(1.0)).bg(theme.text_primary)),
                                ),
                        ),
                ),
        )
}
