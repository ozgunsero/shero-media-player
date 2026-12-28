mod common;

use std::fs;

use plugin_wasm::manager::{PluginManager, PluginStatus};
use plugin_wasm::{PluginError, SandboxConfig};

use common::{mock_host, write_plugin};

const OSD_INIT: &str = r#"
(module
  (import "shero" "osd_show" (func $osd (param i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "loaded")
  (func (export "shero_plugin_init") (result i32)
    (drop (call $osd (i32.const 0) (i32.const 6)))
    (i32.const 0)))
"#;

const TRAP_ON_TIMER: &str = r#"
(module
  (import "shero" "timer_every" (func $timer (param i64 i32) (result i32)))
  (func (export "shero_plugin_init") (result i32)
    (drop (call $timer (i64.const 100) (i32.const 1)))
    (i32.const 0))
  (func (export "shero_on_timer") (param i32)
    unreachable))
"#;

#[test]
fn manager_loads_valid_plugins_and_reports_broken_ones() {
    let root = tempfile::tempdir().unwrap();
    let plugins = root.path().join("plugins");
    write_plugin(&plugins, "ok-plugin", &["osd"], OSD_INIT);
    // Bozuk: geçersiz manifest
    let broken = plugins.join("broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("plugin.toml"), "not = [valid").unwrap();
    // Bozuk: wasm derlenemez
    let bad_wasm = write_plugin(&plugins, "bad-wasm", &["osd"], OSD_INIT);
    fs::write(bad_wasm.join("bad-wasm.wasm"), b"garbage").unwrap();

    let (host, shared) = mock_host();
    let mut mgr = PluginManager::new(&plugins, root.path().join("state.json"), shared, SandboxConfig::default()).unwrap();

    let report = mgr.scan();
    assert_eq!(report.discovery_errors.len(), 1);
    assert_eq!(report.plugins.len(), 2);

    let failures = mgr.load_enabled(0);
    assert_eq!(failures.len(), 1, "failures: {failures:?}");
    assert_eq!(failures[0].0, "bad-wasm");
    assert!(matches!(failures[0].1, PluginError::Wasm(_)));

    assert!(mgr.is_loaded("ok-plugin"));
    assert_eq!(host.lock().unwrap().osd_messages, vec!["loaded".to_string()]);

    let report = mgr.scan();
    let bad = report.plugins.iter().find(|p| p.id == "bad-wasm").unwrap();
    assert!(matches!(bad.status, PluginStatus::Error(_)));
    let ok = report.plugins.iter().find(|p| p.id == "ok-plugin").unwrap();
    assert_eq!(ok.status, PluginStatus::Loaded);
}

#[test]
fn disabled_state_persists_and_prevents_loading() {
    let root = tempfile::tempdir().unwrap();
    let plugins = root.path().join("plugins");
    let state = root.path().join("state").join("plugins.json");
    write_plugin(&plugins, "toggle", &["osd"], OSD_INIT);

    {
        let (host, shared) = mock_host();
        let mut mgr = PluginManager::new(&plugins, &state, shared, SandboxConfig::default()).unwrap();
        mgr.set_enabled("toggle", false, 0).unwrap();
        assert!(mgr.load_enabled(0).is_empty());
        assert!(!mgr.is_loaded("toggle"));
        assert!(host.lock().unwrap().osd_messages.is_empty());
    }

    // Yeni bir yönetici aynı durumu okumalı.
    {
        let (host, shared) = mock_host();
        let mut mgr = PluginManager::new(&plugins, &state, shared, SandboxConfig::default()).unwrap();
        let info = &mgr.scan().plugins[0];
        assert!(!info.enabled);
        assert_eq!(info.status, PluginStatus::Disabled);
        assert!(mgr.load_enabled(0).is_empty());
        assert!(host.lock().unwrap().osd_messages.is_empty());

        mgr.set_enabled("toggle", true, 0).unwrap();
        assert!(mgr.is_loaded("toggle"));
        assert_eq!(host.lock().unwrap().osd_messages, vec!["loaded".to_string()]);
    }
}

#[test]
fn install_and_uninstall_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let plugins = root.path().join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    let source = root.path().join("src-pkg");
    write_plugin(root.path(), "src-pkg", &["osd"], OSD_INIT);
    // write_plugin dizin adını id olarak kullanmıyor; manifest id'si "src-pkg".
    let (host, shared) = mock_host();
    let mut mgr = PluginManager::new(&plugins, root.path().join("state.json"), shared, SandboxConfig::default()).unwrap();

    let id = mgr.install(&source, 0).unwrap();
    assert_eq!(id, "src-pkg");
    assert!(plugins.join("src-pkg").join("plugin.toml").exists());
    assert!(mgr.is_loaded("src-pkg"));
    assert_eq!(host.lock().unwrap().osd_messages.len(), 1);

    assert!(matches!(mgr.install(&source, 0), Err(PluginError::AlreadyInstalled(_))));

    mgr.uninstall("src-pkg").unwrap();
    assert!(!plugins.join("src-pkg").exists());
    assert!(!mgr.is_loaded("src-pkg"));
    assert!(matches!(mgr.uninstall("src-pkg"), Err(PluginError::NotFound(_))));
    assert!(mgr.scan().plugins.is_empty());
}

#[test]
fn install_rejects_invalid_package_without_touching_plugins_dir() {
    let root = tempfile::tempdir().unwrap();
    let plugins = root.path().join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    let source = root.path().join("bad-pkg");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("plugin.toml"), "[plugin]\nid = \"bad-pkg\"\nname = \"x\"\nversion = \"1.0.0\"\nentry = \"missing.wasm\"\n").unwrap();

    let (_, shared) = mock_host();
    let mut mgr = PluginManager::new(&plugins, root.path().join("state.json"), shared, SandboxConfig::default()).unwrap();
    assert!(mgr.install(&source, 0).is_err());
    assert_eq!(fs::read_dir(&plugins).unwrap().count(), 0);
}

#[test]
fn runtime_failure_evicts_only_the_failing_plugin() {
    let root = tempfile::tempdir().unwrap();
    let plugins = root.path().join("plugins");
    write_plugin(&plugins, "trapper", &["timer"], TRAP_ON_TIMER);
    write_plugin(&plugins, "healthy", &["osd"], OSD_INIT);

    let (host, shared) = mock_host();
    let mut mgr = PluginManager::new(&plugins, root.path().join("state.json"), shared, SandboxConfig::default()).unwrap();
    assert!(mgr.load_enabled(0).is_empty());

    let failures = mgr.tick(100);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, "trapper");
    assert!(!mgr.is_loaded("trapper"));
    assert!(mgr.is_loaded("healthy"));
    assert!(matches!(
        mgr.scan().plugins.iter().find(|p| p.id == "trapper").unwrap().status,
        PluginStatus::Error(_)
    ));
    // Sağlıklı eklenti hâlâ OSD üretebilir (init bir kez çalıştı).
    assert_eq!(host.lock().unwrap().osd_messages.len(), 1);
}

#[test]
fn corrupt_state_file_is_backed_up_and_ignored() {
    let root = tempfile::tempdir().unwrap();
    let plugins = root.path().join("plugins");
    write_plugin(&plugins, "p", &["osd"], OSD_INIT);
    let state = root.path().join("state.json");
    fs::write(&state, "{ bozuk").unwrap();

    let (_, shared) = mock_host();
    let mut mgr = PluginManager::new(&plugins, &state, shared, SandboxConfig::default()).unwrap();
    assert!(mgr.load_enabled(0).is_empty());
    assert!(mgr.is_loaded("p"));
    assert!(root.path().join("state.json.bak").exists());
}
