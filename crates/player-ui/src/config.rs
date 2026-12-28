//! UI yapılandırması. `%APPDATA%\SheroMediaPlayer\config.toml` dosyasında
//! `[ui]` tablosu olarak saklanır; dosyadaki diğer tablolar (player-core'a ait
//! olanlar) korunur.

use i18n::trf;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::shortcuts::default_shortcuts;
use crate::theme::{LetterboxMode, ThemeChoice};

pub const APP_DIR_NAME: &str = "SheroMediaPlayer";
pub const CONFIG_FILE_NAME: &str = "config.toml";
const UI_TABLE: &str = "ui";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub general: GeneralSettings,
    pub appearance: AppearanceSettings,
    pub playback: PlaybackSettings,
    pub audio: AudioSettings,
    pub subtitle: SubtitleSettings,
    pub advanced: AdvancedSettings,
    /// Eylem kimliği -> klavye kısayolu metni (ör. "Space", "Ctrl+O").
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            general: GeneralSettings::default(),
            appearance: AppearanceSettings::default(),
            playback: PlaybackSettings::default(),
            audio: AudioSettings::default(),
            subtitle: SubtitleSettings::default(),
            advanced: AdvancedSettings::default(),
            shortcuts: default_shortcuts(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    /// Arayüz dili; dosyada yoksa Windows bölge ayarına göre seçilir.
    pub language: i18n::Language,
    /// Açılışta son kalınan yerden devam et.
    pub resume_playback: bool,
    pub start_maximized: bool,
    /// Yeni dosya açıldığında oynatma listesine ekle.
    pub add_to_playlist_on_open: bool,
    /// Açılışta GitHub'da yeni sürüm var mı diye bak.
    pub check_updates: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self { language: i18n::Language::default(), resume_playback: true, start_maximized: false, add_to_playlist_on_open: true, check_updates: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ThemeChoice,
    pub letterbox: LetterboxMode,
    pub show_playlist: bool,
    /// Pencere her zaman üstte.
    #[serde(default)]
    pub always_on_top: bool,
    /// Vurgu rengi ("#RRGGBB"); boşsa temanın kendi rengi.
    pub accent: String,
    /// Arayüz ölçeği (1.0 = %100).
    pub ui_scale: f32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self { theme: ThemeChoice::System, letterbox: LetterboxMode::Black, show_playlist: true, always_on_top: false, accent: String::new(), ui_scale: 1.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSettings {
    /// Donanım hızlandırma (`hwdec`); anında uygulanır.
    pub hwdec: String,
    pub default_speed: f32,
    /// Dosya bitince ne yapılacağı.
    pub repeat: player_core::RepeatMode,
    /// Etkin GLSL gölgelendirici dosyaları (sırayla uygulanır).
    pub glsl_shaders: Vec<String>,
    pub screenshot_dir: String,
    /// "png" veya "jpg".
    pub screenshot_format: String,
    /// Senkron kaydırma (ms, pozitif = ses ileri).
    pub sync_offset_ms: i32,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            hwdec: "auto-safe".into(),
            default_speed: 1.0,
            repeat: player_core::RepeatMode::Off,
            glsl_shaders: Vec::new(),
            screenshot_dir: String::new(),
            screenshot_format: "png".into(),
            sync_offset_ms: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub volume: u8,
    /// Ön amfi kazancı (dB, -12..+12).
    pub preamp_db: f32,
    pub eq_enabled: bool,
    /// 10 bant kazancı (dB), sırasıyla 31Hz..16kHz.
    pub eq_bands: [f32; 10],
    /// Son seçilen EQ preset adı (bilgi amaçlı).
    pub eq_preset: String,
    /// Gece modu: dinamik aralık sıkıştırıcısı (EQ filtresine eklenir).
    pub night_mode: bool,
    /// Ses seviyesini dengele (dinamik normalizasyon).
    pub normalize: bool,
    /// Ses çıkış cihazı (mpv `audio-device`); `auto` = sistem varsayılanı.
    pub device: String,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            volume: 100,
            preamp_db: 0.0,
            eq_enabled: false,
            eq_bands: [0.0; 10],
            eq_preset: "Flat".into(),
            night_mode: false,
            normalize: false,
            device: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleSettings {
    /// Yazı tipi adı; boşsa mpv varsayılanı.
    pub font: String,
    pub font_size: u32,
    /// Hex renk, ör. "#FFFFFF". Kullanıcı ayarıdır; tema tokenı değildir.
    pub font_color: String,
    pub border: bool,
    pub secondary_enabled: bool,
    /// UTF-8 olmayan altyazılar için karakter kodlaması, ör. "windows-1254".
    pub encoding: String,
    pub auto_scan_folder: bool,
    pub delay_step_ms: u32,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        Self {
            font: String::new(),
            font_size: 42,
            font_color: "#FFFFFF".into(),
            border: true,
            secondary_enabled: false,
            encoding: "windows-1254".into(),
            auto_scan_folder: true,
            delay_step_ms: 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedSettings {
    /// Ek libmpv parametreleri, satır başına bir `--anahtar=değer`. Yeniden başlatma gerektirir.
    pub extra_mpv_args: String,
    /// "error", "warn", "info", "debug", "trace". Yeniden başlatma gerektirir.
    pub log_level: String,
    /// Ağ önbelleği (saniye). Yeniden başlatma gerektirir.
    pub cache_secs: u32,
}

impl Default for AdvancedSettings {
    fn default() -> Self {
        Self { extra_mpv_args: String::new(), log_level: "info".into(), cache_secs: 30 }
    }
}

/// `%APPDATA%\SheroMediaPlayer` (Windows) veya eşdeğeri bir yapılandırma klasörü.
pub fn app_config_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join(APP_DIR_NAME);
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join(APP_DIR_NAME);
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        return PathBuf::from(home).join(".config").join(APP_DIR_NAME);
    }
    PathBuf::from(APP_DIR_NAME)
}

pub fn config_file_path() -> PathBuf {
    app_config_dir().join(CONFIG_FILE_NAME)
}

/// Yapılandırmayı okur. Dosya yoksa veya bozuksa varsayılanları döndürür
/// (bozuk dosya için uyarı loglanır).
pub fn load_from(path: &Path) -> UiConfig {
    let Ok(text) = std::fs::read_to_string(path) else {
        return UiConfig::default();
    };
    match parse_ui_config(&text) {
        Ok(cfg) => cfg,
        Err(e) => {
            tracing::warn!("config okunamadı ({}): {e}; varsayılanlar kullanılıyor", path.display());
            UiConfig::default()
        }
    }
}

pub fn parse_ui_config(text: &str) -> Result<UiConfig, toml::de::Error> {
    let table: toml::Table = toml::from_str(text)?;
    match table.get(UI_TABLE) {
        Some(value) => value.clone().try_into(),
        None => Ok(UiConfig::default()),
    }
}

/// `[ui]` tablosunu günceller, diğer tabloları olduğu gibi korur.
pub fn merge_into_document(existing: &str, cfg: &UiConfig) -> Result<String, String> {
    let mut doc: toml::Table = if existing.trim().is_empty() {
        toml::Table::new()
    } else {
        toml::from_str(existing).map_err(|e| trf!("mevcut config ayrıştırılamadı: {e}", "could not parse the existing config: {e}"))?
    };
    let ui_value = toml::Value::try_from(cfg).map_err(|e| e.to_string())?;
    doc.insert(UI_TABLE.to_string(), ui_value);
    toml::to_string_pretty(&doc).map_err(|e| e.to_string())
}

/// Yapılandırmayı diske yazar (klasörü oluşturarak).
pub fn save_to(path: &Path, cfg: &UiConfig) -> Result<(), String> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let text = merge_into_document(&existing, cfg)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_roundtrip_through_toml() {
        let cfg = UiConfig::default();
        let text = merge_into_document("", &cfg).unwrap();
        let back = parse_ui_config(&text).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let cfg = parse_ui_config("[ui.appearance]\ntheme = \"light\"\n").unwrap();
        assert_eq!(cfg.appearance.theme, ThemeChoice::Light);
        assert_eq!(cfg.playback.hwdec, "auto-safe");
        assert!(!cfg.shortcuts.is_empty());
    }

    #[test]
    fn merge_preserves_other_tables() {
        let existing = "[player]\nvolume = 50\n";
        let text = merge_into_document(existing, &UiConfig::default()).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(table["player"]["volume"].as_integer(), Some(50));
        assert!(table.contains_key("ui"));
    }

    #[test]
    fn corrupt_file_yields_defaults_on_load() {
        let dir = std::env::temp_dir().join(format!("shero-cfg-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(CONFIG_FILE_NAME);
        std::fs::write(&path, "this is = = not toml").unwrap();
        assert_eq!(load_from(&path), UiConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
