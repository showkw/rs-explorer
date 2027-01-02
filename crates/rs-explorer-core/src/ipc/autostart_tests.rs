use super::*;

#[test]
fn format_autostart_command_quotes_safely_and_enforces_260_utf16_limit() {
    assert_eq!(
        format_autostart_command(Path::new(r"C:\Apps\RS Explorer\rs-explorer.exe"), true),
        Some(r#""C:\Apps\RS Explorer\rs-explorer.exe" --background"#.to_string())
    );
    assert_eq!(
        format_autostart_command(Path::new(r"D:\工具箱\资源管理器\rs-explorer.exe"), true),
        Some(r#""D:\工具箱\资源管理器\rs-explorer.exe" --background"#.to_string())
    );
    assert_eq!(
        format_autostart_command(Path::new("rs-explorer.exe"), true),
        None
    );
    assert_eq!(
        format_autostart_command(Path::new(r"\\evil\share\rs-explorer.exe"), true),
        None
    );
    assert_eq!(
        format_autostart_command(Path::new(r#"C:\bad"dir\rs-explorer.exe"#), true),
        None
    );
    assert_eq!(
        format_autostart_command(Path::new("C:\\bad\npath\\rs-explorer.exe"), true),
        None
    );
    let deep = format!(r"C:\{}\rs-explorer.exe", "目录".repeat(130));
    assert_eq!(format_autostart_command(Path::new(&deep), true), None);
}

#[cfg(windows)]
#[test]
fn hkcu_autostart_enforces_strict_path_ownership_and_type_checks() {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let subkey = format!(
        r"Software\rs-explorer\AutostartUnitTest_{}",
        std::process::id()
    );
    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let w = to_wide(&self.0);
            // SAFETY: Cleans up only our isolated per-PID unit-test subkey.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())) };
        }
    }
    let _cleanup = Cleanup(subkey.clone());

    let fake_exe = Path::new(r"C:\Contoso Apps\rs-explorer.exe");
    let other_copy = Path::new(r"D:\Portable\rs-explorer.exe");
    write_hkcu_reg_sz(&subkey, "OtherApp", r#""C:\Other\app.exe""#).expect("seed sibling");

    // Another portable copy at a different full path MUST NOT be overwritten or deleted!
    write_hkcu_reg_sz(&subkey, RUN_VALUE_NAME, r#""D:\Portable\rs-explorer.exe""#)
        .expect("seed other copy");
    assert!(!query_autostart_status_at(&subkey, RUN_VALUE_NAME, fake_exe).expect("q1"));
    assert!(query_autostart_status_at(&subkey, RUN_VALUE_NAME, other_copy).expect("q2"));
    assert_eq!(
        set_autostart_at(&subkey, RUN_VALUE_NAME, true, fake_exe, true),
        Err(AutostartError::OwnershipConflict)
    );
    assert_eq!(
        set_autostart_at(&subkey, RUN_VALUE_NAME, false, fake_exe, false),
        Err(AutostartError::OwnershipConflict)
    );
    delete_hkcu_reg_value(&subkey, RUN_VALUE_NAME).expect("clear");

    // Non-string `REG_BINARY` value occupying `RSExplorer` MUST fail closed!
    {
        let sub_w = to_wide(&subkey);
        let val_w = to_wide(RUN_VALUE_NAME);
        let mut hkey = HKEY::default();
        // SAFETY: Seeds a `REG_BINARY` test value inside our isolated per-PID test subkey.
        unsafe {
            let _ = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_w.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            );
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                Some(0),
                REG_BINARY,
                Some(&[1u8, 2, 3, 4]),
            );
            let _ = RegCloseKey(hkey);
        }
    }
    assert_eq!(
        query_autostart_status_at(&subkey, RUN_VALUE_NAME, fake_exe),
        Err(AutostartError::OwnershipConflict)
    );
    assert_eq!(
        set_autostart_at(&subkey, RUN_VALUE_NAME, true, fake_exe, true),
        Err(AutostartError::OwnershipConflict)
    );
    delete_hkcu_reg_value(&subkey, RUN_VALUE_NAME).expect("clear binary");

    set_autostart_at(&subkey, RUN_VALUE_NAME, true, fake_exe, true).expect("enable");
    assert!(query_autostart_status_at(&subkey, RUN_VALUE_NAME, fake_exe).expect("q3"));
    assert!(sync_autostart_flag_at(&subkey, RUN_VALUE_NAME, fake_exe, false).expect("sync flag"));
    assert_eq!(
        read_hkcu_reg_sz_strict(&subkey, RUN_VALUE_NAME)
            .expect("read")
            .as_deref(),
        Some(r#""C:\Contoso Apps\rs-explorer.exe""#)
    );

    set_autostart_at(&subkey, RUN_VALUE_NAME, false, fake_exe, false).expect("disable");
    assert!(!query_autostart_status_at(&subkey, RUN_VALUE_NAME, fake_exe).expect("q4"));
    assert!(!sync_autostart_flag_at(&subkey, RUN_VALUE_NAME, fake_exe, true).expect("no recreate"));
    assert_eq!(
        read_hkcu_reg_sz_strict(&subkey, "OtherApp")
            .expect("read sibling")
            .as_deref(),
        Some(r#""C:\Other\app.exe""#)
    );

    // Strict FIFO autostart worker preserves rapid toggle ordering.
    let order = std::sync::Arc::new(Mutex::new(Vec::new()));
    let mut rxs = Vec::new();
    for step in 0..4u8 {
        let log = std::sync::Arc::clone(&order);
        rxs.push(enqueue_autostart_job(move || {
            log.lock().unwrap().push(step);
            step
        }));
    }
    let got: Vec<u8> = rxs.into_iter().map(|rx| rx.recv().unwrap()).collect();
    assert_eq!(got, vec![0, 1, 2, 3]);
    assert_eq!(*order.lock().unwrap(), vec![0, 1, 2, 3]);
}
