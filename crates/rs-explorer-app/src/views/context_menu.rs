use std::path::PathBuf;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels,
    Point, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use rs_explorer_core::i18n::current_strings;

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::extended_menu::{UiNativeMenuItem, render_extended_context_menu};

/// Logical target of the active Windows 11 Fluent context menu popup.
#[derive(Debug, Clone)]
pub enum ContextMenuTarget {
    Entries {
        paths: Vec<PathBuf>,
        primary_path: PathBuf,
        primary_is_dir: bool,
        in_directory_list: bool,
    },
    Background {
        dir: PathBuf,
    },
}

/// Active floating GPUI context menu overlay anchored at window-local coordinates.
#[derive(Clone)]
pub struct ContextMenuState {
    pub session_id: u64,
    pub position: Point<Pixels>,
    pub target: ContextMenuTarget,
    pub show_extended: bool,
    pub native_items: Option<Vec<UiNativeMenuItem>>,
    pub native_error: Option<String>,
    pub hovered_submenu: Option<usize>,
}

/// Render the instant Windows 11 23H2 Fluent context menu overlay. Clicking "Show more options"
/// switches seamlessly to our own GPUI-rendered extended Shell menu (with real icons & submenus).
pub fn render_context_menu(
    state: &ContextMenuState,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    if state.show_extended {
        return render_extended_context_menu(state, theme, window, cx).into_any_element();
    }

    let s = current_strings();
    let icon_font = theme.icon_font.clone();
    let menu_w = 248.0_f32;
    let menu_h = match &state.target {
        ContextMenuTarget::Entries { primary_is_dir, .. } => {
            if *primary_is_dir {
                348.0_f32
            } else {
                260.0_f32
            }
        }
        ContextMenuTarget::Background { .. } => 285.0_f32,
    };

    let vp = window.viewport_size();
    let vp_w: f32 = vp.width.into();
    let vp_h: f32 = vp.height.into();
    let raw_x: f32 = state.position.x.into();
    let raw_y: f32 = state.position.y.into();
    let left = raw_x.min((vp_w - menu_w - 8.0).max(8.0)).max(8.0);
    let top = raw_y.min((vp_h - menu_h - 8.0).max(8.0)).max(8.0);

    // Match native Windows 11: top quick-action strip shows only applicable actions.
    let quick_bar = match &state.target {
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
                .px_1p5()
                .py_1()
                .flex()
                .items_center()
                .gap_1p5()
                .child(quick_action_btn(
                    "ctx-quick-cut",
                    fluent_icons::CUT,
                    &icon_font,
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
                    &icon_font,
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
                        &icon_font,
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
                        &icon_font,
                        can_delete,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.dismiss_context_menu(cx);
                            this.delete_paths(delete_targets.clone(), false, window);
                        }),
                    ))
                })
        }
        ContextMenuTarget::Background { .. } => div()
            .px_1p5()
            .py_1()
            .flex()
            .items_center()
            .gap_1p5()
            .child(quick_action_btn(
                "ctx-quick-paste",
                fluent_icons::PASTE,
                &icon_font,
                true,
                theme,
                cx.listener(|this, _, window, cx| {
                    this.dismiss_context_menu(cx);
                    this.paste_here(window, cx);
                }),
            )),
    };

    let mut menu_box = div()
        .id("fluent-context-menu")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(menu_w))
        .p_1()
        .rounded(px(8.0))
        .bg(theme.surface_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap_0p5()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(quick_bar)
        .child(menu_divider(theme));

    match &state.target {
        ContextMenuTarget::Entries {
            paths,
            primary_path,
            primary_is_dir,
            ..
        } => {
            let primary = primary_path.clone();
            let p_open = primary.clone();
            let is_dir = *primary_is_dir;
            menu_box = menu_box.child(menu_row(
                "ctx-open",
                if is_dir {
                    fluent_icons::FOLDER_OPEN
                } else {
                    fluent_icons::DOCUMENT
                },
                s.ctx_open,
                "Enter",
                &icon_font,
                theme,
                cx.listener(move |this, _, window, cx| {
                    this.dismiss_context_menu(cx);
                    this.open_entry_path(p_open.clone(), is_dir, window, cx);
                }),
            ));

            if is_dir && paths.len() == 1 {
                let p_tab = primary.clone();
                let p_win = primary.clone();
                menu_box = menu_box
                    .child(menu_row(
                        "ctx-open-tab",
                        fluent_icons::OPEN_NEW_TAB,
                        s.ctx_open_new_tab,
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.dismiss_context_menu(cx);
                            this.open_path_in_new_tab(p_tab.clone(), window, cx);
                        }),
                    ))
                    .child(menu_row(
                        "ctx-open-win",
                        fluent_icons::OPEN_NEW_TAB,
                        s.ctx_open_new_window,
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_context_menu(cx);
                            this.open_path_in_new_window(p_win.clone());
                        }),
                    ));
            }

            let p_copy = paths.clone();
            let p_prop = primary.clone();
            menu_box = menu_box
                .child(menu_row(
                    "ctx-copy-path",
                    fluent_icons::LINK_COPY,
                    s.ctx_copy_path,
                    "Ctrl+Shift+C",
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.dismiss_context_menu(cx);
                        this.copy_paths_as_text(&p_copy, cx);
                    }),
                ))
                .child(menu_row(
                    "ctx-props",
                    fluent_icons::PROPERTIES,
                    s.ctx_properties,
                    "Alt+Enter",
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.show_properties_for(p_prop.clone(), window);
                    }),
                ));

            if is_dir && paths.len() == 1 {
                let p_term = primary;
                menu_box = menu_box.child(menu_divider(theme)).child(menu_row(
                    "ctx-term-dir",
                    fluent_icons::TERMINAL,
                    s.ctx_open_terminal,
                    "",
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.dismiss_context_menu(cx);
                        this.shell_worker
                            .send(rs_explorer_shell::ShellRequest::OpenTerminal {
                                dir: p_term.clone(),
                            });
                    }),
                ));
            }
        }
        ContextMenuTarget::Background { dir } => {
            let dir_term = dir.clone();
            let dir_prop = dir.clone();
            menu_box = menu_box
                .child(menu_row(
                    "ctx-bg-new-folder",
                    fluent_icons::ADD,
                    s.cmd_new_folder,
                    "Ctrl+Shift+N",
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.create_new_folder(window, cx);
                    }),
                ))
                .child(menu_row(
                    "ctx-bg-refresh",
                    fluent_icons::REFRESH,
                    s.ctx_refresh,
                    "F5",
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.refresh_active_tab(window, cx);
                    }),
                ))
                .child(menu_row(
                    "ctx-bg-term",
                    fluent_icons::TERMINAL,
                    s.ctx_open_terminal,
                    "",
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, _, cx| {
                        this.dismiss_context_menu(cx);
                        this.shell_worker
                            .send(rs_explorer_shell::ShellRequest::OpenTerminal {
                                dir: dir_term.clone(),
                            });
                    }),
                ))
                .child(menu_row(
                    "ctx-bg-props",
                    fluent_icons::PROPERTIES,
                    s.ctx_properties,
                    "Alt+Enter",
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.dismiss_context_menu(cx);
                        this.show_properties_for(dir_prop.clone(), window);
                    }),
                ));
        }
    }

    menu_box = menu_box.child(menu_divider(theme)).child(menu_row(
        "ctx-show-more",
        fluent_icons::OPEN_NEW_TAB,
        s.ctx_show_more,
        "",
        &icon_font,
        theme,
        cx.listener(|this, _, _, cx| {
            this.show_extended_context_menu(cx);
        }),
    ));

    div()
        .id("context-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.dismiss_context_menu(cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.dismiss_context_menu(cx);
            }),
        )
        .child(menu_box)
        .into_any_element()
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
        .h(px(32.0))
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

fn menu_row(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    shortcut: &'static str,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(30.0))
        .px_3()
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
                .flex()
                .items_center()
                .gap_2p5()
                .child(
                    div()
                        .w(px(16.0))
                        .font_family(icon_font.clone())
                        .text_size(px(12.5))
                        .text_color(theme.text_secondary)
                        .child(glyph),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(label),
                ),
        )
        .when(!shortcut.is_empty(), |el| {
            el.child(div().text_xs().text_color(theme.text_muted).child(shortcut))
        })
}

fn menu_divider(theme: &ExplorerTheme) -> impl IntoElement {
    div().h(px(1.0)).w_full().my_0p5().bg(theme.border_subtle)
}
