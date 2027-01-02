use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};
use rs_explorer_core::config::ThemePreference;
use rs_explorer_core::i18n::{UiLocale, current_strings, runtime_locale_override};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

use super::{action_btn, matches_filter, seg_pill, setting_card, toggle_btn};

pub(super) fn render_cards(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    query: &str,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let mut cards = Vec::new();

    // 1. Display language (instant hot-switch across all 7 external JSON dictionaries)
    if matches_filter(query, s.set_lang_title, s.set_lang_desc) {
        let cur_over = runtime_locale_override();
        let mut lang_btns = vec![seg_pill(
            ("set-lang", 0),
            s.set_lang_system,
            cur_over.is_none(),
            theme,
            cx.listener(|this, _, window, cx| {
                this.set_ui_language(None, window, cx);
            }),
        )];
        for (ix, loc) in UiLocale::ALL.iter().copied().enumerate() {
            lang_btns.push(seg_pill(
                ("set-lang", ix + 1),
                loc.native_name(),
                cur_over == Some(loc),
                theme,
                cx.listener(move |this, _, window, cx| {
                    this.set_ui_language(Some(loc), window, cx);
                }),
            ));
        }
        cards.push(setting_card(
            fluent_icons::GLOBE,
            s.set_lang_title,
            s.set_lang_desc,
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_1()
                .max_w(px(460.0))
                .children(lang_btns)
                .into_any_element(),
            theme,
        ));
    }

    // 2. Theme preference (System / Light / Dark)
    if matches_filter(query, s.set_theme_title, s.set_theme_desc) {
        let cur = app.config.theme;
        let opts = [
            (ThemePreference::System, s.set_lang_system),
            (ThemePreference::Light, s.theme_light),
            (ThemePreference::Dark, s.theme_dark),
        ];
        cards.push(setting_card(
            fluent_icons::THEME_AUTO,
            s.set_theme_title,
            s.set_theme_desc,
            div()
                .flex()
                .items_center()
                .gap_1()
                .children(opts.into_iter().enumerate().map(|(ix, (pref, lbl))| {
                    seg_pill(
                        ("set-theme", ix),
                        lbl,
                        cur == pref,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.set_theme_preference(pref, cx);
                        }),
                    )
                }))
                .into_any_element(),
            theme,
        ));
    }

    // 3. Replaceable JSON Skin picker + Open themes folder
    if matches_filter(query, s.set_skin_title, s.set_skin_desc) {
        let active_id = app.config.skin_id.clone();
        let themes_dir = app.themes_dir.clone();
        let mut pills: Vec<AnyElement> = app
            .skins
            .iter()
            .enumerate()
            .map(|(ix, sk)| {
                let id = sk.id.clone();
                seg_pill(
                    ("set-skin", ix),
                    sk.display_name().to_string(),
                    sk.id == active_id,
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.set_skin_by_id(id.clone(), cx);
                    }),
                )
            })
            .collect();
        pills.push(action_btn(
            "set-open-themes-dir",
            s.set_open_dir,
            false,
            theme,
            cx.listener(move |this, _, window, cx| {
                this.open_dir_in_new_tab(themes_dir.clone(), window, cx);
            }),
        ));
        cards.push(setting_card(
            fluent_icons::PALETTE,
            s.set_skin_title,
            format!(
                "{} ({}: {})",
                s.set_skin_desc, s.cmd_skin_prefix, theme.skin_name
            ),
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_1()
                .max_w(px(460.0))
                .children(pills)
                .into_any_element(),
            theme,
        ));
    }

    // 4. Compact view density toggle
    if matches_filter(query, s.set_compact_title, "") {
        cards.push(setting_card(
            fluent_icons::VIEW_LIST,
            s.set_compact_title,
            "",
            toggle_btn(
                "set-compact-toggle",
                app.config.compact_mode,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_compact_mode(cx)),
            ),
            theme,
        ));
    }

    cards
}
