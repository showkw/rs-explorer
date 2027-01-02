use std::path::PathBuf;

use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div};
use rs_explorer_core::i18n::current_strings;

use super::view_sort::pop_row_indexed;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Build sibling/child directory dropdown items for breadcrumb `>` chevron clicks.
pub(super) fn build_breadcrumb_menu_items(
    parent: &Option<PathBuf>,
    app: &ExplorerApp,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    match parent {
        None => app
            .drives
            .iter()
            .enumerate()
            .map(|(ix, d)| {
                let root = d.root_path.clone();
                pop_row_indexed(
                    "bc-drv",
                    ix,
                    fluent_icons::HARD_DRIVE,
                    d.display_name(),
                    false,
                    icon_font,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.active_popover = None;
                        this.navigate_active_tab(root.clone(), window, cx);
                    }),
                )
                .into_any_element()
            })
            .collect(),
        Some(dir) => match app.tree_children_cache.get(dir) {
            Some(children) if !children.is_empty() => children
                .iter()
                .take(32)
                .enumerate()
                .map(|(ix, (name, child_path))| {
                    let target = child_path.clone();
                    pop_row_indexed(
                        "bc-dir",
                        ix,
                        fluent_icons::FOLDER,
                        name.clone(),
                        false,
                        icon_font,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.active_popover = None;
                            this.navigate_active_tab(target.clone(), window, cx);
                        }),
                    )
                    .into_any_element()
                })
                .collect(),
            Some(_) => vec![
                div()
                    .px_3()
                    .py_1p5()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.empty_folder)
                    .into_any_element(),
            ],
            None => vec![
                div()
                    .px_3()
                    .py_1p5()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(s.loading_folder)
                    .into_any_element(),
            ],
        },
    }
}
