mod view_sort;

use std::path::PathBuf;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, StatefulInteractiveElement, Styled, Window, div, px,
};
use rs_explorer_core::i18n::current_strings;

use self::view_sort::{
    build_skin_items, build_sort_items, build_view_items, pop_div, pop_row, pop_row_indexed,
    pop_row_with_icon,
};
use crate::explorer_view::ExplorerApp;
use crate::settings_ui::SettingsSection;
use crate::theme::{ExplorerTheme, fluent_icons};

/// Unified GPUI Fluent popover state for Command Bar dropdowns, skin picker, tab & history menus.
#[derive(Debug, Clone)]
pub enum ActivePopover {
    New,
    Sort,
    View,
    Filter,
    Overflow {
        x: f32,
    },
    SkinPicker,
    HistoryBack,
    HistoryForward,
    TabMenu {
        tab_idx: usize,
        position: Point<Pixels>,
    },
    /// Breadcrumb `>` chevron sibling/child directory dropdown (`None` = This PC drives).
    BreadcrumbMenu {
        parent: Option<PathBuf>,
        x: f32,
    },
}

/// Render whichever Windows 11 Fluent command/tab/history popover is currently open.
pub fn render_active_popover(
    popover: &ActivePopover,
    app: &mut ExplorerApp,
    theme: &ExplorerTheme,
    window: &Window,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    let s = current_strings();
    let icon_font = theme.icon_font.clone();

    let (left, top, width, items): (f32, f32, f32, Vec<AnyElement>) = match popover {
        ActivePopover::New => {
            let mut list = vec![
                pop_row(
                    "new-folder",
                    fluent_icons::FOLDER,
                    s.cmd_new_folder_item.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.active_popover = None;
                        this.create_new_folder(window, cx);
                    }),
                )
                .into_any_element(),
                pop_row(
                    "new-shortcut",
                    fluent_icons::OPEN_NEW_TAB,
                    s.cmd_new_shortcut.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.active_popover = None;
                        this.open_new_shortcut_wizard(cx);
                    }),
                )
                .into_any_element(),
                pop_row(
                    "new-bmp",
                    fluent_icons::PICTURES,
                    s.cmd_new_bmp.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.active_popover = None;
                        this.create_new_bmp_file(cx);
                    }),
                )
                .into_any_element(),
                pop_row(
                    "new-txt",
                    fluent_icons::DOCUMENT,
                    s.cmd_new_text_doc.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.active_popover = None;
                        this.create_new_text_file(window, cx);
                    }),
                )
                .into_any_element(),
                pop_row(
                    "new-zip",
                    fluent_icons::FOLDER_OPEN,
                    s.cmd_new_zip.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.active_popover = None;
                        this.create_new_empty_zip(cx);
                    }),
                )
                .into_any_element(),
            ];
            let shell_new = app.shell_new_entries.clone();
            if !shell_new.is_empty() {
                list.push(pop_div(theme).into_any_element());
                for (ix, entry) in shell_new.into_iter().enumerate() {
                    let icon = app.icon_cache.entry_icon(&entry.ext, false);
                    let label = entry.label.clone();
                    list.push(
                        pop_row_with_icon(
                            "new-sn",
                            ix,
                            icon,
                            fluent_icons::DOCUMENT,
                            label,
                            &icon_font,
                            theme,
                            cx.listener(move |this, _, _, cx| {
                                this.active_popover = None;
                                this.create_shell_new_entry(entry.clone(), cx);
                            }),
                        )
                        .into_any_element(),
                    );
                }
            }
            (12.0, 124.0, 244.0, list)
        }
        ActivePopover::Sort => (
            286.0,
            124.0,
            200.0,
            build_sort_items(app, &icon_font, theme, cx),
        ),
        ActivePopover::View => (
            356.0,
            124.0,
            224.0,
            build_view_items(app, &icon_font, theme, cx),
        ),
        ActivePopover::Filter => {
            let presets = [
                ("flt-all", "", s.filter_all.to_string()),
                ("flt-word", "kind:word", "Word".to_string()),
                ("flt-excel", "kind:excel", "Excel".to_string()),
                ("flt-ppt", "kind:ppt", "PowerPoint".to_string()),
                ("flt-img", "kind:image", s.filter_images.to_string()),
                ("flt-vid", "kind:video", s.filter_videos.to_string()),
                ("flt-pdf", "kind:pdf", "PDF".to_string()),
            ];
            let active_q = app.workspace.active_tab().filter_query.trim().to_string();
            let list = presets
                .into_iter()
                .map(|(id, q, label)| {
                    let is_active = if q.is_empty() {
                        active_q.is_empty()
                    } else {
                        active_q.eq_ignore_ascii_case(q)
                    };
                    pop_row(
                        id,
                        fluent_icons::FILTER,
                        label,
                        is_active,
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.active_popover = None;
                            this.apply_quick_filter(q, cx);
                        }),
                    )
                    .into_any_element()
                })
                .collect();
            (470.0, 124.0, 206.0, list)
        }
        ActivePopover::Overflow { x } => {
            let is_dir_view = !app.workspace.active_tab().is_virtual();
            let cur_dir = app.workspace.active_tab().current_path.clone();
            let mut list: Vec<AnyElement> = Vec::new();
            if is_dir_view {
                list.push(
                    pop_row(
                        "ov-undo",
                        fluent_icons::BACK,
                        s.cmd_undo.to_string(),
                        false,
                        &icon_font,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.active_popover = None;
                            this.undo_last_action(cx);
                        }),
                    )
                    .into_any_element(),
                );
                let pin_dir = cur_dir;
                let pinned = app.is_pinned_quick_access(&pin_dir);
                list.push(
                    pop_row(
                        "ov-pin",
                        fluent_icons::PIN,
                        if pinned {
                            s.ctx_unpin_quick_access.to_string()
                        } else {
                            s.ctx_pin_quick_access.to_string()
                        },
                        false,
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.active_popover = None;
                            this.toggle_pin_quick_access(pin_dir.clone(), pinned, cx);
                        }),
                    )
                    .into_any_element(),
                );
                list.push(pop_div(theme).into_any_element());
                list.push(
                    pop_row(
                        "ov-sel-all",
                        fluent_icons::CHECKBOX_CHECKED,
                        s.cmd_select_all.to_string(),
                        false,
                        &icon_font,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.active_popover = None;
                            this.workspace.active_tab_mut().select_all();
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                );
                list.push(
                    pop_row(
                        "ov-sel-none",
                        fluent_icons::CHECKBOX,
                        s.cmd_select_none.to_string(),
                        false,
                        &icon_font,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.active_popover = None;
                            this.workspace.active_tab_mut().clear_selection();
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                );
                list.push(
                    pop_row(
                        "ov-sel-inv",
                        fluent_icons::SORT,
                        s.cmd_invert_selection.to_string(),
                        false,
                        &icon_font,
                        theme,
                        cx.listener(|this, _, _, cx| {
                            this.active_popover = None;
                            this.workspace.active_tab_mut().invert_selection();
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                );
                list.push(pop_div(theme).into_any_element());
            }
            list.push(
                pop_row(
                    "ov-props",
                    fluent_icons::PROPERTIES,
                    s.cmd_properties.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.active_popover = None;
                        this.show_properties(window, cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
            list.push(
                pop_row(
                    "ov-term",
                    fluent_icons::TERMINAL,
                    s.ctx_open_terminal.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.active_popover = None;
                        let dir = this.workspace.active_tab().current_path.clone();
                        this.shell_worker
                            .send(rs_explorer_shell::ShellRequest::OpenTerminal { dir });
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
            list.push(pop_div(theme).into_any_element());
            list.push(
                pop_row(
                    "ov-win-opts",
                    fluent_icons::SETTINGS,
                    s.cmd_win_folder_options.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.open_windows_folder_options(cx);
                    }),
                )
                .into_any_element(),
            );
            list.push(
                pop_row(
                    "ov-about",
                    fluent_icons::PROPERTIES,
                    format!("{} rs-explorer", s.cmd_about),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.active_popover = None;
                        this.open_settings_section(SettingsSection::About, window, cx);
                    }),
                )
                .into_any_element(),
            );
            let vp_w: f32 = window.viewport_size().width.into();
            (
                x.clamp(220.0, (vp_w - 252.0).max(220.0)),
                124.0,
                240.0,
                list,
            )
        }
        ActivePopover::SkinPicker => {
            let vp_w: f32 = window.viewport_size().width.into();
            (
                (vp_w - 372.0).max(16.0),
                40.0,
                224.0,
                build_skin_items(app, &icon_font, theme, cx),
            )
        }
        ActivePopover::HistoryBack | ActivePopover::HistoryForward => {
            let is_back = matches!(popover, ActivePopover::HistoryBack);
            let tab = app.workspace.active_tab();
            let stack = if is_back {
                &tab.back_stack
            } else {
                &tab.forward_stack
            };
            let list: Vec<AnyElement> = stack
                .iter()
                .rev()
                .take(12)
                .enumerate()
                .map(|(rev_ix, loc)| {
                    let steps = rev_ix + 1;
                    let title = app.display_title_for_location(loc);
                    pop_row(
                        if is_back { "hb" } else { "hf" },
                        if is_back {
                            fluent_icons::BACK
                        } else {
                            fluent_icons::FORWARD
                        },
                        title,
                        false,
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.active_popover = None;
                            if is_back {
                                this.jump_history_back(steps, window, cx);
                            } else {
                                this.jump_history_forward(steps, window, cx);
                            }
                        }),
                    )
                    .into_any_element()
                })
                .collect();
            (if is_back { 10.0 } else { 44.0 }, 80.0, 230.0, list)
        }
        ActivePopover::TabMenu { tab_idx, position } => {
            let idx = *tab_idx;
            let tab_count = app.workspace.tabs().len();
            let (px_x, px_y): (f32, f32) = (position.x.into(), position.y.into());
            let mut list = vec![
                pop_row(
                    "tm-dup",
                    fluent_icons::OPEN_NEW_TAB,
                    s.tab_duplicate.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.active_popover = None;
                        this.duplicate_tab_at(idx, window, cx);
                    }),
                )
                .into_any_element(),
            ];
            if tab_count > 1 {
                list.push(
                    pop_row(
                        "tm-others",
                        fluent_icons::CLOSE,
                        s.tab_close_others.to_string(),
                        false,
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.active_popover = None;
                            this.close_other_tabs_at(idx, window, cx);
                        }),
                    )
                    .into_any_element(),
                );
            }
            if idx + 1 < tab_count {
                list.push(
                    pop_row(
                        "tm-right",
                        fluent_icons::CLOSE,
                        s.tab_close_right.to_string(),
                        false,
                        &icon_font,
                        theme,
                        cx.listener(move |this, _, window, cx| {
                            this.active_popover = None;
                            this.close_tabs_right_of(idx, window, cx);
                        }),
                    )
                    .into_any_element(),
                );
            }
            list.push(pop_div(theme).into_any_element());
            list.push(
                pop_row(
                    "tm-close",
                    fluent_icons::CLOSE,
                    s.tab_close.to_string(),
                    false,
                    &icon_font,
                    theme,
                    cx.listener(move |this, _, window, cx| {
                        this.active_popover = None;
                        this.close_tab_at(idx, window, cx);
                    }),
                )
                .into_any_element(),
            );
            (px_x.max(8.0), px_y.max(34.0), 216.0, list)
        }
        ActivePopover::BreadcrumbMenu { parent, x } => {
            let list: Vec<AnyElement> = match parent {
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
                            &icon_font,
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
                                &icon_font,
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
            };
            (x.clamp(120.0, 960.0), 80.0, 232.0, list)
        }
    };

    let max_pop_h = (f32::from(window.viewport_size().height) - top - 14.0).max(160.0);

    div()
        .id("popover-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.active_popover = None;
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.active_popover = None;
                cx.notify();
            }),
        )
        .child(
            div()
                .id("command-popover-box")
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .max_h(px(max_pop_h))
                .overflow_y_scroll()
                .p_1()
                .rounded(px(8.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(items),
        )
}
