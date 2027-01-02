//! Pure GPUI rendering for the non-intrusive bottom OTA / GitHub Star bar and About OTA status
//! panel (zero `unsafe`, never modal, never steals keyboard focus).

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use rs_explorer_core::entry::format_size;
use rs_explorer_core::i18n::current_strings;

use crate::actions::ota_ops::{UpdateUiState, can_download_in_app};
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

fn format_download_progress(downloaded: u64, total: Option<u64>) -> String {
    match total.filter(|&t| t > 0) {
        Some(t) => {
            let pct = ((downloaded.saturating_mul(100)) / t).min(100);
            format!("{} / {} ({pct}%)", format_size(downloaded), format_size(t))
        }
        None if downloaded > 0 => format_size(downloaded),
        None => String::new(),
    }
}

fn bar_btn(
    id: &'static str,
    label: &'static str,
    primary: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let mut el = div()
        .id(id)
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .text_xs()
        .cursor_pointer()
        .on_click(on_click);
    el = if primary {
        el.bg(theme.accent)
            .text_color(theme.surface_bg)
            .font_weight(gpui::FontWeight::MEDIUM)
    } else {
        el.text_color(theme.text_secondary)
            .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
    };
    el.child(label).into_any_element()
}

fn close_chip(
    id: &'static str,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .font_family(theme.icon_font.clone())
        .text_size(px(10.0))
        .text_color(theme.text_muted)
        .hover(|st| st.bg(theme.row_hover_bg).text_color(theme.text_primary))
        .on_click(on_click)
        .child(fluent_icons::CLOSE)
        .into_any_element()
}

fn bar_shell(icon: &'static str, theme: &ExplorerTheme) -> gpui::Div {
    div()
        .h(px(34.0))
        .w_full()
        .px_3()
        .flex()
        .items_center()
        .gap_2p5()
        .bg(theme.surface_bg)
        .border_t_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .font_family(theme.icon_font.clone())
                .text_size(px(13.0))
                .text_color(theme.accent)
                .child(icon),
        )
}

/// Slim 1-line Fluent notification bar anchored right above the status bar.
///
/// Never modal, never steals focus, and shows at most one banner at a time (OTA takes priority
/// over the Star prompt; Star prompt stays hidden inside Settings).
pub fn render_notification_bar(
    app: &ExplorerApp,
    is_settings: bool,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Option<AnyElement> {
    let s = current_strings();

    if !app.integrations.update_banner_dismissed {
        match &app.integrations.update_state {
            UpdateUiState::Available(info) => {
                let info_dl = info.clone();
                let url = info.html_url.clone();
                let tag_skip = info.tag_name.clone();
                let direct_ota = can_download_in_app(info);
                return Some(
                    bar_shell(fluent_icons::DOWNLOAD, theme)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(format!("{}: {}", s.upd_available, info.tag_name)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .when(direct_ota, |el| {
                                    el.child(bar_btn(
                                        "bar-upd-dl",
                                        s.upd_download,
                                        true,
                                        theme,
                                        cx.listener(move |this, _, _, cx| {
                                            this.start_ota_download(info_dl.clone(), cx);
                                        }),
                                    ))
                                })
                                .child(bar_btn(
                                    "bar-upd-notes",
                                    s.upd_open_release,
                                    !direct_ota,
                                    theme,
                                    cx.listener(move |this, _, window, _| {
                                        this.open_external_url(&url, window);
                                    }),
                                ))
                                .child(bar_btn(
                                    "bar-upd-skip",
                                    s.upd_skip_version,
                                    false,
                                    theme,
                                    cx.listener(move |this, _, _, cx| {
                                        this.skip_available_update(tag_skip.clone(), cx);
                                    }),
                                ))
                                .child(close_chip(
                                    "bar-upd-close",
                                    theme,
                                    cx.listener(|this, _, _, cx| this.dismiss_update_banner(cx)),
                                )),
                        )
                        .into_any_element(),
                );
            }
            UpdateUiState::Downloading {
                release,
                downloaded,
                total,
                ..
            } => {
                let pct = total
                    .filter(|&t| t > 0)
                    .map_or(0.0, |t| ((*downloaded as f32) / (t as f32)).clamp(0.0, 1.0));
                let detail = format_download_progress(*downloaded, *total);
                let label = if detail.is_empty() {
                    format!("{} {}", s.upd_downloading, release.tag_name)
                } else {
                    format!("{} {} · {detail}", s.upd_downloading, release.tag_name)
                };
                return Some(
                    bar_shell(fluent_icons::DOWNLOAD, theme)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(label),
                        )
                        .child(
                            div()
                                .w(px(110.0))
                                .h(px(4.0))
                                .rounded(px(2.0))
                                .bg(theme.border_subtle)
                                .overflow_hidden()
                                .child(div().h_full().w(px(110.0 * pct)).bg(theme.accent)),
                        )
                        .child(bar_btn(
                            "bar-upd-cancel",
                            s.upd_cancel,
                            false,
                            theme,
                            cx.listener(|this, _, _, cx| this.cancel_ota_download(cx)),
                        ))
                        .into_any_element(),
                );
            }
            UpdateUiState::ReadyToInstall { release, .. } => {
                return Some(
                    bar_shell(fluent_icons::CHECK_SOLID, theme)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(format!("{} · {}", release.tag_name, s.upd_ready_install)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(bar_btn(
                                    "bar-upd-install",
                                    s.upd_install_restart,
                                    true,
                                    theme,
                                    cx.listener(|this, _, _, cx| {
                                        this.install_verified_ota_update(cx);
                                    }),
                                ))
                                .child(close_chip(
                                    "bar-upd-ready-close",
                                    theme,
                                    cx.listener(|this, _, _, cx| this.dismiss_update_banner(cx)),
                                )),
                        )
                        .into_any_element(),
                );
            }
            UpdateUiState::Installing { tag_name } => {
                return Some(
                    bar_shell(fluent_icons::REFRESH, theme)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(format!("{} ({tag_name})", s.upd_installing)),
                        )
                        .into_any_element(),
                );
            }
            _ => {}
        }
    }

    if !is_settings
        && !app.integrations.star_banner_dismissed_session
        && app
            .config
            .should_show_star_prompt(app.integrations.interactive_session)
    {
        return Some(
            bar_shell(fluent_icons::STAR_FILL, theme)
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(s.star_prompt_text),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(bar_btn(
                            "bar-star-cta",
                            s.star_prompt_cta,
                            true,
                            theme,
                            cx.listener(|this, _, window, cx| {
                                this.star_repo_clicked(window, cx);
                            }),
                        ))
                        .child(bar_btn(
                            "bar-star-later",
                            s.star_prompt_later,
                            false,
                            theme,
                            cx.listener(|this, _, _, cx| this.snooze_star_prompt(cx)),
                        ))
                        .child(bar_btn(
                            "bar-star-never",
                            s.star_prompt_never,
                            false,
                            theme,
                            cx.listener(|this, _, _, cx| this.dismiss_star_prompt(cx)),
                        ))
                        .child(close_chip(
                            "bar-star-close",
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.dismiss_star_banner_for_session(cx);
                            }),
                        )),
                )
                .into_any_element(),
        );
    }

    None
}

