//! Dil genel bir durum olduğu için İngilizce denetimi ayrı süreçte (tek test) yapılır.

use i18n::Language;
use player_ui::{codecs, config, settings_catalog, shortcuts};

fn turkish_letters(text: &str) -> bool {
    text.chars().any(|c| "çğıöşüÇĞİÖŞÜ".contains(c))
}

#[test]
fn english_is_saved_and_covers_tables_and_errors() {
    let mut cfg = config::UiConfig::default();
    cfg.general.language = Language::English;
    let text = config::merge_into_document("", &cfg).unwrap();
    assert!(text.contains("language = \"english\""));
    assert_eq!(config::parse_ui_config(&text).unwrap().general.language, Language::English);

    i18n::set(Language::English);
    let mut shown: Vec<String> = Vec::new();
    shown.extend(shortcuts::ACTIONS.iter().map(|a| a.label.get().to_string()));
    shown.extend(settings_catalog::CATALOG.iter().map(|e| e.title.get().to_string()));
    shown.extend(settings_catalog::Category::ALL.iter().map(|c| c.label().get().to_string()));
    shown.push(codecs::outcome_label(&codec_manager::InstallOutcome::Cancelled).0);
    shown.push(player_core::CoreError::LibmpvNotFound { tried: "x".into() }.to_string());
    shown.push(plugin_wasm::PluginError::OutOfFuel.to_string());
    shown.push(plugin_legacy_bridge::BridgeError::UnknownModule(3).to_string());
    shown.push(codec_manager::CodecError::Cancelled.to_string());
    for s in &shown {
        assert!(!turkish_letters(s), "çevrilmemiş: {s}");
    }
    assert!(shown.contains(&"unknown module id: 3".to_string()));
}
