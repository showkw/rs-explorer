mod about;
mod appearance;
mod general_files;
mod search_data;
mod shortcuts;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Active section in the Argus-style independent Settings & About page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Appearance,
    General,
    Files,
    Search,
    Shortcuts,
    Data,
    About,
}

/// Full-canvas Argus-style Settings & About dual-pane view (`left nav rail` + `right Fluent cards`).
pub fn render_settings_view(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    _window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let active = app.settings_section;
    let query = app.settings_search_query.trim().to_ascii_lowercase();
    let filtering = !query.is_empty() && active != SettingsSection::About;

    let nav_items: &[(SettingsSection, &'static str, &'static str)] = &[
        (
            SettingsSection::Appearance,
            fluent_icons::GLOBE,
            s.set_nav_appearance,
        ),
        (
            SettingsSection::General,
            fluent_icons::HOME,
            s.set_nav_general,
        ),
        (
            SettingsSection::Files,
            fluent_icons::VIEW_LIST,
            s.set_nav_files,
        ),
        (
            SettingsSection::Search,
            fluent_icons::SEARCH,
            s.set_nav_search,
        ),
        (
            SettingsSection::Shortcuts,
            fluent_icons::KEYBOARD,
            s.set_nav_shortcuts,
        ),
        (
            SettingsSection::Data,
            fluent_icons::DATABASE,
            s.set_nav_data,
        ),
    ];

    let content_body: Vec<AnyElement> = if filtering {
        let mut all = Vec::new();
        all.extend(appearance::render_cards(app, theme, &query, cx));
        all.extend(general_files::render_general_cards(app, theme, &query, cx));
        all.extend(general_files::render_files_cards(app, theme, &query, cx));
        all.extend(search_data::render_search_cards(app, theme, &query, cx));
        all.extend(search_data::render_data_cards(app, theme, &query, cx));
        if all.is_empty() {
            all.push(
                div()
                    .py_8()
                    .text_sm()
                    .text_color(theme.text_muted)
                    .child(s.no_matching_items)
                    .into_any_element(),
            );
        }
        all
    } else {
        match active {
            SettingsSection::Appearance => {
                let mut v = vec![section_heading(s.set_nav_appearance, theme)];
                v.extend(appearance::render_cards(app, theme, "", cx));
                v
            }
            SettingsSection::General => {
                let mut v = vec![section_heading(s.set_nav_general, theme)];
                v.extend(general_files::render_general_cards(app, theme, "", cx));
                v
            }
            SettingsSection::Files => {
                let mut v = vec![section_heading(s.set_nav_files, theme)];
                v.extend(general_files::render_files_cards(app, theme, "", cx));
                v
            }
            SettingsSection::Search => {
                let mut v = vec![section_heading(s.set_nav_search, theme)];
                v.extend(search_data::render_search_cards(app, theme, "", cx));
                v
            }
            SettingsSection::Shortcuts => {
                let mut v = vec![section_heading(s.set_nav_shortcuts, theme)];
                v.extend(shortcuts::render_shortcuts_cards(theme));
                v
            }
            SettingsSection::Data => {
                let mut v = vec![section_heading(s.set_nav_data, theme)];
                v.extend(search_data::render_data_cards(app, theme, "", cx));
                v
            }
            SettingsSection::About => vec![about::render_about_page(app, theme, cx)],
        }
    };

    div()
        .flex_1()
        .size_full()
        .flex()
        .bg(theme.content_bg)
        .overflow_hidden()
        // Left Argus-style navigation rail with live search filter & bottom About entry
        .child(
            div()
                .w(px(224.0))
                .h_full()
                .flex_none()
                .px_3()
                .py_4()
                .bg(theme.sidebar_bg)
                .border_r_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .h(px(32.0))
                        .mb_2()
                        .px_2p5()
                        .rounded(px(6.0))
                        .bg(theme.input_bg)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .font_family(theme.icon_font.clone())
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child(fluent_icons::SEARCH),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(app.settings_search_input.clone()),
                        ),
                )
                .children(nav_items.iter().enumerate().map(|(ix, &(sec, icon, label))| {
                    nav_rail_row(ix, sec, icon, label, active == sec, theme, cx)
                }))
                .child(div().h(px(1.0)).my_2().bg(theme.border_subtle))
                .child(nav_rail_row(
                    99,
                    SettingsSection::About,
                    fluent_icons::PROPERTIES,
                    s.cmd_about,
                    active == SettingsSection::About,
                    theme,
                    cx,
                )),
        )
        // Right scrollable card container
        .child(
            div()
                .id("settings-scroll-pane")
                .flex_1()
                .h_full()
                .overflow_y_scroll()
                .px_8()
                .py_5()
                .child(
                    div()
                        .w_full()
                        .max_w(px(880.0))
                        .mx_auto()
                        .flex()
                        .flex_col()
                        .gap_2p5()
                        .children(content_body),
                ),
        )
}

