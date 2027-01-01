use gpui::{App, KeyBinding, actions};

actions!(
    rs_explorer,
    [
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        GoBack,
        GoForward,
        GoUp,
        Refresh,
        FocusAddressBar,
        FocusSearch,
        CancelInlineEdit,
        MoveUp,
        MoveDown,
        SelectUp,
        SelectDown,
        SelectAll,
        OpenSelected,
        NewFolder,
        StartRename,
        CopySelected,
        CutSelected,
        PasteFiles,
        DeleteSelected,
        PermanentDeleteSelected,
        ShowProperties,
        ToggleHidden,
        TogglePreviewPane,
        ToggleDetailsPane,
        UndoAction,
        RedoAction,
        OpenTerminal,
    ]
);

/// Register all standard Windows File Explorer keyboard bindings.
///
/// List-navigation and file-mutation bindings require `Explorer && !TextField` so typing,
/// pressing `Enter`, `Backspace`, `Delete`, or `Ctrl+A/C/X/V` inside the search box, address bar,
/// or inline rename field NEVER gets hijacked by file-list actions.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        // Global window / tab / focus shortcuts (active everywhere in Explorer)
        KeyBinding::new("ctrl-t", NewTab, Some("Explorer")),
        KeyBinding::new("ctrl-w", CloseTab, Some("Explorer")),
        KeyBinding::new("ctrl-tab", NextTab, Some("Explorer")),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some("Explorer")),
        KeyBinding::new("alt-left", GoBack, Some("Explorer")),
        KeyBinding::new("alt-right", GoForward, Some("Explorer")),
        KeyBinding::new("alt-up", GoUp, Some("Explorer")),
        KeyBinding::new("f5", Refresh, Some("Explorer")),
        KeyBinding::new("ctrl-r", Refresh, Some("Explorer")),
        KeyBinding::new("ctrl-l", FocusAddressBar, Some("Explorer")),
        KeyBinding::new("alt-d", FocusAddressBar, Some("Explorer")),
        KeyBinding::new("ctrl-f", FocusSearch, Some("Explorer")),
        KeyBinding::new("ctrl-e", FocusSearch, Some("Explorer")),
        KeyBinding::new("escape", CancelInlineEdit, Some("Explorer")),
        KeyBinding::new("ctrl-shift-n", NewFolder, Some("Explorer")),
        KeyBinding::new("ctrl-h", ToggleHidden, Some("Explorer")),
        KeyBinding::new("alt-p", TogglePreviewPane, Some("Explorer")),
        KeyBinding::new("alt-shift-p", ToggleDetailsPane, Some("Explorer")),
        KeyBinding::new("ctrl-shift-t", OpenTerminal, Some("Explorer")),
        // File-list-only shortcuts (STRICTLY disabled while a TextField has keyboard focus!)
        KeyBinding::new("backspace", GoUp, Some("Explorer && !TextField")),
        KeyBinding::new("up", MoveUp, Some("Explorer && !TextField")),
        KeyBinding::new("down", MoveDown, Some("Explorer && !TextField")),
        KeyBinding::new("shift-up", SelectUp, Some("Explorer && !TextField")),
        KeyBinding::new("shift-down", SelectDown, Some("Explorer && !TextField")),
        KeyBinding::new("ctrl-a", SelectAll, Some("Explorer && !TextField")),
        KeyBinding::new("enter", OpenSelected, Some("Explorer && !TextField")),
        KeyBinding::new("f2", StartRename, Some("Explorer && !TextField")),
        KeyBinding::new("ctrl-c", CopySelected, Some("Explorer && !TextField")),
        KeyBinding::new("ctrl-x", CutSelected, Some("Explorer && !TextField")),
        KeyBinding::new("ctrl-v", PasteFiles, Some("Explorer && !TextField")),
        KeyBinding::new("ctrl-z", UndoAction, Some("Explorer && !TextField")),
        KeyBinding::new("ctrl-y", RedoAction, Some("Explorer && !TextField")),
        KeyBinding::new("delete", DeleteSelected, Some("Explorer && !TextField")),
        KeyBinding::new(
            "shift-delete",
            PermanentDeleteSelected,
            Some("Explorer && !TextField"),
        ),
        KeyBinding::new("alt-enter", ShowProperties, Some("Explorer && !TextField")),
    ]);
}
