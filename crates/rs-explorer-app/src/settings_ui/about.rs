use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, Context, Image, ImageFormat, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};
use rs_explorer_core::i18n::{UiLocale, current_strings, system_locale};

use crate::actions::integrations::UpdateUiState;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

use super::{action_btn, setting_card};

const APP_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/rs-explorer.png");

fn app_logo_image() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    Arc::clone(
        LOGO.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, APP_LOGO_PNG.to_vec()))),
    )
}

const REPO_URL: &str = "https://github.com/showkw/rs-explorer";
const CHANGELOG_URL: &str = "https://github.com/showkw/rs-explorer/blob/master/CHANGELOG.md";
const CHANGELOG_ZH_URL: &str =
    "https://github.com/showkw/rs-explorer/blob/master/docs/zh-CN/CHANGELOG.md";
const RELEASES_URL: &str = "https://github.com/showkw/rs-explorer/releases";
const ISSUES_URL: &str = "https://github.com/showkw/rs-explorer/issues";
const DISCUSSIONS_URL: &str = "https://github.com/showkw/rs-explorer/discussions";
const LICENSE_URL: &str = "https://github.com/showkw/rs-explorer/blob/master/LICENSE";
const NOTICES_URL: &str =
    "https://github.com/showkw/rs-explorer/blob/master/THIRD-PARTY-NOTICES.txt";
const THEMING_URL: &str = "https://github.com/showkw/rs-explorer/blob/master/docs/THEMING.md";
const THEMING_ZH_URL: &str =
    "https://github.com/showkw/rs-explorer/blob/master/docs/zh-CN/THEMING.md";
const BUILD_URL: &str = "https://github.com/showkw/rs-explorer/blob/master/docs/BUILD.md";
const BUILD_ZH_URL: &str = "https://github.com/showkw/rs-explorer/blob/master/docs/zh-CN/BUILD.md";
const UPDATES_URL: &str =
    "https://github.com/showkw/rs-explorer/blob/master/docs/guide/settings/updates.md";
const UPDATES_ZH_URL: &str =
    "https://github.com/showkw/rs-explorer/blob/master/docs/zh-CN/guide/settings/updates.md";

fn doc_url(en: &'static str, zh: &'static str) -> &'static str {
    if system_locale() == UiLocale::ZhCn {
        zh
    } else {
        en
    }
}

