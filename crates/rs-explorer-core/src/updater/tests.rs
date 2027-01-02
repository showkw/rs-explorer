use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[test]
fn semver_parses_prefixes_prereleases_and_build_metadata() {
    assert_eq!(
        parse_semver("v0.2.0"),
        Some(SemVer {
            major: 0,
            minor: 2,
            patch: 0,
            pre: None,
        })
    );
    assert_eq!(
        parse_semver("V1.4.9-rc.1+20260101"),
        Some(SemVer {
            major: 1,
            minor: 4,
            patch: 9,
            pre: Some("rc.1".to_string()),
        })
    );
    assert_eq!(parse_semver("0.1.0-beta.2"), parse_semver("v0.1.0-beta.2"));

    assert_eq!(parse_semver(""), None);
    assert_eq!(parse_semver("vv1.0.0"), None);
    assert_eq!(parse_semver("1.2"), None);
    assert_eq!(parse_semver("1.2.3.4"), None);
    assert_eq!(parse_semver("01.2.3"), None);
    assert_eq!(parse_semver("1.0.0-"), None);
    assert_eq!(parse_semver("1.0.0-rc.01"), None);
    assert_eq!(parse_semver("1.0.0-alpha..1"), None);
    assert_eq!(parse_semver("1.0.0+"), None);
}

#[test]
fn semver_ordering_follows_semver_2_spec_for_prereleases() {
    let v_old = parse_semver("0.1.9").expect("valid");
    let v_alpha = parse_semver("0.2.0-alpha").expect("valid");
    let v_alpha1 = parse_semver("0.2.0-alpha.1").expect("valid");
    let v_num = parse_semver("0.2.0-1").expect("valid");
    let v_rc1 = parse_semver("0.2.0-rc.1").expect("valid");
    let v_rc2 = parse_semver("0.2.0-rc.2").expect("valid");
    let v_rc10 = parse_semver("0.2.0-rc.10").expect("valid");
    let v_stable = parse_semver("0.2.0").expect("valid");

    assert!(v_old < v_num);
    assert!(v_num < v_alpha);
    assert!(v_alpha < v_alpha1);
    assert!(v_alpha1 < v_rc1);
    assert!(v_rc1 < v_rc2);
    assert!(v_rc2 < v_rc10);
    assert!(v_rc10 < v_stable);

    assert!(is_newer_version("0.1.9", "0.2.0-rc.1"));
    assert!(is_newer_version("0.2.0-rc.1", "0.2.0"));
    assert!(is_newer_version("0.2.0-rc.2", "0.2.0-rc.10"));
    assert!(!is_newer_version("0.2.0", "0.2.0-rc.1"));
    assert!(!is_newer_version("0.2.0", "0.2.0"));
    assert!(!is_newer_version("0.2.0", "invalid"));
}

#[test]
fn parses_valid_github_release_json_with_assets() {
    let payload = r#"{
        "tag_name": "v1.0.0",
        "name": "rs-explorer 1.0.0",
        "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v1.0.0",
        "published_at": "2027-01-02T12:00:00Z",
        "body": "Highlights:\r\n- OTA updates\r\n- MSI + Inno installers",
        "draft": false,
        "assets": [
            {
                "name": "rs-explorer-v1.0.0-x64-setup.exe",
                "browser_download_url": "https://github.com/showkw/rs-explorer/releases/download/v1.0.0/rs-explorer-v1.0.0-x64-setup.exe",
                "size": 10485760
            },
            {
                "name": "rs-explorer-v1.0.0-x64.msi",
                "browser_download_url": "https://github.com/showkw/rs-explorer/releases/download/v1.0.0/rs-explorer-v1.0.0-x64.msi",
                "size": 11534336
            },
            {
                "name": "rs-explorer-v1.0.0-x64-portable.exe",
                "browser_download_url": "https://github.com/showkw/rs-explorer/releases/download/v1.0.0/rs-explorer-v1.0.0-x64-portable.exe",
                "size": 9437184
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/showkw/rs-explorer/releases/download/v1.0.0/SHA256SUMS.txt",
                "size": 1024
            }
        ]
    }"#;

    let info = parse_github_release_json(payload).expect("valid release JSON");
    assert_eq!(info.tag_name, "v1.0.0");
    assert_eq!(info.assets.len(), 4);
    assert_eq!(
        select_ota_asset(&info.assets, "v1.0.0", "x64", InstallMode::SetupExe)
            .map(|(a, k)| (&a.name[..], k)),
        Some(("rs-explorer-v1.0.0-x64-setup.exe", OtaPackageKind::SetupExe))
    );
    assert_eq!(
        select_ota_asset(&info.assets, "v1.0.0", "x64", InstallMode::Msi)
            .map(|(a, k)| (&a.name[..], k)),
        Some(("rs-explorer-v1.0.0-x64.msi", OtaPackageKind::Msi))
    );
    assert_eq!(
        select_ota_asset(&info.assets, "v1.0.0", "x64", InstallMode::Portable)
            .map(|(a, k)| (&a.name[..], k)),
        Some((
            "rs-explorer-v1.0.0-x64-portable.exe",
            OtaPackageKind::PortableExe
        ))
    );
    assert!(select_ota_asset(&info.assets, "v1.0.0", "arm64", InstallMode::Msi).is_none());
    // Cross-release mix-and-match defense: v9.9.9 MUST reject v1.0.0 assets & manifests!
    assert!(select_ota_asset(&info.assets, "v9.9.9", "x64", InstallMode::Msi).is_none());
    assert!(find_checksums_asset(&info.assets, "v9.9.9").is_none());
    assert_eq!(
        find_checksums_asset(&info.assets, "v1.0.0").map(|a| a.name.as_str()),
        Some("SHA256SUMS.txt")
    );
}

