use std::collections::HashMap;

use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::*, px,
};
use rs_explorer_core::entry::{format_size, format_timestamp};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::transfer::{
    ConflictAction, ConflictDecision, TransferKind, TransferManager, TransferProgress,
};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons, win11_checkbox_box};

/// Non-blocking file transfer manager & floating panel UI state stored on [`ExplorerApp`].
pub struct TransferUiState {
    pub manager: TransferManager,
    pub active: Option<TransferProgress>,
    pub collapsed: bool,
    pub apply_all: bool,
    /// Owning window HWND (used for `SetClipboardData` when trimming partial Cut batches).
    pub window_hwnd: isize,
    /// Maps in-flight Cut-Paste `TransferManager` job IDs to their claimed Win32 clipboard seq.
    pub pending_cut_clipboard: HashMap<u64, u32>,
    /// Last observed Win32 clipboard sequence number (`GetClipboardSequenceNumber`).
    pub clipboard_seq: u32,
    /// Cached `IsClipboardFormatAvailable(CF_HDROP)` state for `clipboard_seq`.
    pub clipboard_has_files: bool,
    /// Number of queued `ShellRequest::ClipboardWrite` calls still in flight on `ShellWorker`.
    pub pending_clipboard_writes: u32,
    /// Monotonic identifier for the most recent `ClipboardWrite` issued by this window.
    pub latest_clipboard_write_id: u64,
    /// Exact in-lock clipboard sequence number belonging to this window's active Cut payload.
    pub cut_clipboard_seq: Option<u32>,
    /// Sequence number currently being asynchronously reconciled on `ShellWorker`.
    pub pending_clear_clipboard_seq: Option<u32>,
    /// Sequence number of this window's own active Cut payload awaiting `Trimmed` reconciliation
    /// so an intermediate `render()` snapshot cannot drop `cut_paths` before the callback arrives.
    pub pending_reconcile_owned_cut: Option<u32>,
}

impl TransferUiState {
    #[must_use]
    pub fn spawn() -> Self {
        let clipboard_seq = rs_explorer_shell::clipboard_sequence_number();
        let clipboard_has_files = rs_explorer_shell::clipboard_has_files();
        Self {
            manager: TransferManager::spawn(),
            active: None,
            collapsed: false,
            apply_all: false,
            window_hwnd: 0,
            pending_cut_clipboard: HashMap::new(),
            clipboard_seq,
            clipboard_has_files,
            pending_clipboard_writes: 0,
            latest_clipboard_write_id: 0,
            cut_clipboard_seq: None,
            pending_clear_clipboard_seq: None,
            pending_reconcile_owned_cut: None,
        }
    }
}

impl Drop for TransferUiState {
    fn drop(&mut self) {
        for (_, seq) in self.pending_cut_clipboard.drain() {
            rs_explorer_shell::release_cut_clipboard_seq(seq);
        }
    }
}

