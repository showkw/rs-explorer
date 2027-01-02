mod special;
mod widgets;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, RenderImage, ScrollHandle, StatefulInteractiveElement, Styled,
    Window, div, img, prelude::*, px,
};
use rs_explorer_core::i18n::current_strings;

use self::special::{build_drive_rows, build_this_pc_rows};
use self::widgets::{
    QUICK_BAR_H, build_background_rows, build_modern_verb_rows, menu_divider, menu_row,
    menu_row_with_opt_icon, render_quick_bar,
};
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::extended_menu::render_extended_context_menu;
use crate::views::menu_geom::{
    EXT_ROW_H, EXT_SEP_H, MENU_PAD, UiNativeMenuItem, compute_menu_geometry,
    compute_submenu_geometry, measure_items_height, render_cascading_submenu,
    select_promoted_layer1_items,
};

/// Logical target of the active Windows 11 Fluent context menu popup.
#[derive(Debug, Clone)]
pub enum ContextMenuTarget {
    Entries {
        paths: Vec<PathBuf>,
        primary_path: PathBuf,
        primary_is_dir: bool,
        primary_pinned: bool,
        primary_favorite: bool,
        in_directory_list: bool,
    },
    Background {
        dir: PathBuf,
    },
    ThisPc {
        expanded: bool,
    },
    Drive {
        root: PathBuf,
        expanded: bool,
        pinned: bool,
        in_sidebar: bool,
    },
}

/// Active floating GPUI context menu overlay anchored at window-local coordinates.
#[derive(Clone)]
pub struct ContextMenuState {
    pub session_id: u64,
    pub position: Point<Pixels>,
    pub target: ContextMenuTarget,
    pub primary_icon: Option<Arc<RenderImage>>,
    pub show_extended: bool,
    pub native_items: Option<Vec<UiNativeMenuItem>>,
    pub native_error: Option<String>,
    pub modern_verbs: Vec<rs_explorer_shell::ModernExplorerVerb>,
    pub hovered_submenu: Option<usize>,
    pub scroll_handle: ScrollHandle,
}

