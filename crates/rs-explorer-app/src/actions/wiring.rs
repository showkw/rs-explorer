use gpui::{Context, Div, InteractiveElement};
use rs_explorer_core::config::ViewMode;
use rs_explorer_shell::ShellRequest;

use crate::actions::{
    AutoFitColumns, CancelInlineEdit, CloseTab, CopyAsPath, CopySelected, CutSelected,
    CyclePaneFocus, CyclePaneFocusBack, DeleteSelected, ExpandTreeToCurrent, FocusAddressBar,
    FocusEnd, FocusHome, FocusMoveDown, FocusMoveLeft, FocusMoveRight, FocusMoveUp, FocusSearch,
    GoBack, GoForward, GoUp, MoveDown, MoveEnd, MoveHome, MoveLeft, MovePageDown, MovePageUp,
    MoveRight, MoveUp, NewFolder, NewTab, NewWindow, NextTab, OpenContainingFolder,
    OpenContextMenuKey, OpenSelected, OpenSettings, OpenTerminal, PasteFiles,
    PermanentDeleteSelected, PrevTab, RedoAction, Refresh, RunSelectedAsAdmin, SelectAll,
    SelectDown, SelectEnd, SelectHome, SelectLeft, SelectPageDown, SelectPageUp, SelectRight,
    SelectUp, ShowProperties, StartRename, SwitchTab1, SwitchTab2, SwitchTab3, SwitchTab4,
    SwitchTab5, SwitchTab6, SwitchTab7, SwitchTab8, SwitchTabLast, ToggleDetailsPane,
    ToggleFocusedSelect, ToggleFullscreen, ToggleHidden, TogglePreviewPane, ToggleQuickLook,
    ToggleSearchPanel, UndoAction, ViewContent, ViewDetails, ViewExtraLarge, ViewLarge, ViewList,
    ViewMedium, ViewSmall, ViewTiles,
};
use crate::explorer_view::ExplorerApp;

/// Attach all Windows 11 File Explorer GPUI action listeners to the root Explorer container.
pub(crate) fn wire_explorer_actions(root: Div, cx: &mut Context<ExplorerApp>) -> Div {
    let root = wire_window_and_view_actions(root, cx);
    wire_navigation_and_file_actions(root, cx)
}

