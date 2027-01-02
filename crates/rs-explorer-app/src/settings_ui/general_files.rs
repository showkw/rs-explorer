use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};
use rs_explorer_core::config::ViewMode;
use rs_explorer_core::i18n::current_strings;

use crate::explorer_ops::view_ops::StartupMode;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};

use super::{action_btn, matches_filter, seg_pill, setting_card, toggle_btn};

pub(super) fn render_general_cards(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    query: &str,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let mut cards = Vec::new();

    if matches_filter(query, s.set_startup_title, s.set_startup_desc) {
        let cur_mode = if app.config.startup_open_last_path {
            StartupMode::LastPath
        } else if app.config.launch_to_this_pc {
            StartupMode::ThisPc
        } else {
            StartupMode::Home
        };
        let opts = [
            (StartupMode::Home, s.home),
            (StartupMode::ThisPc, s.this_pc),
            (StartupMode::LastPath, s.set_startup_last),
        ];
        cards.push(setting_card(
            fluent_icons::HOME,
            s.set_startup_title,
            s.set_startup_desc,
            div()
                .flex()
                .items_center()
                .gap_1()
                .children(opts.into_iter().enumerate().map(|(ix, (m, lbl))| {
                    seg_pill(
                        ("set-startup", ix),
                        lbl,
                        cur_mode == m,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.set_startup_mode(m, cx);
                        }),
                    )
                }))
                .into_any_element(),
            theme,
        ));
    }

    if matches_filter(query, s.set_restore_tabs_title, s.set_restore_tabs_desc) {
        cards.push(setting_card(
            fluent_icons::OPEN_NEW_TAB,
            s.set_restore_tabs_title,
            s.set_restore_tabs_desc,
            toggle_btn(
                "set-restore-tabs-toggle",
                app.config.restore_tabs_on_startup,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_restore_tabs(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_tray_title, s.set_tray_desc) {
        cards.push(setting_card(
            fluent_icons::PIN_SOLID,
            s.set_tray_title,
            s.set_tray_desc,
            toggle_btn(
                "set-tray-toggle",
                app.config.keep_in_tray,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_keep_in_tray(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_autostart_title, s.set_autostart_desc) {
        cards.push(setting_card(
            fluent_icons::OPEN_NEW_WINDOW,
            s.set_autostart_title,
            s.set_autostart_desc,
            toggle_btn(
                "set-autostart-toggle",
                app.is_launch_at_startup,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_launch_at_startup(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.upd_auto_title, s.upd_auto_desc) {
        cards.push(setting_card(
            fluent_icons::REFRESH,
            s.upd_auto_title,
            s.upd_auto_desc,
            toggle_btn(
                "set-auto-update-toggle",
                app.config.auto_check_updates,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_auto_check_updates(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(
        query,
        s.set_single_instance_title,
        s.set_single_instance_desc,
    ) {
        cards.push(setting_card(
            fluent_icons::OPEN_NEW_WINDOW,
            s.set_single_instance_title,
            s.set_single_instance_desc,
            toggle_btn(
                "set-single-instance-toggle",
                app.config.single_instance,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_single_instance(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_win_e_title, s.set_win_e_desc) {
        cards.push(setting_card(
            fluent_icons::SHIELD,
            s.set_win_e_title,
            s.set_win_e_desc,
            toggle_btn(
                "set-win-e-toggle",
                app.is_default_folder_handler,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_default_folder_handler(cx)),
            ),
            theme,
        ));
    }

    cards
}

pub(super) fn render_files_cards(
    app: &ExplorerApp,
    theme: &ExplorerTheme,
    query: &str,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    let s = current_strings();
    let mut cards = Vec::new();

    if matches_filter(query, s.set_show_hidden_title, "") {
        cards.push(setting_card(
            fluent_icons::EYE,
            s.set_show_hidden_title,
            "",
            toggle_btn(
                "set-hidden-toggle",
                app.workspace.show_hidden,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_hidden(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_show_super_hidden_title, "") {
        let cur = app.workspace.show_super_hidden;
        cards.push(setting_card(
            fluent_icons::SHIELD,
            s.set_show_super_hidden_title,
            "",
            toggle_btn(
                "set-super-hidden-toggle",
                cur,
                theme,
                cx.listener(move |this, _, _, cx| this.set_show_super_hidden(!cur, cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_show_ext_title, "") {
        cards.push(setting_card(
            fluent_icons::DOCUMENT,
            s.set_show_ext_title,
            "",
            toggle_btn(
                "set-ext-toggle",
                !app.config.hide_file_ext,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_hide_file_ext(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_checkboxes_title, "") {
        cards.push(setting_card(
            fluent_icons::CHECKBOX_CHECKED,
            s.set_checkboxes_title,
            "",
            toggle_btn(
                "set-chk-toggle",
                app.config.item_checkboxes,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_item_checkboxes(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_expand_tree_title, s.set_expand_tree_desc) {
        cards.push(setting_card(
            fluent_icons::FOLDER_OPEN,
            s.set_expand_tree_title,
            s.set_expand_tree_desc,
            toggle_btn(
                "set-expand-tree-toggle",
                app.config.expand_to_current_folder,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_expand_to_current_folder(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_show_libraries, s.set_show_libraries_desc) {
        cards.push(setting_card(
            fluent_icons::FOLDER_OPEN,
            s.set_show_libraries,
            s.set_show_libraries_desc,
            toggle_btn(
                "set-show-libraries-toggle",
                app.config.show_libraries,
                theme,
                cx.listener(|this, _, _, cx| this.toggle_show_libraries(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.set_default_view_title, "") {
        let cur = app.config.view_mode;
        let views = [
            (ViewMode::ExtraLargeIcons, s.view_extra_large),
            (ViewMode::LargeIcons, s.view_large),
            (ViewMode::MediumIcons, s.view_medium),
            (ViewMode::SmallIcons, s.view_small),
            (ViewMode::List, s.view_list),
            (ViewMode::Details, s.view_details),
            (ViewMode::Tiles, s.view_tiles),
            (ViewMode::Content, s.view_content),
        ];
        cards.push(setting_card(
            fluent_icons::VIEW_GRID_LG,
            s.set_default_view_title,
            "",
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_1()
                .max_w(px(460.0))
                .children(views.into_iter().enumerate().map(|(ix, (m, lbl))| {
                    seg_pill(
                        ("set-view-mode", ix),
                        lbl,
                        cur == m,
                        theme,
                        cx.listener(move |this, _, _, cx| {
                            this.set_view_mode(m, cx);
                        }),
                    )
                }))
                .into_any_element(),
            theme,
        ));
    }

    if matches_filter(query, s.set_import_shellbags, s.set_import_shellbags_desc) {
        cards.push(setting_card(
            fluent_icons::FOLDER_OPEN,
            s.set_import_shellbags,
            s.set_import_shellbags_desc,
            action_btn(
                "set-import-shellbags-btn",
                s.set_import_shellbags,
                false,
                theme,
                cx.listener(|this, _, _, cx| this.import_windows_shellbags_async(cx)),
            ),
            theme,
        ));
    }

    if matches_filter(query, s.cmd_win_folder_options, s.set_sync_windows) {
        cards.push(setting_card(
            fluent_icons::SETTINGS,
            s.cmd_win_folder_options,
            s.set_config_dir_desc,
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(action_btn(
                    "set-sync-win-btn",
                    s.set_sync_windows,
                    false,
                    theme,
                    cx.listener(|this, _, _, cx| this.resync_from_windows_prefs(cx)),
                ))
                .child(action_btn(
                    "set-open-win-opts-btn",
                    s.cmd_win_folder_options,
                    false,
                    theme,
                    cx.listener(|this, _, _, cx| this.open_windows_folder_options(cx)),
                ))
                .into_any_element(),
            theme,
        ));
    }

    cards
}
