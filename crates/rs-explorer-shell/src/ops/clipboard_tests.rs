use super::*;

#[test]
fn clear_clipboard_skips_when_sequence_number_mismatches() {
    let current = clipboard_sequence_number();
    let stale = current.wrapping_sub(1);
    let cleared = clear_clipboard_if_seq_matches(stale).expect("mismatch returns Ok(None)");
    assert!(cleared.is_none());
    assert_eq!(clipboard_sequence_number(), current);
}

#[test]
fn process_wide_cut_sequence_claim_is_exclusive_and_refcounted_for_job_lifetime() {
    let seq = 0x5A5A_1234;
    assert!(!is_cut_clipboard_seq_claimed(seq));
    let token = claim_cut_clipboard_seq_with_job_token(seq).expect("first claim succeeds");
    assert!(is_cut_clipboard_seq_claimed(seq));
    assert!(claim_cut_clipboard_seq_with_job_token(seq).is_none());
    assert!(!claim_cut_clipboard_seq(seq));

    // Simulating window drop releasing UI ref while background TransferJob still holds `token`:
    // claim MUST remain active until `token` drops when worker terminates.
    release_cut_clipboard_seq(seq);
    assert!(is_cut_clipboard_seq_claimed(seq));
    drop(token);
    assert!(!is_cut_clipboard_seq_claimed(seq));
}