fn wire_window_and_view_actions(root: Div, cx: &mut Context<ExplorerApp>) -> Div {
    root.on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_new_tab(window, cx)))
        .on_action(cx.listener(|this, _: &NewWindow, _, cx| this.open_current_in_new_window(cx)))
        .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
            let idx = this.workspace.active_index();
            this.close_tab_at(idx, window, cx);
        }))
        .on_action(cx.listener(|this, _: &NextTab, window, cx| this.cycle_tab(1, window, cx)))
        .on_action(cx.listener(|this, _: &PrevTab, window, cx| this.cycle_tab(-1, window, cx)))
        .on_action(
            cx.listener(|this, _: &SwitchTab1, window, cx| {
                this.switch_to_tab_number(1, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab2, window, cx| {
                this.switch_to_tab_number(2, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab3, window, cx| {
                this.switch_to_tab_number(3, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab4, window, cx| {
                this.switch_to_tab_number(4, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab5, window, cx| {
                this.switch_to_tab_number(5, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab6, window, cx| {
                this.switch_to_tab_number(6, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab7, window, cx| {
                this.switch_to_tab_number(7, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &SwitchTab8, window, cx| {
                this.switch_to_tab_number(8, window, cx)
            }),
        )
        .on_action(cx.listener(|this, _: &SwitchTabLast, window, cx| {
            this.switch_to_tab_number(9, window, cx);
        }))
        .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go_back(window, cx)))
        .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go_forward(window, cx)))
        .on_action(cx.listener(|this, _: &GoUp, window, cx| this.go_up(window, cx)))
        .on_action(cx.listener(|this, _: &Refresh, window, cx| this.refresh_active_tab(window, cx)))
        .on_action(cx.listener(|this, _: &FocusAddressBar, window, cx| {
            this.begin_address_edit(window, cx);
        }))
        .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
            this.dismiss_context_menu(cx);
            this.search_input
                .update(cx, |f, cx| f.focus_and_select_all(window, cx));
        }))
        .on_action(cx.listener(|this, _: &CyclePaneFocus, window, cx| {
            this.cycle_pane_focus(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &CyclePaneFocusBack, window, cx| {
            this.cycle_pane_focus(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleSearchPanel, window, cx| {
            this.dismiss_context_menu(cx);
            this.search_panel_open = !this.search_panel_open;
            if this.search_panel_open {
                this.search_input
                    .update(cx, |f, cx| f.focus_and_select_all(window, cx));
            } else {
                this.focus_list(window, cx);
            }
            cx.notify();
        }))
        .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| {
            window.toggle_fullscreen();
        }))
        .on_action(cx.listener(|this, _: &ExpandTreeToCurrent, _, cx| {
            this.expand_tree_to_current_now(cx);
        }))
        .on_action(cx.listener(|this, _: &ViewExtraLarge, _, cx| {
            this.set_view_mode(ViewMode::ExtraLargeIcons, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewLarge, _, cx| {
            this.set_view_mode(ViewMode::LargeIcons, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewMedium, _, cx| {
            this.set_view_mode(ViewMode::MediumIcons, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewSmall, _, cx| {
            this.set_view_mode(ViewMode::SmallIcons, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewList, _, cx| {
            this.set_view_mode(ViewMode::List, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewDetails, _, cx| {
            this.set_view_mode(ViewMode::Details, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewTiles, _, cx| {
            this.set_view_mode(ViewMode::Tiles, cx);
        }))
        .on_action(cx.listener(|this, _: &ViewContent, _, cx| {
            this.set_view_mode(ViewMode::Content, cx);
        }))
        .on_action(cx.listener(|this, _: &AutoFitColumns, window, cx| {
            this.auto_fit_details_columns(window, cx);
        }))
}

fn wire_navigation_and_file_actions(root: Div, cx: &mut Context<ExplorerApp>) -> Div {
    root.on_action(cx.listener(|this, _: &CancelInlineEdit, window, cx| {
        this.dismiss_context_menu(cx);
        this.drag.marquee = None;
        this.drag.dragging_tab = None;
        this.quick_look_open = false;
        this.editing_address = false;
        this.renaming_path = None;
        if this.workspace.active_tab().is_deep_search() {
            this.clear_search(window, cx);
        } else {
            this.focus_list(window, cx);
            cx.notify();
        }
    }))
    .on_action(
        cx.listener(|this, _: &MoveUp, _, cx| this.step_directional(0, -1, false, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &MoveDown, _, cx| this.step_directional(0, 1, false, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &MoveLeft, _, cx| this.step_directional(-1, 0, false, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &MoveRight, _, cx| this.step_directional(1, 0, false, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &SelectUp, _, cx| this.step_directional(0, -1, true, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &SelectDown, _, cx| this.step_directional(0, 1, true, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &SelectLeft, _, cx| this.step_directional(-1, 0, true, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &SelectRight, _, cx| this.step_directional(1, 0, true, false, cx)),
    )
    .on_action(
        cx.listener(|this, _: &FocusMoveUp, _, cx| this.step_directional(0, -1, false, true, cx)),
    )
    .on_action(
        cx.listener(|this, _: &FocusMoveDown, _, cx| this.step_directional(0, 1, false, true, cx)),
    )
    .on_action(
        cx.listener(|this, _: &FocusMoveLeft, _, cx| this.step_directional(-1, 0, false, true, cx)),
    )
    .on_action(
        cx.listener(|this, _: &FocusMoveRight, _, cx| this.step_directional(1, 0, false, true, cx)),
    )
    .on_action(cx.listener(|this, _: &ToggleFocusedSelect, _, cx| this.toggle_focused_select(cx)))
    .on_action(cx.listener(|this, _: &MoveHome, _, cx| this.jump_edge(false, false, false, cx)))
    .on_action(cx.listener(|this, _: &MoveEnd, _, cx| this.jump_edge(true, false, false, cx)))
    .on_action(cx.listener(|this, _: &SelectHome, _, cx| this.jump_edge(false, true, false, cx)))
    .on_action(cx.listener(|this, _: &SelectEnd, _, cx| this.jump_edge(true, true, false, cx)))
    .on_action(cx.listener(|this, _: &FocusHome, _, cx| this.jump_edge(false, false, true, cx)))
    .on_action(cx.listener(|this, _: &FocusEnd, _, cx| this.jump_edge(true, false, true, cx)))
    .on_action(
        cx.listener(|this, _: &MovePageUp, window, cx| this.step_page(-1, false, window, cx)),
    )
    .on_action(
        cx.listener(|this, _: &MovePageDown, window, cx| this.step_page(1, false, window, cx)),
    )
    .on_action(
        cx.listener(|this, _: &SelectPageUp, window, cx| this.step_page(-1, true, window, cx)),
    )
    .on_action(
        cx.listener(|this, _: &SelectPageDown, window, cx| this.step_page(1, true, window, cx)),
    )
    .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
        if this.context_menu.is_none() {
            this.workspace.active_tab_mut().select_all();
            cx.notify();
        }
    }))
    .on_action(cx.listener(|this, _: &OpenSelected, window, cx| {
        if this.context_menu.is_some() {
            return;
        }
        if this.workspace.active_tab().is_virtual() {
            if let Some((path, is_dir)) = this.selected_home_item.clone() {
                this.open_entry_path(path, is_dir, window, cx);
            }
        } else if let Some(entry) = this.workspace.active_tab().focused_entry().cloned() {
            let is_dir = entry.is_dir();
            this.open_entry_path(entry.path, is_dir, window, cx);
        }
    }))
    .on_action(cx.listener(|this, _: &OpenContainingFolder, window, cx| {
        this.open_selected_containing_folder(window, cx);
    }))
    .on_action(cx.listener(|this, _: &RunSelectedAsAdmin, window, _| {
        if let Some(entry) = this.workspace.active_tab().focused_entry().cloned() {
            this.run_as_admin_path(entry.path, window);
        }
    }))
    .on_action(cx.listener(|this, _: &OpenContextMenuKey, window, cx| {
        this.open_keyboard_context_menu(window, cx);
    }))
    .on_action(cx.listener(|this, _: &NewFolder, window, cx| this.create_new_folder(window, cx)))
    .on_action(cx.listener(|this, _: &StartRename, window, cx| this.start_rename(window, cx)))
    .on_action(cx.listener(|this, _: &CopySelected, window, cx| this.copy_selected(window, cx)))
    .on_action(cx.listener(|this, _: &CopyAsPath, _, cx| this.copy_selected_as_path(cx)))
    .on_action(cx.listener(|this, _: &CutSelected, window, cx| this.cut_selected(window, cx)))
    .on_action(cx.listener(|this, _: &PasteFiles, window, cx| this.paste_here(window, cx)))
    .on_action(cx.listener(|this, _: &DeleteSelected, window, cx| {
        this.delete_selected(false, window, cx);
    }))
    .on_action(
        cx.listener(|this, _: &PermanentDeleteSelected, window, cx| {
            this.delete_selected(true, window, cx);
        }),
    )
    .on_action(cx.listener(|this, _: &ShowProperties, window, cx| this.show_properties(window, cx)))
    .on_action(cx.listener(|this, _: &ToggleHidden, _, cx| this.toggle_hidden(cx)))
    .on_action(cx.listener(|this, _: &TogglePreviewPane, _, cx| this.toggle_preview_pane(cx)))
    .on_action(cx.listener(|this, _: &ToggleDetailsPane, _, cx| this.toggle_details_pane(cx)))
    .on_action(cx.listener(|this, _: &UndoAction, window, cx| this.undo_last_action(window, cx)))
    .on_action(cx.listener(|this, _: &RedoAction, window, cx| this.redo_last_action(window, cx)))
    .on_action(cx.listener(|this, _: &OpenTerminal, _, _| {
        let dir = this.workspace.active_tab().current_path.clone();
        this.shell_worker.send(ShellRequest::OpenTerminal { dir });
    }))
    .on_action(
        cx.listener(|this, _: &OpenSettings, window, cx| this.toggle_settings_tab(window, cx)),
    )
    .on_action(cx.listener(|this, _: &ToggleQuickLook, _, cx| this.toggle_quick_look(cx)))
}
