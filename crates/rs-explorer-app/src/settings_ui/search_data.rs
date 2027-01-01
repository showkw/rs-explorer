use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::search::{SearchScope, preferred_index_dir};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

use super::{action_btn, matches_filter, seg_pill, setting_card, toggle_btn};

pub(super) fn render_search_cards(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    query: &str,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let mut cards = Vec::new();

    if matches_filter(query, s.set_search_scope_title, "") {
        let cur = app.search_scope;
        let scopes = [
            (SearchScope::CurrentDir, s.search_scope_dir),
            (SearchScope::CurrentDrive, s.search_scope_drive),
            (SearchScope::AllDrives, s.search_scope_all),
        ];
        cards.push(setting_card(
            fluent_icons::SEARCH,
            s.set_search_scope_title,
            s.search_syntax_hint,
            div()
                .flex()
                .items_center()
                .gap_1()
                .children(scopes.into_iter().enumerate().map(|(ix, (sc, lbl))| {
                    seg_pill(
                        ("set-scope", ix),
                        lbl,
                        cur == sc,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.search_scope = sc;
                            cx.notify();
                        }),
                    )
                }))
                .into_any_element(),
            theme,
        ));
    }

    if matches_filter(query, s.set_search_fuzzy_title, "") {
        let fuzzy = app.search_options.fuzzy;
        cards.push(setting_card(
            fluent_icons::FILTER,
            s.set_search_fuzzy_title,
            s.about_engine_desc,
            toggle_btn(
                "set-fuzzy-toggle",
                fuzzy,
                theme,
                cx.listener(move |this, _, _, cx| {
                    this.search_options.fuzzy = !fuzzy;
                    cx.notify();
                }),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_index_dir_title, s.set_index_dir_desc) {
        let idx_dir = preferred_index_dir();
        let path_text = idx_dir
            .as_ref()
            .map_or_else(|| "-".to_string(), |p| p.display().to_string());
        let desc = format!(
            "{}  ({} · {} items)",
            s.set_index_dir_desc, path_text, app.indexed_entries_count
        );
        let open_dir = idx_dir;
        cards.push(setting_card(
            fluent_icons::DATABASE,
            s.set_index_dir_title,
            desc,
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(action_btn(
                    "set-open-idx-dir",
                    s.set_open_dir,
                    false,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        if let Some(dir) = open_dir.clone() {
                            this.open_dir_in_new_tab(dir, window, cx);
                        }
                    }),
                ))
                .child(action_btn(
                    "set-rebuild-idx",
                    if app.indexing_in_progress {
                        s.search_indexing
                    } else {
                        s.search_rebuild_index
                    },
                    false,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        let letters: Vec<char> = this
                            .drives
                            .iter()
                            .filter(|d| d.drive_kind == rs_explorer_core::entry::DriveKind::Fixed)
                            .filter_map(|d| d.letter.chars().next())
                            .collect();
                        this.indexing_in_progress = true;
                        this.search_engine.rebuild_index_for_drives(letters);
                        cx.notify();
                    }),
                ))
                .into_any_element(),
            theme,
        ));
    }

    cards
}

pub(super) fn render_shortcuts_cards(theme: &ExplorerTheme) -> Vec<AnyElement> {
    let s = current_strings();
    let rows: &[(&str, &str)] = &[
        ("Ctrl + T / Ctrl + W", s.tab_close),
        ("Ctrl + Tab / Ctrl + Shift + Tab", "Next / Previous Tab"),
        ("Alt + ← / Alt + → / Alt + ↑", s.this_pc),
        ("F5 / Ctrl + R", s.ctx_refresh),
        ("Ctrl + L / Alt + D", s.address_placeholder),
        ("Ctrl + F / Ctrl + E", s.search_panel_title),
        ("Ctrl + Shift + F / Ctrl + K", s.search_panel_title),
        ("Ctrl + Enter", s.search_open_location),
        ("Ctrl + ,", s.cmd_settings),
        ("Ctrl + Shift + N", s.cmd_new_folder),
        ("F2", s.ctx_rename),
        ("Ctrl + C / X / V / Z / Y", s.ctx_copy),
        ("Delete / Shift + Delete", s.ctx_delete),
        ("Alt + Enter", s.cmd_properties),
        ("Alt + P / Alt + Shift + P", s.cmd_preview_pane),
        ("Space", s.quick_look_title),
        ("Ctrl + H", s.set_show_hidden_title),
        ("Ctrl + Shift + T", s.ctx_open_terminal),
        ("Ctrl + Wheel", s.cmd_view),
    ];

    vec![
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
            }))
            .into_any_element(),
    ]
}

pub(super) fn render_data_cards(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    query: &str,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let mut cards = Vec::new();

    if matches_filter(query, s.set_config_dir_title, s.set_config_dir_desc) {
        let cfg_dir = app
            .config_path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| app.config_path.clone());
        let desc = format!("{}  ({})", s.set_config_dir_desc, cfg_dir.display());
        cards.push(setting_card(
            fluent_icons::FOLDER_OPEN,
            s.set_config_dir_title,
            desc,
            action_btn(
                "set-open-cfg-dir",
                s.set_open_dir,
                false,
                theme,
                cx.listener(move |this, _, window, cx| {
                    this.open_dir_in_new_tab(cfg_dir.clone(), window, cx);
                }),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_reset_defaults, "") {
        cards.push(setting_card(
            fluent_icons::RESET,
            s.set_reset_defaults,
            s.set_config_dir_desc,
            action_btn(
                "set-restore-defaults",
                s.set_reset_defaults,
                false,
                theme,
                cx.listener(|this, _, window, cx| {
                    this.restore_default_settings(window, cx);
                }),
            ),
            theme,
        ));
    }

    cards
}
