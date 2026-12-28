//! Arayüz dili. Her metin iki dilde yan yana yazılır (`tr("Aç", "Open")`),
//! böylece çevirisi eksik bir metin derlenmez.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Turkish,
    English,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Turkish, Language::English];

    /// Dilin kendi dilindeki adı; her iki dilde de aynı görünür.
    pub fn label(self) -> &'static str {
        match self {
            Language::Turkish => "Türkçe",
            Language::English => "English",
        }
    }
}

impl Default for Language {
    /// Windows bölge ayarı Türkçeyse Türkçe, değilse İngilizce.
    fn default() -> Self {
        from_locale(&system_locale())
    }
}

fn from_locale(locale: &str) -> Language {
    if locale.is_empty() || locale.to_ascii_lowercase().starts_with("tr") {
        Language::Turkish
    } else {
        Language::English
    }
}

#[cfg(windows)]
fn system_locale() -> String {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Control Panel\\International")
        .and_then(|k| k.get_value("LocaleName"))
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn system_locale() -> String {
    std::env::var("LANG").unwrap_or_default()
}

static CURRENT: AtomicU8 = AtomicU8::new(Language::Turkish as u8);

pub fn set(language: Language) {
    CURRENT.store(language as u8, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    CURRENT.load(Ordering::Relaxed) == Language::English as u8
}

/// Etkin dildeki metin.
pub fn tr<'a>(turkish: &'a str, english: &'a str) -> &'a str {
    if is_english() {
        english
    } else {
        turkish
    }
}

/// Sabit tablolarda tutulan iki dilli metin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text(pub &'static str, pub &'static str);

impl Text {
    pub fn get(self) -> &'static str {
        tr(self.0, self.1)
    }
}

/// İki dilli `format!`: `trf!("{n} sonuç", "{n} results")`.
#[macro_export]
macro_rules! trf {
    ($turkish:literal, $english:literal $($args:tt)*) => {
        if $crate::is_english() {
            format!($english $($args)*)
        } else {
            format!($turkish $($args)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_selects_default_language() {
        assert_eq!(from_locale("tr-TR"), Language::Turkish);
        assert_eq!(from_locale("en-US"), Language::English);
        assert_eq!(from_locale("de-DE"), Language::English);
    }

    #[test]
    fn switching_changes_texts() {
        let n = 3;
        assert_eq!((tr("Aç", "Open"), trf!("{n} sonuç", "{n} results")), ("Aç", "3 sonuç".into()));
        set(Language::English);
        assert_eq!((Text("Aç", "Open").get(), trf!("{} sonuç", "{} results", n)), ("Open", "3 results".into()));
        set(Language::Turkish);
    }
}
