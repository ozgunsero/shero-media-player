mod common;

use plugin_wasm::registry::{discover, PluginStateFile};

#[test]
fn broken_plugin_is_reported_and_valid_ones_still_found() {
    let root = tempfile::tempdir().unwrap();
    common::write_plugin(root.path(), "good", &["osd"], "(module)");

    // Bozuk manifest
    let bad = root.path().join("bad-toml");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("plugin.toml"), "[plugin\nid = ").unwrap();

    // Giriş dosyası eksik
    let missing = root.path().join("missing-entry");
    std::fs::create_dir_all(&missing).unwrap();
    std::fs::write(
        missing.join("plugin.toml"),
        "[plugin]\nid = \"missing-entry\"\nname = \"M\"\nversion = \"1.0.0\"\nentry = \"x.wasm\"\n",
    )
    .unwrap();

    // Şablon ve gizli dizinler atlanmalı
    common::write_plugin(root.path(), "_template", &[], "(module)");

    let d = discover(root.path());
    let ids: Vec<&str> = d.plugins.iter().map(|p| p.manifest.id.as_str()).collect();
    assert_eq!(ids, vec!["good"]);
    assert_eq!(d.errors.len(), 2, "errors: {:?}", d.errors);
    assert!(d.errors.iter().any(|e| e.message.contains("giriş dosyası")));
    assert!(d.errors.iter().any(|e| e.dir.ends_with("bad-toml")));
}

#[test]
fn duplicate_ids_keep_first_and_report_second() {
    let root = tempfile::tempdir().unwrap();
    common::write_plugin(root.path(), "a-dir", &[], "(module)");
    // Aynı id, farklı dizin adı
    let dup = root.path().join("b-dir");
    std::fs::create_dir_all(&dup).unwrap();
    std::fs::write(
        dup.join("plugin.toml"),
        "[plugin]\nid = \"a-dir\"\nname = \"Dup\"\nversion = \"1.0.0\"\nentry = \"a-dir.wasm\"\n",
    )
    .unwrap();
    std::fs::write(dup.join("a-dir.wasm"), b"\0asm").unwrap();

    let d = discover(root.path());
    assert_eq!(d.plugins.len(), 1);
    assert_eq!(d.errors.len(), 1);
    assert!(d.errors[0].message.contains("yinelenen"));
}

#[test]
fn missing_plugins_dir_yields_empty_discovery() {
    let root = tempfile::tempdir().unwrap();
    let d = discover(&root.path().join("nope"));
    assert!(d.plugins.is_empty() && d.errors.is_empty());
}

#[test]
fn state_file_round_trips_and_defaults_to_enabled() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state.json");
    let mut st = PluginStateFile::load(&path).unwrap();
    assert!(st.is_enabled("anything"));
    st.set_enabled("x", false);
    st.save(&path).unwrap();

    let reloaded = PluginStateFile::load(&path).unwrap();
    assert!(!reloaded.is_enabled("x"));
    assert!(reloaded.is_enabled("y"));
}
