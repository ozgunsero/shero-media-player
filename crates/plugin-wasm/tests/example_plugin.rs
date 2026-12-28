mod common;

/// Commit edilmiş `hello_osd.wasm`, kaynak `hello_osd.wat` ile aynı olmalı.
#[test]
fn committed_hello_osd_wasm_matches_its_wat_source() {
    let dir = common::repo_plugins_dir().join("hello-osd");
    let wat_src = std::fs::read(dir.join("src/hello_osd.wat")).unwrap();
    let expected = wat::parse_bytes(&wat_src).unwrap();
    let committed = std::fs::read(dir.join("hello_osd.wasm")).unwrap();
    assert_eq!(committed.as_slice(), expected.as_ref(), "hello_osd.wasm yeniden derlenmeli: cargo run -p plugin-wasm --example build_wat -- plugins/hello-osd/src/hello_osd.wat plugins/hello-osd/hello_osd.wasm");
}

#[test]
fn template_manifest_is_valid_when_copied() {
    let text = std::fs::read_to_string(common::repo_plugins_dir().join("_template/plugin.toml")).unwrap();
    plugin_wasm::PluginManifest::parse(&text).expect("şablon manifest'i geçerli olmalı");
}

#[test]
fn hello_osd_manifest_is_valid() {
    let text = std::fs::read_to_string(common::repo_plugins_dir().join("hello-osd/plugin.toml")).unwrap();
    let m = plugin_wasm::PluginManifest::parse(&text).unwrap();
    assert_eq!(m.id, "hello-osd");
    assert_eq!(m.permissions, vec![plugin_wasm::Permission::Osd]);
}
