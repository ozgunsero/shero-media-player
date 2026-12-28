#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use plugin_wasm::{MockHost, PluginManifest, SharedHost};

/// Workspace kökündeki `plugins/` dizini.
pub fn repo_plugins_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins")
}

/// Verilen id ve izinlerle bir manifest üretir.
pub fn manifest(id: &str, perms: &[&str]) -> PluginManifest {
    let perm_list = perms
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "[plugin]\nid = \"{id}\"\nname = \"Test {id}\"\nversion = \"1.0.0\"\nauthor = \"tester\"\nentry = \"{id}.wasm\"\npermissions = [{perm_list}]\n"
    );
    PluginManifest::parse(&text).expect("test manifesti geçerli olmalı")
}

/// Paylaşılan bir MockHost ve onu `SharedHost` olarak veren tutamaç.
pub fn mock_host() -> (Arc<Mutex<MockHost>>, SharedHost) {
    let concrete = Arc::new(Mutex::new(MockHost::new()));
    let shared: SharedHost = concrete.clone();
    (concrete, shared)
}

/// `dir/<id>/` altına plugin.toml ve WAT kaynağından derlenmiş `<id>.wasm` yazar.
pub fn write_plugin(root: &Path, id: &str, perms: &[&str], wat_src: &str) -> PathBuf {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    let perm_list = perms
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let toml = format!(
        "[plugin]\nid = \"{id}\"\nname = \"Test {id}\"\nversion = \"1.0.0\"\nauthor = \"tester\"\nentry = \"{id}.wasm\"\npermissions = [{perm_list}]\n"
    );
    fs::write(dir.join("plugin.toml"), toml).unwrap();
    let bytes = wat::parse_str(wat_src).expect("test WAT derlenmeli");
    fs::write(dir.join(format!("{id}.wasm")), bytes).unwrap();
    dir
}
