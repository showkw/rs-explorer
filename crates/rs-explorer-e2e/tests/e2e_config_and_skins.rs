use std::fs;
use std::time::{Duration, Instant};

use rs_explorer_core::config::{AppConfig, ThemePreference, load_config_from};
use rs_explorer_core::loader::{DirectoryLoader, LoadEvent};
use rs_explorer_core::skin::{
    DEFAULT_SKIN_ID, load_all_skins, parse_hex_rgba, windows11_native_skin,
};
use rs_explorer_core::sort::{SortColumn, SortDirection};
use tempfile::tempdir;

/// E2E #6: Background coalesced atomic config writes, BSOD corruption `.bak` auto-recovery,
/// and hot-loadable replaceable JSON skin engine (defaults, template export, override, bad JSON skip).
#[test]
fn e2e_async_atomic_config_recovery_and_replaceable_skins() {
    let dir = tempdir().expect("tempdir");
    let cfg_path = dir.path().join("config.json");
    let themes_dir = dir.path().join("themes");

    let loader = DirectoryLoader::spawn();

    // 1. Burst background config saves coalesce cleanly without blocking caller.
    let first = AppConfig {
        show_hidden: true,
        sort_column: SortColumn::Modified,
        sort_direction: SortDirection::Desc,
        theme: ThemePreference::Dark,
        skin_id: "fluent-ocean".to_string(),
        ..Default::default()
    };
    loader.request_save_config(cfg_path.clone(), first);

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && !cfg_path.exists() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        cfg_path.exists(),
        "background save must materialize config.json"
    );

    // Second save guarantees `.bak` backup holds the previous valid JSON.
    let second = AppConfig {
        window_width: 1400.0,
        show_hidden: true,
        skin_id: "windows-crisp".to_string(),
        ..Default::default()
    };
    loader.request_save_config(cfg_path.clone(), second);

    let bak_path = dir.path().join("config.json.bak");
    let deadline2 = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline2
        && (!bak_path.exists() || (load_config_from(&cfg_path).window_width - 1400.0).abs() > 0.1)
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        bak_path.exists(),
        "second save must create .bak recovery snapshot"
    );
    assert_eq!(load_config_from(&cfg_path).window_width, 1400.0);

    // Simulate power loss truncating primary config -> automatic recovery from `.bak`.
    fs::write(&cfg_path, b"{\"broken\": ").expect("corrupt primary config");
    let recovered = load_config_from(&cfg_path);
    assert!(recovered.show_hidden);
    assert_eq!(recovered.skin_id, "fluent-ocean");

    // 2. Async skins reload exports example template and discovers custom/override skins while
    // skipping malformed JSON safely.
    fs::create_dir_all(&themes_dir).expect("mkdir themes");
    fs::write(themes_dir.join("broken.json"), b"{not valid json").expect("write broken skin");

    let mut custom = windows11_native_skin();
    custom.id = "e2e-cyber-amber".to_string();
    custom.name = "E2E 琥珀主题".to_string();
    custom.dark.accent = "#FFB000FF".to_string();
    fs::write(
        themes_dir.join("cyber.json"),
        serde_json::to_vec_pretty(&custom).expect("serialize custom"),
    )
    .expect("write custom skin");

    let mut override_builtin = windows11_native_skin();
    override_builtin.name = "Windows 11 定制覆写版".to_string();
    fs::write(
        themes_dir.join("override_default.json"),
        serde_json::to_vec_pretty(&override_builtin).expect("serialize override"),
    )
    .expect("write override skin");

    loader.request_skins_reload(themes_dir.clone());
    let mut received_skins = None;
    let deadline3 = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline3 && received_skins.is_none() {
        if let Ok(LoadEvent::SkinsUpdated(list)) =
            loader.receiver().recv_timeout(Duration::from_millis(150))
        {
            received_skins = Some(list);
        }
    }

    let skins = received_skins.expect("loader must emit SkinsUpdated");
    assert!(
        themes_dir.join("windows11-native.example.json").is_file(),
        "reload must export reference skin template"
    );
    assert!(
        skins
            .iter()
            .any(|s| s.id == "e2e-cyber-amber" && s.name == "E2E 琥珀主题")
    );
    assert!(
        skins
            .iter()
            .any(|s| s.id == DEFAULT_SKIN_ID && s.name == "Windows 11 定制覆写版"),
        "external skin with matching id must override built-in skin"
    );
    assert_eq!(parse_hex_rgba("#FFB000FF", 0), 0xFFB0_00FF);
    assert_eq!(load_all_skins(&themes_dir).len(), skins.len());
}

#[test]
fn e2e_ota_and_star_prompt_config_roundtrip_and_compat() {
    use rs_explorer_core::config::{
        STAR_PROMPT_FIRST_LAUNCH, STAR_PROMPT_SNOOZE_LAUNCHES, save_config_to,
    };
    use rs_explorer_core::ipc::parse_startup_args_ext;

    let tmp = tempfile::tempdir().expect("tempdir");
    let cfg_path = tmp.path().join("config.json");

    // 1. Legacy v0.1.0 config lacking new OTA/Star fields must deserialize with safe defaults.
    fs::write(
        &cfg_path,
        r#"{"show_hidden": true, "window_width": 1280.0}"#,
    )
    .expect("write legacy");
    let mut cfg = load_config_from(&cfg_path);
    assert!(cfg.show_hidden);
    assert!(cfg.auto_check_updates);
    assert_eq!(cfg.launch_count, 0);
    assert!(!cfg.star_prompt_dismissed);
    assert!(!cfg.should_show_star_prompt(true));

    // 2. Launch count, Star prompt threshold, snooze, permanent dismiss, and skipped version persist.
    cfg.launch_count = STAR_PROMPT_FIRST_LAUNCH;
    assert!(cfg.should_show_star_prompt(true));
    assert!(!cfg.should_show_star_prompt(false));

    cfg.snooze_star_prompt();
    assert!(!cfg.should_show_star_prompt(true));
    cfg.launch_count = STAR_PROMPT_FIRST_LAUNCH + STAR_PROMPT_SNOOZE_LAUNCHES;
    assert!(cfg.should_show_star_prompt(true));

    cfg.dismiss_star_prompt();
    cfg.auto_check_updates = false;
    cfg.skipped_update_version = Some("v1.0.1".to_string());
    save_config_to(&cfg_path, &cfg).expect("save updated");

    let reloaded = load_config_from(&cfg_path);
    assert!(!reloaded.auto_check_updates);
    assert_eq!(reloaded.skipped_update_version.as_deref(), Some("v1.0.1"));
    assert!(reloaded.star_prompt_dismissed);
    assert!(!reloaded.should_show_star_prompt(true));

    // 3. Post-OTA wait flag parses verified (pid, creation_filetime) cleanly and rejects bare PIDs.
    let parsed =
        parse_startup_args_ext(["rs-explorer.exe", "--post-ota-wait=4242:133800000000000000"]);
    assert_eq!(parsed.post_ota_wait, Some((4242, 133_800_000_000_000_000)));
    assert!(parsed.initial_path.is_none());
    let bare = parse_startup_args_ext(["rs-explorer.exe", "--post-ota-wait=4242"]);
    assert_eq!(bare.post_ota_wait, None);
}
