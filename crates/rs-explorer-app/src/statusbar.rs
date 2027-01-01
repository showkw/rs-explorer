use gpui::{Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use rs_explorer_core::entry::format_size;
use rs_explorer_view::TabContentMode;

use crate::explorer_view::ExplorerApp;
use crate::theme::ExplorerTheme;

/// Bottom Windows 11-style status bar showing item count, selection bytes, search engine, and timing.
pub fn render_statusbar(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    _cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let tab = app.workspace.active_tab();
    let summary = app.workspace.status_summary();
    let count_text = format!("{} 个项目", summary.total_items);
    let selection_text = if summary.selected_count > 0 {
        if summary.selected_bytes > 0 {
            format!(
                "已选择 {} 个项目  {}",
                summary.selected_count,
                format_size(summary.selected_bytes)
            )
        } else {
            format!("已选择 {} 个项目", summary.selected_count)
        }
    } else {
        String::new()
    };

    let perf_text = match &tab.content_mode {
        TabContentMode::DeepSearch { used_mft, .. } => {
            if summary.is_loading {
                "正在深度搜索...".to_string()
            } else {
                let engine = if *used_mft {
                    "NTFS $MFT 索引"
                } else {
                    "流式递归搜索"
                };
                match summary.elapsed_ms {
                    Some(ms) => format!("{engine} · {ms} ms (Esc 返回)"),
                    None => format!("{engine} (Esc 返回)"),
                }
            }
        }
        TabContentMode::Directory => {
            if summary.is_loading {
                "正在流式加载...".to_string()
            } else if let Some(ms) = summary.elapsed_ms {
                format!("{ms} ms")
            } else {
                String::new()
            }
        }
    };

    div()
        .h(px(28.0))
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
                .gap_3()
                .when(!perf_text.is_empty(), |el| {
                    el.child(div().text_color(theme.text_muted).child(perf_text))
                }),
        )
}