/// Argus-inspired About page: Hero header card, 2-column Docs & GitHub cards, and Support cards.
pub(super) fn render_about_page(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> AnyElement {
    let s = current_strings();
    let version = env!("CARGO_PKG_VERSION");

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_4()
        // 1. Hero Card
        .child(
            div()
                .w_full()
                .p_5()
                .rounded(px(10.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(
                            div()
                                .w(px(60.0))
                                .h(px(60.0))
                                .rounded(px(12.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .child(
                                    img(app_logo_image())
                                        .w(px(58.0))
                                        .h(px(58.0))
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(20.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme.text_primary)
                                                .child(s.app_display_name),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(theme.row_selected_bg)
                                                .text_xs()
                                                .text_color(theme.accent)
                                                .child(format!("v{version}")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(theme.text_secondary)
                                        .child(s.about_tagline),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_muted)
                                        .child(s.about_copyright),
                                )
                                .when_some(
                                    render_update_status_badge(
                                        &app.integrations.update_state,
                                        theme,
                                        cx,
                                    ),
                                    |el, badge| el.child(badge),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .w(px(148.0))
                        .child(action_btn(
                            "about-changelog-btn",
                            s.about_changelog,
                            false,
                            theme,
                            cx.listener(|this, _, window, _| {
                                this.open_external_url(
                                    doc_url(CHANGELOG_URL, CHANGELOG_ZH_URL),
                                    window,
                                );
                            }),
                        ))
                        .child(action_btn(
                            "about-updates-btn",
                            if matches!(app.integrations.update_state, UpdateUiState::Checking) {
                                s.upd_checking
                            } else {
                                s.about_check_updates
                            },
                            false,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.check_github_updates_async(cx);
                            }),
                        ))
                        .child(action_btn(
                            "about-win-opts-btn",
                            s.cmd_win_folder_options,
                            false,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.open_windows_folder_options(cx);
                            }),
                        )),
                ),
        )
        // 2. Two-column Docs & GitHub Repo cards
        .child(
            div()
                .w_full()
                .flex()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .p_4()
                        .rounded(px(10.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(
                                    div()
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded(px(8.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .overflow_hidden()
                                        .child(
                                            img(app_logo_image())
                                                .w(px(30.0))
                                                .h(px(30.0))
                                                .object_fit(ObjectFit::Contain),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme.text_primary)
                                                .child(s.about_docs_title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child("github.com/showkw/rs-explorer"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(link_chip(
                                    "lnk-build",
                                    s.about_link_build,
                                    doc_url(BUILD_URL, BUILD_ZH_URL),
                                    theme,
                                    cx,
                                ))
                                .child(link_chip(
                                    "lnk-theme",
                                    s.about_link_theming,
                                    doc_url(THEMING_URL, THEMING_ZH_URL),
                                    theme,
                                    cx,
                                ))
                                .child(link_chip(
                                    "lnk-upd",
                                    s.about_check_updates,
                                    doc_url(UPDATES_URL, UPDATES_ZH_URL),
                                    theme,
                                    cx,
                                )),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .p_4()
                        .rounded(px(10.0))
                        .bg(theme.surface_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(
                                    div()
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded(px(8.0))
                                        .bg(theme.row_hover_bg)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_family(theme.icon_font.clone())
                                        .text_size(px(15.0))
                                        .text_color(theme.text_primary)
                                        .child(fluent_icons::GLOBE),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme.text_primary)
                                                .child(s.about_repo_title),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child("showkw/rs-explorer"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(link_chip("lnk-repo", s.about_link_repo, REPO_URL, theme, cx))
                                .child(link_chip("lnk-issues", s.about_issues, ISSUES_URL, theme, cx))
                                .child(link_chip(
                                    "lnk-disc",
                                    s.about_discussions,
                                    DISCUSSIONS_URL,
                                    theme,
                                    cx,
                                ))
                                .child(link_chip("lnk-rel", s.about_releases, RELEASES_URL, theme, cx)),
                        ),
                ),
        )
        // 3. Project & Support cards
        .child(
            div()
                .mt_1()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .child(s.about_section_support),
        )
        .child(setting_card(
            fluent_icons::DOCUMENT,
            s.about_diag_title,
            s.about_diag_desc,
            action_btn(
                "about-copy-diag",
                s.about_copy_diag,
                false,
                theme,
                cx.listener(|this, _, _, cx| this.copy_diagnostics(cx)),
            ),
            theme,
        ))
        .child(setting_card(
            fluent_icons::SEARCH,
            s.about_engine_title,
            format!(
                "{} · {}",
                s.about_engine_desc,
                s.indexed_count(app.indexed_entries_count)
            ),
            action_btn(
                "about-goto-search",
                s.set_nav_search,
                false,
                theme,
                cx.listener(|this, _, _, cx| {
                    this.settings_section = super::SettingsSection::Search;
                    cx.notify();
                }),
            ),
            theme,
        ))
        .child(setting_card(
            fluent_icons::BOOK,
            s.about_notices_title,
            s.about_notices_desc,
            action_btn(
                "about-view-notices",
                s.about_view_notices,
                false,
                theme,
                cx.listener(|this, _, window, _| {
                    this.open_external_url(NOTICES_URL, window);
                }),
            ),
            theme,
        ))
        .child(setting_card(
            fluent_icons::SHIELD,
            s.about_license_title,
            s.about_license_desc,
            action_btn(
                "about-view-license",
                s.about_view_license,
                false,
                theme,
                cx.listener(|this, _, window, _| {
                    this.open_external_url(LICENSE_URL, window);
                }),
            ),
            theme,
        ))
        .into_any_element()
}

fn render_update_status_badge(
    state: &UpdateUiState,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Option<AnyElement> {
    let s = current_strings();
    match state {
        UpdateUiState::Idle => None,
        UpdateUiState::Checking => Some(
            div()
                .mt_1()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(s.upd_checking)
                .into_any_element(),
        ),
        UpdateUiState::UpToDate { latest } => Some(
            div()
                .mt_1()
                .text_xs()
                .text_color(theme.accent)
                .child(format!("{} ({latest})", s.upd_up_to_date))
                .into_any_element(),
        ),
        UpdateUiState::NoReleases => Some(
            div()
                .mt_1()
                .text_xs()
                .text_color(theme.text_muted)
                .child(s.upd_no_releases)
                .into_any_element(),
        ),
        UpdateUiState::Failed(err) => Some(
            div()
                .mt_1()
                .text_xs()
                .text_color(theme.danger)
                .child(format!("{}: {err}", s.upd_failed))
                .into_any_element(),
        ),
        UpdateUiState::Available(info) => {
            let url = info.html_url.clone();
            let tag = info.tag_name.clone();
            Some(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .child(format!("{}: {tag}", s.upd_available)),
                    )
                    .child(
                        div()
                            .id("about-open-release-btn")
                            .px_2()
                            .py_0p5()
                            .rounded(px(4.0))
                            .bg(theme.accent)
                            .text_xs()
                            .text_color(theme.surface_bg)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, _| {
                                this.open_external_url(&url, window);
                            }))
                            .child(s.upd_open_release),
                    )
                    .into_any_element(),
            )
        }
    }
}

fn link_chip(
    id: &'static str,
    label: &'static str,
    url: &'static str,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> AnyElement {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded(px(4.0))
        .cursor_pointer()
        .text_xs()
        .text_color(theme.accent)
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_click(cx.listener(move |this, _, window, _| {
            this.open_external_url(url, window);
        }))
        .child(label)
        .into_any_element()
}