#[test]
fn rejects_untrusted_release_or_asset_urls_and_drafts() {
    let bad_urls = [
        "https://evil.example/showkw/rs-explorer/releases/tag/v1.0.0",
        "http://github.com/showkw/rs-explorer/releases/tag/v1.0.0",
        "https://github.com.evil.example/showkw/rs-explorer/releases/tag/v1.0.0",
        "https://github.com/showkw/rs-explorer-fork/releases/tag/v1.0.0",
        "https://github.com/showkw/rs-explorer/../../attacker/repo/releases/tag/v1.0.0",
        "https://github.com/showkw/rs-explorer/releases/tag/v1.0.0\\evil",
        "https://github.com/showkw/rs-explorer/@evil.example",
    ];
    for url in bad_urls {
        let payload = serde_json::json!({
            "tag_name": "v1.0.0",
            "html_url": url,
            "body": "spoof"
        })
        .to_string();
        assert!(parse_github_release_json(&payload).is_err());
    }

    let spoofed_asset = r#"{
        "tag_name": "v1.0.0",
        "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v1.0.0",
        "assets": [{
            "name": "rs-explorer-v1.0.0-x64.msi",
            "browser_download_url": "https://evil.example/rs-explorer-v1.0.0-x64.msi",
            "size": 100
        }]
    }"#;
    assert!(parse_github_release_json(spoofed_asset).is_err());

    let bad_filename = r#"{
        "tag_name": "v1.0.0",
        "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v1.0.0",
        "assets": [{
            "name": "..\\evil.exe",
            "browser_download_url": "https://github.com/showkw/rs-explorer/releases/download/v1.0.0/evil.exe",
            "size": 100
        }]
    }"#;
    assert!(parse_github_release_json(bad_filename).is_err());
}

#[test]
fn redirect_host_allowlist_blocks_downgrades_and_foreign_hosts() {
    let ok_urls = [
        "https://github.com/showkw/rs-explorer/releases/download/v1.0.0/SHA256SUMS.txt",
        "https://objects.githubusercontent.com/github-production-release-asset-2e65be/123?sig=abc%2F1",
        "https://release-assets.githubusercontent.com/path/file.msi?sv=2020&se=2027",
    ];
    for url in ok_urls {
        assert!(
            winhttp::parse_allowed_https_url(url).is_ok(),
            "must allow: {url}"
        );
    }

    let blocked_urls = [
        "http://github.com/showkw/rs-explorer/releases/download/v1.0.0/SHA256SUMS.txt",
        "https://evil.example/file.exe",
        "https://github.com.evil.example/file.exe",
        "https://github.com:8443/showkw/rs-explorer/file.exe",
        "https://user@github.com/showkw/rs-explorer/file.exe",
        "https://objects.githubusercontent.com/../escape/file.exe",
        "https://objects.githubusercontent.com/%2e%2e/escape/file.exe",
        "https://github.com/showkw/rs-explorer/file.exe#frag",
    ];
    for url in blocked_urls {
        assert!(
            winhttp::parse_allowed_https_url(url).is_err(),
            "must reject: {url}"
        );
    }

    let cur = winhttp::parse_allowed_https_url(ok_urls[0]).expect("base");
    assert!(winhttp::resolve_redirect_url(&cur, "//evil.example/x").is_err());
    assert!(winhttp::resolve_redirect_url(&cur, "https://evil.example/x").is_err());
    assert_eq!(
        winhttp::resolve_redirect_url(&cur, "/showkw/rs-explorer/releases/download/v1.0.0/a.msi")
            .expect("relative same-host")
            .host,
        "github.com"
    );
}

