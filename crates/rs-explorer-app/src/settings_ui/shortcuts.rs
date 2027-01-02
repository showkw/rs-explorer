use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, prelude::*, px};
use rs_explorer_core::i18n::current_strings;

use crate::theme::ExplorerTheme;

/// Categorized 100% localized Windows 11 File Explorer keyboard shortcut reference.
pub(super) fn render_shortcuts_cards(theme: &ExplorerTheme) -> Vec<AnyElement> {
    let s = current_strings();
    let sections: &[(&str, &[(&str, &str)])] = &[
        (
            s.sc_cat_nav,
            &[
                ("Ctrl + T / Ctrl + W / Ctrl + F4", s.sc_new_close_tab),
                ("Ctrl + Tab / Ctrl + PageUp · PageDown", s.sc_cycle_tabs),
                ("Ctrl + 1..8 / Ctrl + 9", s.sc_jump_tab_num),
                ("Ctrl + N", s.sc_new_window),
                ("Alt + ← / Alt + → / Alt + ↑ / Backspace", s.sc_back_fwd_up),
                ("F5 / Ctrl + R", s.ctx_refresh),
                ("F11", s.sc_fullscreen),
                ("Ctrl + Shift + E", s.sc_expand_tree),
                ("Ctrl + ,", s.cmd_settings),
            ],
        ),
        (
            s.sc_cat_views,
            &[
                ("Ctrl + Shift + 1..8 / Ctrl + Alt + 1..8", s.sc_views_1_8),
                ("Ctrl + Wheel", s.cmd_view),
                ("Ctrl + Numpad+ / Ctrl + =", s.sc_autofit_cols),
                ("Alt + P / Alt + Shift + P", s.cmd_preview_pane),
                ("Space", s.quick_look_title),
                ("Ctrl + H", s.set_show_hidden_title),
            ],
        ),
        (
            s.sc_cat_select,
            &[
                ("↑ ↓ ← → / Shift + ↑ ↓ ← →", s.sc_nav_arrows),
                ("Home / End / PageUp / PageDown", s.sc_nav_home_end_pg),
                ("Ctrl + ↑ ↓ ← → + Ctrl + Space", s.sc_nav_multi),
                ("Ctrl + A", s.cmd_select_all),
            ],
        ),
        (
            s.sc_cat_files,
            &[
                ("Ctrl + Shift + N", s.cmd_new_folder),
                ("F2 / Tab / Shift + Tab", s.ctx_rename),
                ("Ctrl + C / Ctrl + X / Ctrl + V", s.ctx_copy),
                ("Ctrl + Shift + C", s.sc_copy_path),
                ("Ctrl + Z / Ctrl + Y", s.sc_undo_redo),
                ("Delete / Ctrl + D / Shift + Delete", s.ctx_delete),
                ("Alt + Enter / Alt + Double-click", s.sc_alt_dblclick),
                ("Shift + F10 / Menu", s.sc_ctx_menu_key),
                ("Ctrl + Shift + Enter", s.sc_run_admin),
                ("Ctrl + Shift + T", s.ctx_open_terminal),
            ],
        ),
        (
            s.sc_cat_search,
            &[
                ("Ctrl + L / Alt + D / F4", s.sc_focus_address),
                ("Ctrl + F / Ctrl + E / F3", s.sc_focus_search),
                ("Ctrl + Shift + F / Ctrl + K", s.search_panel_title),
                ("Ctrl + Enter", s.search_open_location),
                ("F6 / Shift + F6", s.sc_focus_cycle),
            ],
        ),
    ];

    sections
        .iter()
        .map(|(title, rows)| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .pt_1()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child(*title),
                )
                .child(
                    div()
                        .w_full()
                        .rounded(px(8.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .children(rows.iter().enumerate().map(|(ix, &(keys, desc))| {
                            div()
                                .px_4()
                                .py_2()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .when(ix > 0, |el| {
                                    el.border_t_1().border_color(theme.border_subtle)
                                })
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(theme.text_primary)
                                        .child(desc),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(theme.input_bg)
                                        .border_1()
                                        .border_color(theme.border)
                                        .text_size(px(11.5))
                                        .text_color(theme.text_secondary)
                                        .child(keys),
                                )
                        })),
                )
                .into_any_element()
        })
        .collect()
}