/// Non-blocking bottom-right Windows 11 Fluent file transfer progress card with live MB/s speed
/// sparkline curve, cooperative Pause/Resume, Cancel, and inline conflict resolution.
pub fn render_transfer_panel(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Option<gpui::AnyElement> {
    let prog = app.transfer.active.as_ref()?;
    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let job_id = prog.job_id;
    let paused = prog.paused;
    let collapsed = app.transfer.collapsed && prog.conflict.is_none();

    let title_verb = if paused {
        s.xfer_paused
    } else {
        match prog.kind {
            TransferKind::Copy => s.xfer_copying,
            TransferKind::Move => s.xfer_moving,
        }
    };
    let ratio = if prog.total_bytes > 0 {
        (prog.transferred_bytes as f64 / prog.total_bytes as f64).clamp(0.0, 1.0) as f32
    } else if prog.total_items > 0 {
        (prog.completed_items as f64 / prog.total_items as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let pct = (ratio * 100.0).round() as u32;
    let speed_text = if prog.bytes_per_sec > 0 {
        format!("{}/s", format_size(prog.bytes_per_sec))
    } else {
        "—".to_string()
    };
    let items_summary = format!(
        "{title_verb} ({}/{}) · {pct}%",
        prog.completed_items.min(prog.total_items),
        prog.total_items.max(1)
    );
    let bytes_summary = format!(
        "{} / {} · {speed_text}",
        format_size(prog.transferred_bytes),
        format_size(prog.total_bytes)
    );

    let mut card = div()
        .id("transfer-progress-panel")
        .absolute()
        .right(px(16.0))
        .bottom(px(38.0))
        .w(px(372.0))
        .rounded(px(8.0))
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
                .h(px(36.0))
                .px_3()
                .bg(theme.commandbar_bg)
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .child(
                            div()
                                .font_family(icon_font.clone())
                                .text_size(px(12.0))
                                .text_color(theme.accent)
                                .child(match prog.kind {
                                    TransferKind::Copy => fluent_icons::COPY,
                                    TransferKind::Move => fluent_icons::CUT,
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(items_summary),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(panel_icon_btn(
                            "xfer-toggle-collapse",
                            if collapsed {
                                fluent_icons::CHEVRON_UP
                            } else {
                                fluent_icons::CHEVRON_DOWN
                            },
                            &icon_font,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.transfer.collapsed = !this.transfer.collapsed;
                                cx.notify();
                            }),
                        ))
                        .child(panel_text_btn(
                            "xfer-pause-resume",
                            if paused { s.xfer_resume } else { s.xfer_pause },
                            false,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                let next = !paused;
                                this.transfer.manager.set_paused(job_id, next);
                                if let Some(ref mut cur) = this.transfer.active
                                    && cur.job_id == job_id
                                {
                                    cur.paused = next;
                                }
                                cx.notify();
                            }),
                        ))
                        .child(panel_icon_btn(
                            "xfer-cancel-btn",
                            fluent_icons::CLOSE,
                            &icon_font,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                this.transfer.manager.cancel(job_id);
                                cx.notify();
                            }),
                        )),
                ),
        );

    if !collapsed {
        let max_sample = prog.speed_samples.iter().copied().max().unwrap_or(1).max(1);
        let samples = prog.speed_samples.clone();
        let current_item = prog.current_item.clone();

        card = card.child(
            div()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .child(current_item),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(theme.content_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(px((346.0 * ratio).clamp(0.0, 346.0)))
                                .bg(theme.accent),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(bytes_summary),
                )
                .when(!samples.is_empty(), |el| {
                    el.child(
                        div()
                            .w_full()
                            .h(px(26.0))
                            .px_1()
                            .py_0p5()
                            .rounded(px(4.0))
                            .bg(theme.content_bg)
                            .border_1()
                            .border_color(theme.border_subtle)
                            .flex()
                            .items_end()
                            .gap(px(2.0))
                            .children(samples.into_iter().map(|bps| {
                                let h = ((bps as f64 / max_sample as f64) * 20.0).clamp(2.0, 20.0)
                                    as f32;
                                div().flex_1().h(px(h)).rounded_t(px(1.5)).bg(theme.accent)
                            })),
                    )
                }),
        );
    }

    if let Some(ref conflict) = prog.conflict {
        let name = conflict.destination.file_name().map_or_else(
            || conflict.destination.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let src_info = format!(
            "{} · {}",
            format_size(conflict.src_size),
            format_timestamp(conflict.src_modified)
        );
        let dst_info = format!(
            "{} · {}",
            format_size(conflict.dst_size),
            format_timestamp(conflict.dst_modified)
        );
        let apply_all = app.transfer.apply_all;

        card = card.child(
            div()
                .p_3()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.content_bg)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(s.xfer_conflict_title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.accent)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(format!("{src_info}  →  {dst_info}")),
                )
                .child(
                    div()
                        .id("xfer-apply-all-row")
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.transfer.apply_all = !this.transfer.apply_all;
                            cx.notify();
                        }))
                        .child(win11_checkbox_box(apply_all, false, theme))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_secondary)
                                .child(s.xfer_apply_all),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(panel_text_btn(
                            "xfer-conflict-replace",
                            s.xfer_replace,
                            true,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                resolve_ui_conflict(this, job_id, ConflictAction::Replace, cx);
                            }),
                        ))
                        .child(panel_text_btn(
                            "xfer-conflict-keep",
                            s.xfer_keep_both,
                            false,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                resolve_ui_conflict(this, job_id, ConflictAction::KeepBoth, cx);
                            }),
                        ))
                        .child(panel_text_btn(
                            "xfer-conflict-skip",
                            s.xfer_skip,
                            false,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                resolve_ui_conflict(this, job_id, ConflictAction::Skip, cx);
                            }),
                        )),
                ),
        );
    }

    Some(card.into_any_element())
}

fn resolve_ui_conflict(
    app: &mut ExplorerApp,
    job_id: u64,
    action: ConflictAction,
    cx: &mut Context<ExplorerApp>,
) {
    let apply_to_all = app.transfer.apply_all;
    app.transfer.apply_all = false;
    if let Some(ref mut cur) = app.transfer.active
        && cur.job_id == job_id
    {
        cur.conflict = None;
    }
    app.transfer.manager.resolve_conflict(
        job_id,
        ConflictDecision {
            action,
            apply_to_all,
        },
    );
    cx.notify();
}

fn panel_icon_btn(
    id: &'static str,
    glyph: &'static str,
    icon_font: &str,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .font_family(icon_font.to_string())
        .text_size(px(10.0))
        .text_color(theme.text_secondary)
        .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
        .on_click(on_click)
        .child(glyph)
}

fn panel_text_btn(
    id: &'static str,
    label: &'static str,
    primary: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(24.0))
        .px_2()
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(11.0))
        .bg(if primary {
            theme.accent
        } else {
            theme.surface_bg
        })
        .border_1()
        .border_color(if primary { theme.accent } else { theme.border })
        .text_color(if primary {
            gpui::rgba(0xFFFF_FFFF).into()
        } else {
            theme.text_primary
        })
        .hover(|st| {
            if primary {
                st.opacity(0.9)
            } else {
                st.bg(theme.row_hover_bg)
            }
        })
        .on_click(on_click)
        .child(label)
}
