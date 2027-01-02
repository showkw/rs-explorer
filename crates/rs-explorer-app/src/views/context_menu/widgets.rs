use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, prelude::*, px,
};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::ContextMenuTarget;
use crate::views::menu_geom::{EXT_ROW_H, EXT_SEP_H, UiNativeMenuItem};

pub(super) const QUICK_BAR_H: f32 = 38.0;

pub(super) fn render_quick_bar(
    target: &ContextMenuTarget,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement {
    match target {
        ContextMenuTarget::Entries {
            paths,
            in_directory_list,
            ..
        } => {
            let can_cut_copy = !paths.is_empty();
            let can_rename = *in_directory_list && paths.len() == 1;
            let can_delete = *in_directory_list && !paths.is_empty();
            let paths_cut = paths.clone();
            let paths_copy = paths.clone();
            div()
                .h(px(QUICK_BAR_H))
                .w_full()
                .flex_none()
                .px_1p5()
                .flex()
                .items_center()
                .gap_1p5()
                .child(quick_action_btn(
                    "ctx-quick-cut",
                    fluent_icons::CUT,
                    icon_font,
                    can_cut_copy,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.clipboard_write_paths(
                            paths_cut.clone(),
                            rs_explorer_shell::ClipboardMode::Cut,
                            window,
                        );
                    }),
                ))
                .child(quick_action_btn(
                    "ctx-quick-copy",
                    fluent_icons::COPY,
                    icon_font,
                    can_cut_copy,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.clipboard_write_paths(
                            paths_copy.clone(),
                            rs_explorer_shell::ClipboardMode::Copy,
                            window,
                        );
                    }),
                ))
                .when(*in_directory_list, |el| {
                    let rename_target = paths.first().cloned();
                    let delete_targets = paths.clone();
                    el.child(quick_action_btn(
                        "ctx-quick-rename",
                        fluent_icons::RENAME,
                        icon_font,
                        can_rename,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.dismiss_context_menu(cx);
                            if let Some(ref p) = rename_target {
                                this.start_rename_path(p.clone(), window, cx);
                            }
                        }),
                    ))
                    .child(quick_action_btn(
                        "ctx-quick-delete",
                        fluent_icons::DELETE,
                        icon_font,
                        can_delete,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.dismiss_context_menu(cx);
                            this.delete_paths(delete_targets.clone(), false, window);
                        }),
                    ))
                })
                .into_any_element()
        }
        ContextMenuTarget::Drive { root, .. } => {
            let copy_paths = vec![root.clone()];
            div()
                .h(px(QUICK_BAR_H))
                .w_full()
                .flex_none()
                .px_1p5()
                .flex()
                .items_center()
                .gap_1p5()
                .child(quick_action_btn(
                    "ctx-quick-copy-drv",
                    fluent_icons::COPY,
                    icon_font,
                    true,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.clipboard_write_paths(
                            copy_paths.clone(),
                            rs_explorer_shell::ClipboardMode::Copy,
                            window,
                        );
                    }),
                ))
                .into_any_element()
        }
        ContextMenuTarget::ThisPc { .. } => div().into_any_element(),
        ContextMenuTarget::Background { can_paste, .. } if *can_paste => div()
            .h(px(QUICK_BAR_H))
            .w_full()
            .flex_none()
            .px_1p5()
            .flex()
            .items_center()
            .gap_1p5()
            .child(quick_action_btn(
                "ctx-quick-paste",
                fluent_icons::PASTE,
                icon_font,
                true,
                theme,
                cx.listener(|this, _, window, cx| {
                    this.dismiss_context_menu(cx);
                    this.paste_here(window, cx);
                }),
            ))
            .into_any_element(),
        ContextMenuTarget::Background { .. } => div().into_any_element(),
    }
}

fn quick_action_btn(
    id: &'static str,
    glyph: &'static str,
    icon_font: &SharedString,
    enabled: bool,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(36.0))
        .h(px(30.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .font_family(icon_font.clone())
        .text_size(px(14.0))
        .text_color(if enabled {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .opacity(if enabled { 1.0 } else { 0.40 })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(theme.row_hover_bg))
                .on_click(on_click)
        })
        .child(glyph)
}