/// Render the instant Windows 11 23H2 Fluent context menu overlay, surfacing real app Shell
/// extensions (with icons & cascading submenus) right on Layer 1 alongside built-in actions.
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
    let session_id = state.session_id;
    let is_background = matches!(state.target, ContextMenuTarget::Background { .. });
    let promoted = state
        .native_items
        .as_deref()
        .map(|items| select_promoted_layer1_items(items, is_background))
        .unwrap_or_default();

    let has_quick_bar = !matches!(state.target, ContextMenuTarget::ThisPc { .. });
    let mut content_h = if has_quick_bar {
        QUICK_BAR_H + EXT_SEP_H
    } else {
        0.0
    };
    let mut rows: Vec<gpui::AnyElement> = Vec::with_capacity(20);
    if has_quick_bar {
        rows.push(render_quick_bar(&state.target, &icon_font, theme, cx).into_any_element());
        rows.push(menu_divider(theme).into_any_element());
    }

    match &state.target {
        ContextMenuTarget::Entries {
            paths,
            primary_path,
            primary_is_dir,
            primary_pinned,
            primary_favorite,
            ..
        } => {
            let primary = primary_path.clone();
            let is_dir = *primary_is_dir;
            let single = paths.len() == 1;
            let ext_lower = primary
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();

            let p_open = primary.clone();
            rows.push(
                menu_row_with_opt_icon(
                    "ctx-open",
                    state.primary_icon.clone(),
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
                )
                .into_any_element(),
            );
            content_h += EXT_ROW_H;

            if is_dir && single {
                let (p_tab, p_win, p_pin, pinned) = (
                    primary.clone(),
                    primary.clone(),
                    primary.clone(),
                    *primary_pinned,
                );
                rows.push(
                    menu_row(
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
                    )
                    .into_any_element(),
                );
                rows.push(
                    menu_row(
                        "ctx-open-win",
                        fluent_icons::OPEN_NEW_TAB,
                        s.ctx_open_new_window,
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_context_menu(cx);
                            this.open_path_in_new_window(p_win.clone(), cx);
                        }),
                    )
                    .into_any_element(),
                );
                rows.push(
                    menu_row(
                        "ctx-pin-qa",
                        fluent_icons::PIN,
                        if pinned {
                            s.ctx_unpin_quick_access
                        } else {
                            s.ctx_pin_quick_access
                        },
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_context_menu(cx);
                            this.toggle_pin_quick_access(p_pin.clone(), pinned, cx);
                        }),
                    )
                    .into_any_element(),
                );
                content_h += EXT_ROW_H * 3.0;
            } else if !is_dir && single {
                let (p_open_with, p_fav, is_fav) =
                    (primary.clone(), primary.clone(), *primary_favorite);
                rows.push(
                    menu_row(
                        "ctx-open-with",
                        fluent_icons::OPEN_NEW_TAB,
                        s.ctx_open_with,
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.dismiss_context_menu(cx);
                            this.open_with_path(p_open_with.clone(), window);
                        }),
                    )
                    .into_any_element(),
                );
                rows.push(
                    menu_row(
                        "ctx-toggle-fav",
                        if is_fav {
                            fluent_icons::STAR_FILL
                        } else {
                            fluent_icons::STAR
                        },
                        if is_fav {
                            s.ctx_remove_favorite
                        } else {
                            s.ctx_add_favorite
                        },
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_context_menu(cx);
                            this.toggle_favorite_path(p_fav.clone(), cx);
                        }),
                    )
                    .into_any_element(),
                );
                content_h += EXT_ROW_H * 2.0;

                if matches!(
                    ext_lower.as_str(),
                    "exe" | "msi" | "bat" | "cmd" | "ps1" | "msc"
                ) {
                    let p_admin = primary.clone();
                    rows.push(
                        menu_row(
                            "ctx-run-admin",
                            fluent_icons::TERMINAL,
                            s.ctx_run_as_admin,
                            "",
                            &icon_font,
                            theme,
                            cx.listener(move |this, _, window, cx| {
                                this.dismiss_context_menu(cx);
                                this.run_as_admin_path(p_admin.clone(), window);
                            }),
                        )
                        .into_any_element(),
                    );
                    content_h += EXT_ROW_H;
                }
            }

            if !is_dir
                && single
                && matches!(
                    ext_lower.as_str(),
                    "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst"
                )
            {
                let p_extract = primary.clone();
                rows.push(
                    menu_row(
                        "ctx-extract-all",
                        fluent_icons::FOLDER_OPEN,
                        s.ctx_extract_all,
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_context_menu(cx);
                            this.extract_archive_path(p_extract.clone());
                        }),
                    )
                    .into_any_element(),
                );
                content_h += EXT_ROW_H;
            } else {
                let p_zip = paths.clone();
                rows.push(
                    menu_row(
                        "ctx-compress-zip",
                        fluent_icons::FOLDER,
                        s.ctx_compress_zip,
                        "",
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.dismiss_context_menu(cx);
                            this.compress_paths_to_zip(p_zip.clone());
                        }),
                    )
                    .into_any_element(),
                );
                content_h += EXT_ROW_H;
            }

            let (p_copy, p_prop) = (paths.clone(), primary);
            rows.push(
                menu_row(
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
                )
                .into_any_element(),
            );
            rows.push(
                menu_row(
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
                )
                .into_any_element(),
            );
            content_h += EXT_ROW_H * 2.0;
        }
        ContextMenuTarget::Background { dir } => {
            rows.extend(build_background_rows(dir, &icon_font, theme, cx));
            content_h += EXT_ROW_H * 6.0;
        }
        ContextMenuTarget::ThisPc { expanded } => {
            let (built, h) = build_this_pc_rows(*expanded, &icon_font, theme, cx);
            rows.extend(built);
            content_h += h;
        }
        ContextMenuTarget::Drive {
            root,
            expanded,
            pinned,
            in_sidebar,
        } => {
            let (built, h) = build_drive_rows(
                root,
                *expanded,
                *pinned,
                *in_sidebar,
                state.primary_icon.clone(),
                &icon_font,
                theme,
                cx,
            );
            rows.extend(built);
            content_h += h;
        }
    }

    // Surface top real Windows / third-party app extensions directly on Layer 1.
    let mut promoted_row_offsets: Vec<(usize, f32)> = Vec::new();
    if !promoted.is_empty() {
        rows.push(menu_divider(theme).into_any_element());
        content_h += EXT_SEP_H;
        for (orig_ix, item) in &promoted {
            let orig_ix = *orig_ix;
            let has_sub = !item.children.is_empty();
            let active_sub = state.hovered_submenu == Some(orig_ix);
            let cmd_id = item.cmd_id;
            let font = icon_font.clone();
            promoted_row_offsets.push((orig_ix, content_h));
            rows.push(
                div()
                    .id(("ctx-promoted", orig_ix))
                    .h(px(EXT_ROW_H))
                    .w_full()
                    .flex_none()
                    .px_2p5()
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .cursor_pointer()
                    .bg(if active_sub {
                        theme.row_hover_bg
                    } else {
                        ExplorerTheme::transparent()
                    })
                    .hover(|st| st.bg(theme.row_hover_bg))
                    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                        this.set_hovered_submenu(has_sub.then_some(orig_ix), cx);
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if has_sub {
                            this.set_hovered_submenu(Some(orig_ix), cx);
                        } else if let Some(id) = cmd_id {
                            this.invoke_native_menu_command(session_id, id, cx);
                        }
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .overflow_hidden()
                            .child(if let Some(ref ic) = item.icon {
                                img(ic.clone())
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .flex_none()
                                    .into_any_element()
                            } else {
                                div().w(px(16.0)).h(px(16.0)).flex_none().into_any_element()
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_primary)
                                    .child(item.label.clone()),
                            ),
                    )
                    .when(has_sub, |el| {
                        el.child(
                            div()
                                .font_family(font)
                                .text_size(px(9.0))
                                .text_color(theme.text_muted)
                                .child(fluent_icons::CHEVRON_RIGHT),
                        )
                    })
                    .into_any_element(),
            );
            content_h += EXT_ROW_H;
        }
    }

    let (modern_rows, modern_h) = build_modern_verb_rows(
        &state.modern_verbs,
        &state.target,
        &promoted,
        &icon_font,
        theme,
        cx,
    );
    if !modern_rows.is_empty() {
        if promoted.is_empty() {
            rows.push(menu_divider(theme).into_any_element());
            content_h += EXT_SEP_H;
        }
        rows.extend(modern_rows);
        content_h += modern_h;
    }

    rows.push(menu_divider(theme).into_any_element());
    rows.push(
        menu_row(
            "ctx-show-more",
            fluent_icons::OPEN_NEW_TAB,
            s.ctx_show_more,
            "",
            &icon_font,
            theme,
            cx.listener(|this, _, _, cx| this.show_extended_context_menu(cx)),
        )
        .into_any_element(),
    );
    content_h += EXT_SEP_H + EXT_ROW_H;

    let menu_w = 264.0_f32;
    let vp = window.viewport_size();
    let (vp_w, vp_h): (f32, f32) = (vp.width.into(), vp.height.into());
    let geom = compute_menu_geometry(
        state.position.x.into(),
        state.position.y.into(),
        menu_w,
        content_h,
        vp_w,
        vp_h,
    );

    let submenu_el = state.hovered_submenu.and_then(|sub_ix| {
        let (_, row_y) = promoted_row_offsets
            .iter()
            .copied()
            .find(|(idx, _)| *idx == sub_ix)?;
        let parent = state.native_items.as_ref()?.get(sub_ix)?;
        if parent.children.is_empty() {
            return None;
        }
        let scroll_y: f32 = state.scroll_handle.offset().y.into();
        let sub_w = 244.0_f32;
        let sub_geom = compute_submenu_geometry(
            geom.left,
            geom.top,
            menu_w,
            geom.box_h,
            row_y,
            scroll_y,
            sub_w,
            measure_items_height(&parent.children),
            vp_w,
            vp_h,
        );
        Some(render_cascading_submenu(
            session_id,
            parent.children.clone(),
            sub_geom,
            sub_w,
            theme,
            cx,
        ))
    });

    div()
        .id("context-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| this.dismiss_context_menu(cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _: &MouseDownEvent, _, cx| this.dismiss_context_menu(cx)),
        )
        .child(
            div()
                .id("fluent-context-menu")
                .absolute()
                .left(px(geom.left))
                .top(px(geom.top))
                .w(px(menu_w))
                .p(px(MENU_PAD))
                .rounded(px(8.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("fluent-context-scroll")
                        .track_scroll(&state.scroll_handle)
                        .h(px(geom.list_h))
                        .w_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows),
                ),
        )
        .when_some(submenu_el, |el, sub| el.child(sub))
        .into_any_element()
}
