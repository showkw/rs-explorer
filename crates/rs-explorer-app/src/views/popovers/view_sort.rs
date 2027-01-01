use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::sort::{SortColumn, SortDirection};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

pub(super) fn build_sort_items(
    app: &ExplorerApp,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let tab = app.workspace.active_tab();
    let (col, dir) = (tab.sort_column, tab.sort_direction);
    vec![
        pop_row(
            "sort-name",
            fluent_icons::SORT,
            s.col_name.to_string(),
            col == SortColumn::Name,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_column(SortColumn::Name, cx);
            }),
        )
        .into_any_element(),
        pop_row(
            "sort-mod",
            fluent_icons::SORT,
            s.col_modified.to_string(),
            col == SortColumn::Modified,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_column(SortColumn::Modified, cx);
            }),
        )
        .into_any_element(),
        pop_row(
            "sort-kind",
            fluent_icons::SORT,
            s.col_type.to_string(),
            col == SortColumn::Kind,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_column(SortColumn::Kind, cx);
            }),
        )
        .into_any_element(),
        pop_row(
            "sort-size",
            fluent_icons::SORT,
            s.col_size.to_string(),
            col == SortColumn::Size,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_column(SortColumn::Size, cx);
            }),
        )
        .into_any_element(),
        pop_div(theme).into_any_element(),
        pop_row(
            "sort-asc",
            fluent_icons::UP,
            s.cmd_sort_asc.to_string(),
            dir == SortDirection::Asc,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_direction(SortDirection::Asc, cx);
            }),
        )
        .into_any_element(),
        pop_row(
            "sort-desc",
            fluent_icons::CHEVRON_DOWN,
            s.cmd_sort_desc.to_string(),
            dir == SortDirection::Desc,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_direction(SortDirection::Desc, cx);
            }),
        )
        .into_any_element(),
    ]
}

pub(super) fn build_view_items(
    app: &ExplorerApp,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let vm = app.config.view_mode;
    let rp = app.config.right_pane;
    let modes = [
        ("vm-xl", ViewMode::ExtraLargeIcons, s.view_extra_large),
        ("vm-lg", ViewMode::LargeIcons, s.view_large),
        ("vm-md", ViewMode::MediumIcons, s.view_medium),
        ("vm-sm", ViewMode::SmallIcons, s.view_small),
        ("vm-ls", ViewMode::List, s.view_list),
        ("vm-dt", ViewMode::Details, s.view_details),
        ("vm-tl", ViewMode::Tiles, s.view_tiles),
        ("vm-ct", ViewMode::Content, s.view_content),
    ];
    let mut list: Vec<AnyElement> = modes
        .into_iter()
        .map(|(id, mode, lbl)| {
            pop_row(
                id,
                fluent_icons::VIEW_LIST,
                lbl.to_string(),
                vm == mode,
                icon_font,
                theme,
                cx.listener(move |this, _, _, cx| {
                    this.active_popover = None;
                    this.set_view_mode(mode, cx);
                }),
            )
            .into_any_element()
        })
        .collect();
    list.push(pop_div(theme).into_any_element());
    list.push(
        pop_row(
            "vw-details",
            fluent_icons::PROPERTIES,
            s.cmd_details_pane.to_string(),
            rp == RightPaneMode::Details,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_details_pane(cx);
            }),
        )
        .into_any_element(),
    );
    list.push(
        pop_row(
            "vw-preview",
            fluent_icons::PREVIEW_PANE,
            s.cmd_preview_pane.to_string(),
            rp == RightPaneMode::Preview,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_preview_pane(cx);
            }),
        )
        .into_any_element(),
    );
    list.push(pop_div(theme).into_any_element());
    list.push(
        pop_row(
            "vw-compact",
            fluent_icons::SORT,
            s.cmd_compact.to_string(),
            app.config.compact_mode,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_compact_mode(cx);
            }),
        )
        .into_any_element(),
    );
    list.push(
        pop_row(
            "vw-checks",
            fluent_icons::CHECKBOX,
            s.cmd_item_checkboxes.to_string(),
            app.config.item_checkboxes,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_item_checkboxes(cx);
            }),
        )
        .into_any_element(),
    );
    list.push(
        pop_row(
            "vw-ext",
            fluent_icons::DOCUMENT,
            s.cmd_show_extensions.to_string(),
            !app.config.hide_file_ext,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_hide_file_ext(cx);
            }),
        )
        .into_any_element(),
    );
    list.push(
        pop_row(
            "vw-hidden",
            fluent_icons::EYE,
            if app.workspace.show_hidden {
                s.cmd_hidden_on.to_string()
            } else {
                s.cmd_hidden_off.to_string()
            },
            app.workspace.show_hidden,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_hidden(cx);
            }),
        )
        .into_any_element(),
    );
    list
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pop_row(
    id: &'static str,
    glyph: &'static str,
    label: String,
    checked: bool,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let f2 = icon_font.clone();
    div()
        .id((id, label.len()))
        .h(px(27.0))
        .px_2()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .cursor_pointer()
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_click(on_click)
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
                        .w(px(16.0))
                        .flex_none()
                        .font_family(icon_font.clone())
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(glyph),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(label),
                ),
        )
        .when(checked, |el| {
            el.child(
                div()
                    .font_family(f2)
                    .text_size(px(10.0))
                    .text_color(theme.accent)
                    .child(fluent_icons::CHECKMARK),
            )
        })
}

pub(super) fn pop_div(theme: &ExplorerTheme) -> impl IntoElement {
    div()
        .h(px(9.0))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
}