pub(super) fn menu_row(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    shortcut: &'static str,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    menu_row_with_opt_icon(id, None, glyph, label, shortcut, icon_font, theme, on_click)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn menu_row_with_opt_icon(
    id: &'static str,
    sys_icon: Option<Arc<RenderImage>>,
    fallback_glyph: &'static str,
    label: &'static str,
    shortcut: &'static str,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(EXT_ROW_H))
        .w_full()
        .flex_none()
        .px_2p5()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .cursor_pointer()
        .hover(|s| s.bg(theme.row_hover_bg))
        .on_click(on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .overflow_hidden()
                .child(if let Some(ic) = sys_icon {
                    img(ic)
                        .w(px(16.0))
                        .h(px(16.0))
                        .flex_none()
                        .into_any_element()
                } else {
                    div()
                        .w(px(16.0))
                        .flex_none()
                        .font_family(icon_font.clone())
                        .text_size(px(12.5))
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
                ),
        )
        .when(!shortcut.is_empty(), |el| {
            el.child(div().text_xs().text_color(theme.text_muted).child(shortcut))
        })
}

pub(super) fn menu_divider(theme: &ExplorerTheme) -> impl IntoElement {
    div()
        .h(px(EXT_SEP_H))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
}

pub(super) fn build_background_rows(
    dir: &std::path::Path,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<gpui::AnyElement> {
    let s = rs_explorer_core::i18n::current_strings();
    let (dir_term, dir_prop) = (dir.to_path_buf(), dir.to_path_buf());
    vec![
        menu_row(
            "ctx-bg-new-folder",
            fluent_icons::ADD,
            s.cmd_new_folder,
            "Ctrl+Shift+N",
            icon_font,
            theme,
            cx.listener(|this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.create_new_folder(window, cx);
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-bg-new-txt",
            fluent_icons::DOCUMENT,
            s.cmd_new_text_doc,
            "",
            icon_font,
            theme,
            cx.listener(|this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.create_new_text_file(window, cx);
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-bg-refresh",
            fluent_icons::REFRESH,
            s.ctx_refresh,
            "F5",
            icon_font,
            theme,
            cx.listener(|this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.refresh_active_tab(window, cx);
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-bg-sort",
            fluent_icons::SORT,
            s.cmd_sort,
            "",
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.cycle_sort_column(cx);
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-bg-term",
            fluent_icons::TERMINAL,
            s.ctx_open_terminal,
            "",
            icon_font,
            theme,
            cx.listener(move |this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.shell_worker
                    .send(rs_explorer_shell::ShellRequest::OpenTerminal {
                        dir: dir_term.clone(),
                    });
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-bg-props",
            fluent_icons::PROPERTIES,
            s.ctx_properties,
            "Alt+Enter",
            icon_font,
            theme,
            cx.listener(move |this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.show_properties_for(dir_prop.clone(), window);
            }),
        )
        .into_any_element(),
    ]
}

/// Build up to 3 Layer-1 rows for discovered Windows 11 modern `IExplorerCommand` verbs,
/// deduplicating case-insensitively against classic promoted Shell extensions.
pub(super) fn build_modern_verb_rows(
    verbs: &[rs_explorer_shell::ModernExplorerVerb],
    target: &ContextMenuTarget,
    promoted: &[(usize, &UiNativeMenuItem)],
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> (Vec<gpui::AnyElement>, f32) {
    if verbs.is_empty() {
        return (Vec::new(), 0.0);
    }
    let invoke_paths = match target {
        ContextMenuTarget::Entries { paths, .. } => paths.clone(),
        ContextMenuTarget::Background { dir, .. } => vec![dir.clone()],
        _ => return (Vec::new(), 0.0),
    };
    let mut out = Vec::new();
    let mut added = 0usize;
    for (ix, verb) in verbs.iter().enumerate() {
        if added >= 3 {
            break;
        }
        let dup = promoted
            .iter()
            .any(|(_, item)| item.label.eq_ignore_ascii_case(&verb.title));
        if dup {
            continue;
        }
        let clsid = verb.clsid.clone();
        let paths = invoke_paths.clone();
        let title = verb.title.clone();
        let font = icon_font.clone();
        out.push(
            div()
                .id(("ctx-modern-verb", ix))
                .h(px(EXT_ROW_H))
                .w_full()
                .flex_none()
                .px_2p5()
                .rounded(px(5.0))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|st| st.bg(theme.row_hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.invoke_modern_verb(clsid.clone(), paths.clone(), cx);
                }))
                .child(
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(font)
                        .text_size(px(12.0))
                        .text_color(theme.accent)
                        .child(fluent_icons::OPEN_NEW_TAB),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .into_any_element(),
        );
        added += 1;
    }
    let h = added as f32 * EXT_ROW_H;
    (out, h)
}
