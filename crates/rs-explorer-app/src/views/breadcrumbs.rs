use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use rs_explorer_core::entry::DriveInfo;
use rs_explorer_core::i18n::current_strings;
use rs_explorer_view::{TabLocation, parse_breadcrumbs};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Native Windows 11 breadcrumb path bar (`This PC > Local Disk (C:) > ... >`).
pub fn render_breadcrumbs(
    location: &TabLocation,
    drives: &[DriveInfo],
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let chev = |font: SharedString| {
        div()
            .font_family(font)
            .text_size(px(9.0))
            .text_color(theme.text_muted)
            .px_0p5()
            .child(fluent_icons::CHEVRON_RIGHT)
    };

    match location {
        TabLocation::Home => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::HOME),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.home),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::ThisPc => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::THIS_PC),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.this_pc),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::Network => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::GLOBE),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.network),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::Linux => div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .font_family(icon_font.clone())
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(fluent_icons::TERMINAL),
            )
            .child(chev(icon_font.clone()))
            .child(
                div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(s.linux_wsl),
            )
            .child(chev(icon_font.clone()))
            .into_any_element(),
        TabLocation::Directory(path) => {
            let breadcrumbs = parse_breadcrumbs(path);
            let chev_font = icon_font.clone();
            div()
                .flex()
                .items_center()
                .gap_0p5()
                .overflow_hidden()
                .child(
                    div()
                        .font_family(icon_font.clone())
                        .text_size(px(13.0))
                        .text_color(theme.text_secondary)
                        .px_1()
                        .child(fluent_icons::THIS_PC),
                )
                .child(chev(icon_font.clone()))
                .child(
                    div()
                        .id("crumb-thispc")
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .hover(|st| st.bg(theme.row_hover_bg))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.navigate_location(TabLocation::ThisPc, window, cx);
                        }))
                        .child(s.this_pc),
                )
                .children(breadcrumbs.into_iter().enumerate().map(|(ix, seg)| {
                    let target = seg.path.clone();
                    let label = if ix == 0 {
                        drives
                            .iter()
                            .find(|d| d.root_path == seg.path)
                            .map_or(seg.label, DriveInfo::display_name)
                    } else {
                        seg.label
                    };
                    let cf = chev_font.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap_0p5()
                        .child(
                            div()
                                .font_family(cf)
                                .text_size(px(9.0))
                                .text_color(theme.text_muted)
                                .px_0p5()
                                .child(fluent_icons::CHEVRON_RIGHT),
                        )
                        .child(
                            div()
                                .id(("crumb", ix))
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.navigate_active_tab(target.clone(), window, cx);
                                }))
                                .child(label),
                        )
                }))
                .child(chev(icon_font.clone()))
                .into_any_element()
        }
    }
}