/// Inline OTA status and action row displayed inside the Settings -> About hero card.
pub fn render_about_update_panel(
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
            let info_dl = info.clone();
            let url = info.html_url.clone();
            let tag = info.tag_name.clone();
            let direct_ota = can_download_in_app(info);
            Some(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .child(format!("{}: {tag}", s.upd_available)),
                    )
                    .when(direct_ota, |el| {
                        el.child(bar_btn(
                            "about-ota-dl-btn",
                            s.upd_download,
                            true,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                this.start_ota_download(info_dl.clone(), cx);
                            }),
                        ))
                    })
                    .child(bar_btn(
                        "about-open-release-btn",
                        s.upd_open_release,
                        !direct_ota,
                        theme,
                        cx.listener(move |this, _, window, _| {
                            this.open_external_url(&url, window);
                        }),
                    ))
                    .into_any_element(),
            )
        }
        UpdateUiState::Downloading {
            release,
            downloaded,
            total,
            ..
        } => {
            let detail = format_download_progress(*downloaded, *total);
            Some(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(theme.accent).child(format!(
                        "{} {} {detail}",
                        s.upd_downloading, release.tag_name
                    )))
                    .child(bar_btn(
                        "about-ota-cancel-btn",
                        s.upd_cancel,
                        false,
                        theme,
                        cx.listener(|this, _, _, cx| this.cancel_ota_download(cx)),
                    ))
                    .into_any_element(),
            )
        }
        UpdateUiState::ReadyToInstall { release, .. } => Some(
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
                        .child(format!("{} · {}", release.tag_name, s.upd_ready_install)),
                )
                .child(bar_btn(
                    "about-ota-install-btn",
                    s.upd_install_restart,
                    true,
                    theme,
                    cx.listener(|this, _, _, cx| this.install_verified_ota_update(cx)),
                ))
                .into_any_element(),
        ),
        UpdateUiState::Installing { tag_name } => Some(
            div()
                .mt_1()
                .text_xs()
                .text_color(theme.accent)
                .child(format!("{} ({tag_name})", s.upd_installing))
                .into_any_element(),
        ),
    }
}
