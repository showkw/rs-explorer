use std::sync::Arc;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, prelude::*, px,
};
use rs_explorer_core::config::{RightPaneMode, ViewMode};
use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::sort::{GroupBy, SortColumn, SortDirection};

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
    let grp = app.config.group_by;
    let mut items = vec![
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
            "sort-created",
            fluent_icons::SORT,
            s.col_created.to_string(),
            col == SortColumn::Created,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.set_sort_column(SortColumn::Created, cx);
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
        pop_div(theme).into_any_element(),
        div()
            .px_2p5()
            .py_1()
            .text_size(px(11.0))
            .text_color(theme.text_muted)
            .child(s.cmd_group_by)
            .into_any_element(),
    ];
    let group_opts = [
        ("grp-none", GroupBy::None, s.group_none),
        ("grp-name", GroupBy::Name, s.col_name),
        ("grp-mod", GroupBy::Modified, s.col_modified),
        ("grp-kind", GroupBy::Kind, s.col_type),
        ("grp-size", GroupBy::Size, s.col_size),
    ];
    for (id, mode, lbl) in group_opts {
        items.push(
            pop_row(
                id,
                fluent_icons::VIEW_LIST,
                lbl.to_string(),
                grp == mode,
                icon_font,
                theme,
                cx.listener(move |this, _, _, cx| {
                    this.active_popover = None;
                    this.set_group_by(mode, cx);
                }),
            )
            .into_any_element(),
        );
    }
    items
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
        (
            "vm-xl",
            ViewMode::ExtraLargeIcons,
            fluent_icons::VIEW_GRID_XL,
            s.view_extra_large,
        ),
        (
            "vm-lg",
            ViewMode::LargeIcons,
            fluent_icons::VIEW_GRID_LG,
            s.view_large,
        ),
        (
            "vm-md",
            ViewMode::MediumIcons,
            fluent_icons::VIEW_GRID_MD,
            s.view_medium,
        ),
        (
            "vm-sm",
            ViewMode::SmallIcons,
            fluent_icons::VIEW_GRID_MD,
            s.view_small,
        ),
        (
            "vm-ls",
            ViewMode::List,
            fluent_icons::VIEW_LIST,
            s.view_list,
        ),
        (
            "vm-dt",
            ViewMode::Details,
            fluent_icons::VIEW_LIST,
            s.view_details,
        ),
        (
            "vm-tl",
            ViewMode::Tiles,
            fluent_icons::VIEW_TILES,
            s.view_tiles,
        ),
        (
            "vm-ct",
            ViewMode::Content,
            fluent_icons::VIEW_CONTENT,
            s.view_content,
        ),
    ];
    let mut list: Vec<AnyElement> = modes
        .into_iter()
        .map(|(id, mode, icon, lbl)| {
            pop_row(
                id,
                icon,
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

pub(super) fn build_column_picker_items(
    app: &ExplorerApp,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    vec![
        div()
            .px_2p5()
            .py_1()
            .text_size(px(11.0))
            .text_color(theme.text_muted)
            .child(s.col_choose)
            .into_any_element(),
        pop_row(
            "col-pick-created",
            fluent_icons::SORT,
            s.col_created.to_string(),
            app.config.show_col_created,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_col_created(cx);
            }),
        )
        .into_any_element(),
        pop_row(
            "col-pick-attrs",
            fluent_icons::PROPERTIES,
            s.col_attributes.to_string(),
            app.config.show_col_attributes,
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.active_popover = None;
                this.toggle_col_attributes(cx);
            }),
        )
        .into_any_element(),
    ]
}

pub(super) fn build_skin_items(
    app: &ExplorerApp,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let active_id = app.config.skin_id.clone();
    let mut list: Vec<AnyElement> = app
        .skins
        .iter()
        .enumerate()
        .map(|(ix, sk)| {
            let id = sk.id.clone();
            let checked = sk.id == active_id;
            pop_row_indexed(
                "skin-opt",
                ix,
                fluent_icons::PALETTE,
                sk.display_name().to_string(),
                checked,
                icon_font,
                theme,
                cx.listener(move |this, _, _, cx| {
                    this.active_popover = None;
                    this.set_skin_by_id(id.clone(), cx);
                }),
            )
            .into_any_element()
        })
        .collect();
    list.push(pop_div(theme).into_any_element());
    let dir = app.themes_dir.clone();
    list.push(
        pop_row(
            "skin-open-dir",
            fluent_icons::FOLDER_OPEN,
            s.set_open_dir.to_string(),
            false,
            icon_font,
            theme,
            cx.listener(move |this, _, window, cx| {
                this.active_popover = None;
                this.open_dir_in_new_tab(dir.clone(), window, cx);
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
    pop_row_indexed(
        id,
        label.len(),
        glyph,
        label,
        checked,
        icon_font,
        theme,
        on_click,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pop_row_indexed(
    id: &'static str,
    idx: usize,
    glyph: &'static str,
    label: String,
    checked: bool,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let f2 = icon_font.clone();
    div()
        .id((id, idx))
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

#[allow(clippy::too_many_arguments)]
pub(super) fn pop_row_with_icon(
    id: &'static str,
    idx: usize,
    icon: Option<Arc<RenderImage>>,
    fallback_glyph: &'static str,
    label: String,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id((id, idx))
        .h(px(27.0))
        .px_2()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .hover(|st| st.bg(theme.row_hover_bg))
        .on_click(on_click)
        .child(if let Some(sys_icon) = icon {
            img(sys_icon)
                .w(px(15.0))
                .h(px(15.0))
                .flex_none()
                .into_any_element()
        } else {
            div()
                .w(px(16.0))
                .flex_none()
                .font_family(icon_font.clone())
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(fallback_glyph)
                .into_any_element()
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .child(label),
        )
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
