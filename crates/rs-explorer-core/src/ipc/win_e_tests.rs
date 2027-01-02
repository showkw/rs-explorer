use super::*;
use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};

#[test]
fn reversible_hkcu_preserves_expand_sz_delegate_ownership_and_partial_resume() {
    let root = format!(r"Software\rs-explorer-unit-test-{}", std::process::id());
    let cmd_key = format!(r"{root}\Folder\shell\open\command");
    let bak_key = format!(r"{root}\Backup");
    let fake_exe = Path::new(r"C:\Contoso\rs-explorer.exe");

    // 1. Pre-existing REG_EXPAND_SZ + DelegateExecute backed up verbatim without env expansion.
    write_hkcu_string_typed(
        &cmd_key,
        None,
        REG_EXPAND_SZ.0,
        r"%SystemRoot%\explorer.exe %1",
    )
    .expect("seed expand");
    write_hkcu_string_typed(&cmd_key, Some("DelegateExecute"), REG_SZ.0, "{11dbb47c}")
        .expect("seed delegate");

    set_handler_at(&cmd_key, &bak_key, true, fake_exe).expect("enable");
    assert!(is_handler_registered_at(&cmd_key, &bak_key));

    // 2. External default command takeover must NOT be clobbered on disable.
    write_hkcu_string_typed(&cmd_key, None, REG_SZ.0, r"C:\OtherApp\fm.exe %1")
        .expect("external takeover");
    assert!(!is_handler_registered_at(&cmd_key, &bak_key));
    assert!(set_handler_at(&cmd_key, &bak_key, false, fake_exe).is_err());

    // 3. External DelegateExecute takeover must ALSO block disable.
    write_hkcu_string_typed(
        &cmd_key,
        None,
        REG_SZ.0,
        &format!("\"{}\" \"%1\"", fake_exe.display()),
    )
    .expect("re-own default");
    write_hkcu_string_typed(&cmd_key, Some("DelegateExecute"), REG_SZ.0, "{other-clsid}")
        .expect("external delegate");
    assert!(!is_handler_registered_at(&cmd_key, &bak_key));
    assert!(set_handler_at(&cmd_key, &bak_key, false, fake_exe).is_err());
    assert_eq!(
        read_hkcu_string_exact(&cmd_key, Some("DelegateExecute"))
            .unwrap()
            .unwrap()
            .data,
        "{other-clsid}"
    );

    // 4. Simulated mid-restore interruption MUST still block third-party DelegateExecute, then resume once ours!
    write_hkcu_string_typed(&bak_key, Some("RestoreInProgress"), REG_SZ.0, "1")
        .expect("simulate partial restore");
    write_hkcu_string_typed(
        &cmd_key,
        None,
        REG_EXPAND_SZ.0,
        r"%SystemRoot%\explorer.exe %1",
    )
    .expect("simulate default restored");
    assert!(set_handler_at(&cmd_key, &bak_key, false, fake_exe).is_err());
    write_hkcu_string_typed(&cmd_key, Some("DelegateExecute"), REG_SZ.0, "")
        .expect("restore ours before retry");
    set_handler_at(&cmd_key, &bak_key, false, fake_exe).expect("resume partial disable");
    let restored = read_hkcu_string_exact(&cmd_key, None)
        .expect("read restored")
        .expect("present");
    assert_eq!(restored.kind, REG_EXPAND_SZ.0);
    assert_eq!(restored.data, r"%SystemRoot%\explorer.exe %1");
    assert_eq!(
        read_hkcu_string_exact(&cmd_key, Some("DelegateExecute"))
            .unwrap()
            .unwrap()
            .data,
        "{11dbb47c}"
    );

    // 5. Second disable without backup refuses destructive deletion.
    assert!(set_handler_at(&cmd_key, &bak_key, false, fake_exe).is_err());
    assert!(read_hkcu_string_exact(&cmd_key, None).unwrap().is_some());

    // 6. Initially absent default with pre-existing DelegateExecute preserves DelegateExecute.
    let _ = delete_hkcu_tree_strict(&root);
    write_hkcu_string_typed(&cmd_key, Some("DelegateExecute"), REG_SZ.0, "{orig-del}")
        .expect("seed delegate only");
    set_handler_at(&cmd_key, &bak_key, true, fake_exe).expect("enable 2");
    set_handler_at(&cmd_key, &bak_key, false, fake_exe).expect("disable 2");
    assert!(read_hkcu_string_exact(&cmd_key, None).unwrap().is_none());
    assert_eq!(
        read_hkcu_string_exact(&cmd_key, Some("DelegateExecute"))
            .unwrap()
            .unwrap()
            .data,
        "{orig-del}"
    );

    let _ = delete_hkcu_tree_strict(&root);
}
