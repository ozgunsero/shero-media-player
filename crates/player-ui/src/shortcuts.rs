//! Klavye kısayolu eşlemesi: eylem listesi, varsayılanlar ve metin ayrıştırma.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub default_key: &'static str,
}

pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec { id: "play_pause", label: "Oynat / Duraklat", default_key: "Space" },
    ActionSpec { id: "stop", label: "Durdur", default_key: "S" },
    ActionSpec { id: "seek_back", label: "5 sn geri", default_key: "Left" },
    ActionSpec { id: "seek_forward", label: "5 sn ileri", default_key: "Right" },
    ActionSpec { id: "seek_back_long", label: "30 sn geri", default_key: "Shift+Left" },
    ActionSpec { id: "seek_forward_long", label: "30 sn ileri", default_key: "Shift+Right" },
    ActionSpec { id: "volume_up", label: "Ses artır", default_key: "Up" },
    ActionSpec { id: "volume_down", label: "Ses azalt", default_key: "Down" },
    ActionSpec { id: "mute", label: "Sessiz", default_key: "M" },
    ActionSpec { id: "speed_up", label: "Hız artır", default_key: "]" },
    ActionSpec { id: "speed_down", label: "Hız azalt", default_key: "[" },
    ActionSpec { id: "speed_reset", label: "Hızı sıfırla", default_key: "Backspace" },
    ActionSpec { id: "frame_step", label: "Kare ileri", default_key: "." },
    ActionSpec { id: "frame_back", label: "Kare geri", default_key: "," },
    ActionSpec { id: "ab_loop", label: "A-B döngü noktası", default_key: "L" },
    ActionSpec { id: "screenshot", label: "Ekran görüntüsü", default_key: "Ctrl+S" },
    ActionSpec { id: "fullscreen", label: "Tam ekran", default_key: "F" },
    ActionSpec { id: "playlist", label: "Oynatma listesi", default_key: "P" },
    ActionSpec { id: "open_file", label: "Dosya aç", default_key: "Ctrl+O" },
    ActionSpec { id: "next", label: "Sonraki", default_key: "PageDown" },
    ActionSpec { id: "previous", label: "Önceki", default_key: "PageUp" },
    ActionSpec { id: "settings", label: "Ayarlar", default_key: "Ctrl+," },
];

pub fn default_shortcuts() -> BTreeMap<String, String> {
    ACTIONS.iter().map(|a| (a.id.to_string(), a.default_key.to_string())).collect()
}

/// Metin olarak tutulan bir kısayolun ayrıştırılmış hali.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// egui `Key::from_name` ile çözülecek tuş adı.
    pub key: String,
}

/// "Ctrl+Shift+O" gibi metinleri ayrıştırır. Tuş adı boşsa veya bilinmeyen
/// bir modifier varsa `None` döner. Tuş adının geçerliliği egui tarafında kontrol edilir.
pub fn parse_shortcut(text: &str) -> Option<ParsedShortcut> {
    let mut parsed = ParsedShortcut { ctrl: false, shift: false, alt: false, key: String::new() };
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    // "Ctrl+," gibi tuşlar virgül/artı içerebildiği için son parça özel ele alınır.
    let (mods, key) = if text.trim_end().ends_with("++") {
        (&parts[..parts.len().saturating_sub(2)], "+".to_string())
    } else {
        let last = parts.last()?.to_string();
        (&parts[..parts.len() - 1], last)
    };
    if key.is_empty() {
        return None;
    }
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" => parsed.ctrl = true,
            "shift" => parsed.shift = true,
            "alt" => parsed.alt = true,
            _ => return None,
        }
    }
    parsed.key = key;
    Some(parsed)
}

/// Eylem kimliği için kısayol metni; yoksa varsayılan, o da yoksa `None`.
pub fn binding_for<'a>(map: &'a BTreeMap<String, String>, id: &str) -> Option<&'a str> {
    if let Some(v) = map.get(id) {
        return Some(v.as_str());
    }
    ACTIONS.iter().find(|a| a.id == id).map(|a| a.default_key)
}

fn resolve(text: &str) -> Option<(bool, bool, bool, egui::Key)> {
    let p = parse_shortcut(text)?;
    Some((p.ctrl, p.shift, p.alt, egui::Key::from_name(&p.key)?))
}

/// Bu metin bilinen bir tuşa karşılık geliyor mu? (Ayar ekranı doğrulaması)
pub fn is_valid_binding(text: &str) -> bool {
    resolve(text).is_some()
}

/// Aynı tuşu kullanan başka bir eylem varsa onun adı.
pub fn conflict_for(map: &BTreeMap<String, String>, id: &str) -> Option<&'static str> {
    let key = resolve(binding_for(map, id)?)?;
    ACTIONS.iter().filter(|a| a.id != id).find(|a| binding_for(map, a.id).and_then(resolve) == Some(key)).map(|a| a.label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_every_action() {
        let map = default_shortcuts();
        assert_eq!(map.len(), ACTIONS.len());
        assert_eq!(map["play_pause"], "Space");
    }

    #[test]
    fn parses_modifiers_and_keys() {
        let p = parse_shortcut("Ctrl+Shift+O").unwrap();
        assert!(p.ctrl && p.shift && !p.alt);
        assert_eq!(p.key, "O");
        assert_eq!(parse_shortcut("Space").unwrap().key, "Space");
    }

    #[test]
    fn parses_comma_and_plus_keys() {
        assert_eq!(parse_shortcut("Ctrl+,").unwrap().key, ",");
        let plus = parse_shortcut("Ctrl++").unwrap();
        assert!(plus.ctrl);
        assert_eq!(plus.key, "+");
    }

    #[test]
    fn rejects_unknown_modifier_and_empty_key() {
        assert!(parse_shortcut("Hyper+A").is_none());
        assert!(parse_shortcut("Ctrl+").is_none());
        assert!(parse_shortcut("").is_none());
        assert!(!is_valid_binding("Shft+X"));
    }

    #[test]
    fn default_bindings_are_real_keys_without_conflicts() {
        let map = default_shortcuts();
        for a in ACTIONS {
            assert!(is_valid_binding(a.default_key), "{}", a.default_key);
            assert_eq!(conflict_for(&map, a.id), None, "{}", a.id);
        }
        assert!(!is_valid_binding("Ctrl+Yok"));
    }

    #[test]
    fn conflict_compares_keys_not_text() {
        let mut map = default_shortcuts();
        map.insert("stop".into(), "Comma".into());
        assert_eq!(conflict_for(&map, "stop"), Some("Kare geri"));
    }

    #[test]
    fn binding_falls_back_to_default_when_missing() {
        let mut map = BTreeMap::new();
        assert_eq!(binding_for(&map, "fullscreen"), Some("F"));
        map.insert("fullscreen".into(), "F11".into());
        assert_eq!(binding_for(&map, "fullscreen"), Some("F11"));
        assert_eq!(binding_for(&map, "bilinmeyen"), None);
    }
}
