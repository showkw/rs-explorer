use std::path::PathBuf;

use rs_explorer_shell::{
    ClipboardClearOutcome, ClipboardMode, claim_cut_clipboard_seq, release_cut_clipboard_seq,
};

use crate::views::TransferUiState;

#[test]
fn cut_paste_state_machine_handles_write_id_reconcile_and_newer_cut_isolation() {
    let mut st = TransferUiState::spawn();
    st.clipboard_seq = 100;
    st.clipboard_has_files = false;
    st.pending_clipboard_writes = 0;
    st.latest_clipboard_write_id = 0;
    st.cut_clipboard_seq = None;
    st.pending_clear_clipboard_seq = None;
    st.pending_reconcile_owned_cut = None;
    assert!(!st.can_paste_files());

    // 1. Confirmed Cut write binds exact in-lock seq 101.
    st.pending_clipboard_writes = 1;
    st.latest_clipboard_write_id = 1;
    assert!(!st.on_clipboard_written(1, ClipboardMode::Cut, 101, 101, true));
    assert_eq!(st.pending_clipboard_writes, 0);
    assert_eq!(st.cut_clipboard_seq, Some(101));
    assert!(st.can_paste_files());

    // 2. Process-wide claim blocks Paste across every window while Move runs.
    assert!(claim_cut_clipboard_seq(101));
    assert!(!st.can_paste_files());

    // 3. User starts a newer Cut B (seq 102) while Move A (101) is still running;
    // reconciling Move A (101) must NEVER clobber Cut B's active `cut_clipboard_seq` (102).
    st.pending_clipboard_writes = 1;
    st.latest_clipboard_write_id = 2;
    assert!(!st.on_clipboard_written(2, ClipboardMode::Cut, 102, 102, true));
    assert_eq!(st.cut_clipboard_seq, Some(102));
    st.mark_cut_clipboard_reconciling(101, true);
    assert_eq!(st.cut_clipboard_seq, Some(102));
    assert!(st.can_paste_files());
    release_cut_clipboard_seq(101);

    // 4. Write failure for the latest write rolls back Cut state cleanly.
    st.pending_clipboard_writes = 1;
    st.latest_clipboard_write_id = 3;
    assert!(st.on_clipboard_write_failed(3));
    assert_eq!(st.cut_clipboard_seq, None);

    // 5. Cut write already superseded by external text before UI receives event clears Cut.
    st.pending_clipboard_writes = 1;
    st.latest_clipboard_write_id = 4;
    assert!(st.on_clipboard_written(4, ClipboardMode::Cut, 103, 104, false));
    assert_eq!(st.cut_clipboard_seq, None);
    assert!(!st.can_paste_files());

    // 6. SkippedChanged/Err with unchanged seq must NEVER wedge Paste disabled.
    st.pending_clipboard_writes = 1;
    st.latest_clipboard_write_id = 5;
    assert!(!st.on_clipboard_written(5, ClipboardMode::Cut, 200, 200, true));
    st.mark_cut_clipboard_reconciling(200, false);
    assert!(!st.can_paste_files());
    let (clear_cut, trimmed) =
        st.on_clipboard_clear_completed(200, &Ok(ClipboardClearOutcome::SkippedChanged), 200, true);
    assert!(!clear_cut && trimmed.is_none());
    assert!(st.can_paste_files());

    // 7. Partial-move `Trimmed` still re-binds remaining paths even if `render()` observed
    // `new_seq` before `ClipboardClearCompleted` arrived.
    st.mark_cut_clipboard_reconciling(200, false);
    assert!(st.apply_clipboard_snapshot(201, true));
    assert_eq!(st.cut_clipboard_seq, None);
    let rem = vec![PathBuf::from(r"C:\Temp\remaining.txt")];
    let (clear_cut2, trimmed2) = st.on_clipboard_clear_completed(
        200,
        &Ok(ClipboardClearOutcome::Trimmed {
            new_seq: 201,
            remaining: rem.clone(),
        }),
        201,
        true,
    );
    assert!(!clear_cut2);
    assert_eq!(trimmed2, Some(rem));
    assert_eq!(st.cut_clipboard_seq, Some(201));
    assert!(st.can_paste_files());
}
