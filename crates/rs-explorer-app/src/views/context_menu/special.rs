use std::sync::Arc;

use gpui::{Context, IntoElement, RenderImage, SharedString};

use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::menu_geom::{EXT_ROW_H, EXT_SEP_H};

use super::widgets::{menu_divider, menu_row, menu_row_with_opt_icon};

/// Native Windows 11 "This PC" sidebar right-click menu matching stock Explorer.
pub(super) fn build_this_pc_rows(
    expanded: bool,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> (Vec<gpui::AnyElement>, f32) {
    let s = rs_explorer_core::i18n::current_strings();
    let rows = vec![
        menu_row(
            "ctx-pc-toggle",
            if expanded {
                fluent_icons::CHROME_MIN
            } else {
                fluent_icons::ADD
            },
            if expanded {
                s.ctx_collapse
            } else {
                s.ctx_expand
            },
            "",
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.this_pc_expanded = !this.this_pc_expanded;
                cx.notify();
            }),
        )
        .into_any_element(),
        menu_divider(theme).into_any_element(),
        menu_row(
            "ctx-pc-new-tab",
            fluent_icons::OPEN_NEW_TAB,
            s.ctx_open_new_tab,
            "",
            icon_font,
            theme,
            cx.listener(|this, _, window, cx| {
                this.dismiss_context_menu(cx);
                let fallback = this.workspace.active_tab().current_path.clone();
                this.workspace
                    .open_tab_at(rs_explorer_view::TabLocation::ThisPc, fallback);
                this.sync_active_tab_chrome(window, cx);
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-pc-new-win",
            fluent_icons::OPEN_NEW_TAB,
            s.ctx_open_new_window,
            "",
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.dismiss_context_menu(cx);
                let dir = this.workspace.active_tab().current_path.clone();
                this.open_path_in_new_window(dir, cx);
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-pc-map-net",
            fluent_icons::NETWORK_DRIVE,
            s.ctx_map_net_drive,
            "",
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.shell_worker
                    .send(rs_explorer_shell::ShellRequest::MapNetworkDrive { connect: true });
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-pc-disc-net",
            fluent_icons::NETWORK_DRIVE,
            s.ctx_disconnect_net_drive,
            "",
            icon_font,
            theme,
            cx.listener(|this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.shell_worker
                    .send(rs_explorer_shell::ShellRequest::MapNetworkDrive { connect: false });
            }),
        )
        .into_any_element(),
        menu_row(
            "ctx-pc-props",
            fluent_icons::PROPERTIES,
            s.ctx_properties,
            "Alt+Enter",
            icon_font,
            theme,
            cx.listener(|this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.open_external_url("ms-settings:about", window);
            }),
        )
        .into_any_element(),
    ];
    (rows, EXT_ROW_H * 6.0 + EXT_SEP_H)
}

/// Native Windows 11 Drive (`C:\`, `D:\`, ...) right-click menu with full Shell extensions.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_drive_rows(
    root: &std::path::Path,
    expanded: bool,
    pinned: bool,
    in_sidebar: bool,
    icon: Option<Arc<RenderImage>>,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> (Vec<gpui::AnyElement>, f32) {
    let s = rs_explorer_core::i18n::current_strings();
    let mut rows = Vec::with_capacity(10);
    let mut h = 0.0;
    if in_sidebar {
        let p_tog = root.to_path_buf();
        rows.push(
            menu_row(
                "ctx-drv-toggle",
                if expanded {
                    fluent_icons::CHROME_MIN
                } else {
                    fluent_icons::ADD
                },
                if expanded {
                    s.ctx_collapse
                } else {
                    s.ctx_expand
                },
                "",
                icon_font,
                theme,
                cx.listener(move |this, _, _, cx| {
                    this.dismiss_context_menu(cx);
                    this.toggle_sidebar_tree_node(p_tog.clone(), cx);
                }),
            )
            .into_any_element(),
        );
        rows.push(menu_divider(theme).into_any_element());
        h += EXT_ROW_H + EXT_SEP_H;
    }
    let (p_open, p_tab, p_win, p_pin, p_term, p_copy, p_prop) = (
        root.to_path_buf(),
        root.to_path_buf(),
        root.to_path_buf(),
        root.to_path_buf(),
        root.to_path_buf(),
        vec![root.to_path_buf()],
        root.to_path_buf(),
    );
    rows.push(
        menu_row_with_opt_icon(
            "ctx-drv-open",
            icon,
            fluent_icons::HARD_DRIVE,
            s.ctx_open,
            "Enter",
            icon_font,
            theme,
            cx.listener(move |this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.navigate_active_tab(p_open.clone(), window, cx);
            }),
        )
        .into_any_element(),
    );
    rows.push(
        menu_row(
            "ctx-drv-tab",
            fluent_icons::OPEN_NEW_TAB,
            s.ctx_open_new_tab,
            "",
            icon_font,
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
            "ctx-drv-win",
            fluent_icons::OPEN_NEW_TAB,
            s.ctx_open_new_window,
            "",
            icon_font,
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
            "ctx-drv-pin",
            fluent_icons::PIN,
            if pinned {
                s.ctx_unpin_quick_access
            } else {
                s.ctx_pin_quick_access
            },
            "",
            icon_font,
            theme,
            cx.listener(move |this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.toggle_pin_quick_access(p_pin.clone(), pinned, cx);
            }),
        )
        .into_any_element(),
    );
    rows.push(
        menu_row(
            "ctx-drv-term",
            fluent_icons::TERMINAL,
            s.ctx_open_terminal,
            "",
            icon_font,
            theme,
            cx.listener(move |this, _, _, cx| {
                this.dismiss_context_menu(cx);
                this.shell_worker
                    .send(rs_explorer_shell::ShellRequest::OpenTerminal {
                        dir: p_term.clone(),
                    });
            }),
        )
        .into_any_element(),
    );
    rows.push(
        menu_row(
            "ctx-drv-copy-path",
            fluent_icons::LINK_COPY,
            s.ctx_copy_path,
            "",
            icon_font,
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
            "ctx-drv-props",
            fluent_icons::PROPERTIES,
            s.ctx_properties,
            "Alt+Enter",
            icon_font,
            theme,
            cx.listener(move |this, _, window, cx| {
                this.dismiss_context_menu(cx);
                this.show_properties_for(p_prop.clone(), window);
            }),
        )
        .into_any_element(),
    );
    h += EXT_ROW_H * 7.0;
    (rows, h)
}