fn nav_rail_row(
    idx: usize,
    section: SettingsSection,
    glyph: &'static str,
    label: &'static str,
    selected: bool,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> AnyElement {
    div()
        .id(("set-nav", idx))
        .h(px(34.0))
        .px_2()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap_2p5()
        .cursor_pointer()
        .bg(if selected {
            theme.row_selected_bg
        } else {
            ExplorerTheme::transparent()
        })
        .hover(|st| {
            st.bg(if selected {
                theme.row_selected_hover_bg
            } else {
                theme.row_hover_bg
            })
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.settings_section = section;
            cx.notify();
        }))
        .child(div().w(px(3.0)).h(px(16.0)).rounded_full().bg(if selected {
            theme.accent
        } else {
            ExplorerTheme::transparent()
        }))
        .child(
            div()
                .font_family(theme.icon_font.clone())
                .text_size(px(14.0))
                .text_color(if selected {
                    theme.accent
                } else {
                    theme.text_secondary
                })
                .child(glyph),
        )
        .child(
            div()
                .text_size(px(13.0))
                .text_color(theme.text_primary)
                .child(label),
        )
        .into_any_element()
}

pub(super) fn section_heading(title: &'static str, theme: &ExplorerTheme) -> AnyElement {
    div()
        .mb_1()
        .text_size(px(16.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.text_primary)
        .child(title)
        .into_any_element()
}

pub(super) fn matches_filter(query: &str, title: &str, desc: &str) -> bool {
    query.is_empty()
        || title.to_ascii_lowercase().contains(query)
        || desc.to_ascii_lowercase().contains(query)
}

/// Fluent Windows 11 / Argus setting card with icon, title, subtitle, and right-aligned control.
pub(super) fn setting_card(
    glyph: &'static str,
    title: impl Into<String>,
    desc: impl Into<String>,
    control: AnyElement,
    theme: &ExplorerTheme,
) -> AnyElement {
    let title_str = title.into();
    let desc_str = desc.into();
    div()
        .w_full()
        .px_4()
        .py_3()
        .rounded(px(8.0))
        .bg(theme.surface_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(24.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(theme.icon_font.clone())
                        .text_size(px(16.0))
                        .text_color(theme.text_secondary)
                        .child(glyph),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(theme.text_primary)
                                .child(title_str),
                        )
                        .when(!desc_str.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child(desc_str),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1p5()
                .child(control),
        )
        .into_any_element()
}

/// Reusable segmented option pill matching Argus's `跟随系统 | 浅色 | 深色` buttons.
pub(super) fn seg_pill(
    id: (&'static str, usize),
    label: impl Into<String>,
    active: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(28.0))
        .px_2p5()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_xs()
        .bg(if active {
            theme.row_selected_bg
        } else {
            theme.input_bg
        })
        .border_1()
        .border_color(if active { theme.accent } else { theme.border })
        .text_color(if active {
            theme.accent
        } else {
            theme.text_primary
        })
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

/// Reusable secondary action button inside setting/about cards.
pub(super) fn action_btn(
    id: &'static str,
    label: impl Into<String>,
    primary: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(28.0))
        .px_3()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_xs()
        .bg(if primary {
            theme.accent
        } else {
            theme.input_bg
        })
        .border_1()
        .border_color(if primary { theme.accent } else { theme.border })
        .text_color(if primary {
            gpui::white()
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
        .child(label.into())
        .into_any_element()
}

/// Compact Win11 toggle pill (`开启` / `关闭`).
pub(super) fn toggle_btn(
    id: &'static str,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let s = current_strings();
    div()
        .id(id)
        .h(px(26.0))
        .px_2p5()
        .rounded(px(13.0))
        .flex()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .text_xs()
        .bg(if enabled {
            theme.accent
        } else {
            theme.input_bg
        })
        .border_1()
        .border_color(if enabled { theme.accent } else { theme.border })
        .text_color(if enabled {
            gpui::white()
        } else {
            theme.text_secondary
        })
        .hover(|st| {
            if enabled {
                st.opacity(0.9)
            } else {
                st.bg(theme.row_hover_bg)
            }
        })
        .on_click(on_click)
        .child(div().w(px(10.0)).h(px(10.0)).rounded_full().bg(if enabled {
            gpui::white()
        } else {
            theme.text_muted
        }))
        .child(if enabled { s.set_on } else { s.set_off })
        .into_any_element()
}
