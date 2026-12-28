use plugin_wasm::manifest::ManifestError;
use plugin_wasm::{Permission, PluginManifest};

const VALID: &str = r#"
[plugin]
id = "hello-osd"
name = "Hello OSD"
version = "0.1.0"
author = "A"
description = "d"
entry = "hello_osd.wasm"
permissions = ["osd", "playback.read", "osd"]
"#;

#[test]
fn parses_valid_manifest_and_dedups_permissions() {
    let m = PluginManifest::parse(VALID).unwrap();
    assert_eq!(m.id, "hello-osd");
    assert_eq!(m.name, "Hello OSD");
    assert_eq!(m.version, "0.1.0");
    assert_eq!(m.author, "A");
    assert_eq!(m.entry, "hello_osd.wasm");
    assert_eq!(m.permissions, vec![Permission::Osd, Permission::PlaybackRead]);
}

#[test]
fn optional_fields_default_to_empty() {
    let m = PluginManifest::parse(
        "[plugin]\nid = \"a\"\nname = \"A\"\nversion = \"1.2.3\"\nentry = \"a.wasm\"\n",
    )
    .unwrap();
    assert_eq!(m.author, "");
    assert_eq!(m.description, "");
    assert!(m.permissions.is_empty());
}

#[test]
fn missing_required_field_is_an_error() {
    let text = "[plugin]\nid = \"a\"\nversion = \"1.2.3\"\nentry = \"a.wasm\"\n";
    assert!(matches!(PluginManifest::parse(text), Err(ManifestError::Parse(_))));
}

#[test]
fn unknown_field_is_rejected() {
    let text = "[plugin]\nid = \"a\"\nname = \"A\"\nversion = \"1.2.3\"\nentry = \"a.wasm\"\nnetwork = true\n";
    assert!(matches!(PluginManifest::parse(text), Err(ManifestError::Parse(_))));
}

#[test]
fn unknown_permission_is_rejected() {
    let text = "[plugin]\nid = \"a\"\nname = \"A\"\nversion = \"1.2.3\"\nentry = \"a.wasm\"\npermissions = [\"filesystem\"]\n";
    assert_eq!(
        PluginManifest::parse(text),
        Err(ManifestError::UnknownPermission("filesystem".into()))
    );
}

#[test]
fn invalid_ids_are_rejected() {
    for bad in ["", "Has-Caps", "-leading", "with space", "dots.id", &"x".repeat(65)] {
        let text = format!("[plugin]\nid = \"{bad}\"\nname = \"A\"\nversion = \"1.2.3\"\nentry = \"a.wasm\"\n");
        assert!(
            matches!(PluginManifest::parse(&text), Err(ManifestError::InvalidId(_))),
            "id '{bad}' reddedilmeliydi"
        );
    }
}

#[test]
fn invalid_versions_are_rejected() {
    for bad in ["1.0", "1.0.0.0", "v1.0.0", "1..0", "a.b.c"] {
        let text = format!("[plugin]\nid = \"a\"\nname = \"A\"\nversion = \"{bad}\"\nentry = \"a.wasm\"\n");
        assert!(
            matches!(PluginManifest::parse(&text), Err(ManifestError::InvalidVersion(_))),
            "sürüm '{bad}' reddedilmeliydi"
        );
    }
}

#[test]
fn entry_must_be_relative_wasm_inside_plugin_dir() {
    for bad in ["../evil.wasm", "/abs/evil.wasm", "sub/../../x.wasm", "plugin.dll", "", "C:/x.wasm"] {
        let text = format!("[plugin]\nid = \"a\"\nname = \"A\"\nversion = \"1.2.3\"\nentry = \"{bad}\"\n");
        assert!(
            matches!(PluginManifest::parse(&text), Err(ManifestError::InvalidEntry(_))),
            "giriş '{bad}' reddedilmeliydi"
        );
    }
}

#[test]
fn empty_name_is_rejected() {
    let text = "[plugin]\nid = \"a\"\nname = \"  \"\nversion = \"1.2.3\"\nentry = \"a.wasm\"\n";
    assert_eq!(PluginManifest::parse(text), Err(ManifestError::EmptyField("name")));
}

#[test]
fn permission_names_round_trip() {
    for p in Permission::ALL {
        assert_eq!(Permission::from_name(p.name()), Some(p));
    }
}