#[test]
fn detects_install_mode_strictly_by_isolated_install_dirs() {
    let msi_dir = PathBuf::from(r"C:\Users\Contoso\AppData\Local\RS File Explorer");
    let setup_dir = PathBuf::from(r"C:\Users\Contoso\AppData\Local\Programs\RS File Explorer");
    let msi_exe = msi_dir.join("rs-explorer.exe");
    let setup_exe = setup_dir.join("rs-explorer.exe");
    let portable_exe = PathBuf::from(r"D:\Portable\rs-explorer.exe");

    assert_eq!(
        detect_install_mode_with_dirs(&msi_exe, Some(&msi_dir), Some(&setup_dir)),
        InstallMode::Msi
    );
    assert_eq!(
        detect_install_mode_with_dirs(&setup_exe, Some(&msi_dir), Some(&setup_dir)),
        InstallMode::SetupExe
    );
    // Portable copy outside InstallDir MUST stay Portable even when both installers exist.
    assert_eq!(
        detect_install_mode_with_dirs(&portable_exe, Some(&msi_dir), Some(&setup_dir)),
        InstallMode::Portable
    );
    #[cfg(windows)]
    {
        assert!(is_local_disk_path_clean(Path::new(
            r"C:\Users\Contoso\a.exe"
        )));
        assert!(!is_local_disk_path_clean(Path::new(
            r"\\attacker\share\a.exe"
        )));
        assert!(!is_local_disk_path_clean(Path::new(
            r"C:\Users\..\evil\a.exe"
        )));
    }
}

#[test]
fn evaluates_update_transitions_and_enforces_anti_rollback() {
    let release = parse_github_release_json(
        r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v0.2.0",
            "body": "Release notes"
        }"#,
    )
    .expect("valid release");

    assert_eq!(
        evaluate_release("0.1.0", release.clone()).expect("eval"),
        UpdateCheckResult::UpdateAvailable(release.clone())
    );
    assert_eq!(
        evaluate_release("0.3.0", release.clone()).expect("eval"),
        UpdateCheckResult::UpToDate {
            current: "0.3.0".to_string(),
            latest: "0.2.0".to_string(),
        }
    );

    // Anti-rollback blocks OTA download before touching the network.
    let cancel = AtomicBool::new(false);
    let err = download_and_verify_ota_package("0.2.0", &release, &cancel, |_| {})
        .expect_err("equal version must be rejected");
    assert!(matches!(err, OtaError::InvalidRelease(_)));
    assert_eq!(
        process_http_response("0.1.0", 404, "").expect("404"),
        UpdateCheckResult::NoReleasesYet
    );
    assert!(process_http_response("0.1.0", 503, "").is_err());
}

#[test]
fn user_agent_and_filename_sanitizers_reject_unsafe_inputs() {
    assert_eq!(winhttp::format_user_agent("1.0.0"), "rs-explorer/1.0.0");
    assert_eq!(
        winhttp::format_user_agent("1.0.0\r\nX-Injected: 1"),
        "rs-explorer/1.0.0X-Injected1"
    );
    assert!(is_safe_asset_filename("rs-explorer-v1.0.0-x64.msi"));
    assert!(!is_safe_asset_filename("CON.exe"));
    assert!(!is_safe_asset_filename("../evil.exe"));
    assert!(!is_safe_asset_filename("bad name.exe"));
    assert!(sanitize_tag_dir_name("v1.0.0").is_ok());
    assert!(sanitize_tag_dir_name("../v1.0.0").is_err());
}
