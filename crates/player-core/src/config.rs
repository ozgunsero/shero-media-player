//! `config.toml` modeli, okuma/yazma ve varsayılanlar.
//!
//! Tüm alanlar `#[serde(default)]` ile işaretlidir: dosyada eksik bir alan
//! varsayılan değerle doldurulur. Bilinmeyen alanlar sessizce yok sayılır.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::eq::EqSettings;
use crate::error::{CoreError, Result};
use crate::playback::{clamp_speed, SYNC_OFFSET_LIMIT_MS};

/// Arayüz teması tercihi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Koyu tema (varsayılan).
    #[default]
    Dark,
    /// Açık tema.
    Light,
    /// İşletim sisteminin açık/koyu tercihini izler.
    System,
}

/// Video alanının (letterbox / arka plan) rengi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LetterboxColor {
    /// Yüksek kontrastlı siyah (varsayılan).
    #[default]
    Black,
    /// Seçili temanın arka plan rengi.
    Theme,
}

/// `[theme]` bölümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    /// Koyu / Açık / Sistem.
    pub mode: ThemeMode,
    /// Video alanı arka planı.
    pub letterbox: LetterboxColor,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            letterbox: LetterboxColor::Black,
        }
    }
}

/// `[general]` bölümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    /// Dosya açılınca son kalınan konumdan devam et.
    pub resume_playback: bool,
    /// Pencere her zaman üstte.
    pub always_on_top: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            resume_playback: true,
            always_on_top: false,
        }
    }
}

/// `[playback]` bölümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackConfig {
    /// Donanım hızlandırma modu (mpv `hwdec`). Varsayılan `auto-safe`.
    pub hwdec: String,
    /// Başlangıç ses seviyesi (0-150).
    pub volume: f64,
    /// Başlangıç oynatma hızı (0.25-4.0).
    pub speed: f64,
    /// Ekran görüntüsü klasörü; `None` ise uygulama veri dizini altındaki `screenshots` kullanılır.
    pub screenshot_dir: Option<PathBuf>,
    /// Ekran görüntüsü biçimi: `png`, `jpg` veya `webp`.
    pub screenshot_format: String,
    /// Ağ akışları için önbellek süresi (saniye).
    pub cache_secs: u32,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            hwdec: "auto-safe".to_string(),
            volume: 100.0,
            speed: 1.0,
            screenshot_dir: None,
            screenshot_format: "png".to_string(),
            cache_secs: 10,
        }
    }
}

/// `[audio]` bölümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Ses çıkış cihazı (mpv `audio-device`). `auto` varsayılan.
    pub output_device: String,
    /// Ses/video senkron kaydırması (ms).
    pub sync_offset_ms: i64,
    /// 10 bant ekolayzır ayarları ve preamp.
    pub eq: EqSettings,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            output_device: "auto".to_string(),
            sync_offset_ms: 0,
            eq: EqSettings::default(),
        }
    }
}

/// `[subtitle]` bölümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleConfig {
    /// Varsayılan altyazı fontu.
    pub font: String,
    /// Yazı boyutu (piksel, 10-120).
    pub size: u32,
    /// Yazı rengi (`#RRGGBB`).
    pub color: String,
    /// Kenarlık rengi (`#RRGGBB`).
    pub border_color: String,
    /// Kenarlık kalınlığı.
    pub border_size: f64,
    /// Metin kodlaması: `auto`, `utf-8` veya `windows-1254`.
    pub encoding: String,
    /// Videonun yanındaki altyazı dosyalarını otomatik yükle.
    pub auto_load: bool,
    /// Altyazı gecikmesi (ms).
    pub delay_ms: i64,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            font: "Arial".to_string(),
            size: 42,
            color: "#FFFFFF".to_string(),
            border_color: "#000000".to_string(),
            border_size: 2.0,
            encoding: "auto".to_string(),
            auto_load: true,
            delay_ms: 0,
        }
    }
}

/// `[advanced]` bölümü.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedConfig {
    /// Log seviyesi: `fatal`, `error`, `warn`, `info`, `debug`, `trace`.
    pub log_level: String,
    /// Özel libmpv yolu (ör. `C:\mpv\libmpv-2.dll`). `None` ise standart konumlar denenir.
    pub libmpv_path: Option<PathBuf>,
    /// Ek mpv seçenekleri (`mpv.conf` benzeri anahtar/değer çiftleri).
    pub mpv_options: BTreeMap<String, String>,
}

impl Default for AdvancedConfig {
    fn default() -> Self {
        Self {
            log_level: "warn".to_string(),
            libmpv_path: None,
            mpv_options: BTreeMap::new(),
        }
    }
}

/// Tüm uygulama ayarları. `config.toml` ile birebir eşlenir.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub theme: ThemeConfig,
    pub playback: PlaybackConfig,
    pub audio: AudioConfig,
    pub subtitle: SubtitleConfig,
    pub advanced: AdvancedConfig,
}

impl AppConfig {
    /// TOML metninden ayarları okur; eksik alanlar varsayılanla doldurulur, değerler sınırlandırılır.
    pub fn from_toml_str(text: &str) -> std::result::Result<Self, toml::de::Error> {
        let config: AppConfig = toml::from_str(text)?;
        Ok(config.sanitized())
    }

    /// Dosyadan okur. Dosya yoksa varsayılanları döndürür (dosya oluşturmaz).
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&text).map_err(|source| CoreError::ConfigParse {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
    }

    /// Dosya okunamaz/bozuksa hatayı günlükler ve varsayılanları döndürür.
    pub fn load_or_default(path: &Path) -> Self {
        match Self::load(path) {
            Ok(config) => config,
            Err(err) => {
                tracing::warn!(error = %err, "config okunamadı, varsayılanlar kullanılıyor");
                Self::default()
            }
        }
    }

    /// Ayarları TOML metnine çevirir.
    pub fn to_toml_string(&self) -> Result<String> {
        toml::to_string_pretty(&self.clone().sanitized())
            .map_err(|e| CoreError::ConfigSerialize(Box::new(e)))
    }

    /// Dosyaya atomik olarak yazar (önce geçici dosya, sonra yeniden adlandırma).
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = self.to_toml_string()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
        std::fs::rename(&tmp, path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Değerleri geçerli aralıklara sıkıştırır.
    pub fn sanitized(mut self) -> Self {
        self.playback.volume = self.playback.volume.clamp(0.0, 150.0);
        self.playback.speed = clamp_speed(self.playback.speed);
        self.playback.cache_secs = self.playback.cache_secs.min(600);
        self.audio.sync_offset_ms = self
            .audio
            .sync_offset_ms
            .clamp(-SYNC_OFFSET_LIMIT_MS, SYNC_OFFSET_LIMIT_MS);
        self.audio.eq = self.audio.eq.clamped();
        self.subtitle.size = self.subtitle.size.clamp(10, 120);
        self.subtitle.border_size = self.subtitle.border_size.clamp(0.0, 10.0);
        self.subtitle.delay_ms = self
            .subtitle
            .delay_ms
            .clamp(-SYNC_OFFSET_LIMIT_MS, SYNC_OFFSET_LIMIT_MS);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::unique_temp_dir;

    #[test]
    fn defaults_match_spec() {
        let c = AppConfig::default();
        assert_eq!(c.playback.hwdec, "auto-safe");
        assert_eq!(c.theme.mode, ThemeMode::Dark);
        assert_eq!(c.theme.letterbox, LetterboxColor::Black);
        assert_eq!(c.playback.speed, 1.0);
        assert!(c.general.resume_playback);
        assert_eq!(c.audio.eq.bands_db, [0.0; 10]);
        assert_eq!(c.subtitle.size, 42);
    }

    #[test]
    fn partial_file_fills_defaults() {
        let c = AppConfig::from_toml_str(
            "[theme]\nmode = \"light\"\n\n[playback]\nvolume = 80.0\n",
        )
        .unwrap();
        assert_eq!(c.theme.mode, ThemeMode::Light);
        assert_eq!(c.playback.volume, 80.0);
        // Dosyada olmayan alanlar varsayılan kalır.
        assert_eq!(c.playback.hwdec, "auto-safe");
        assert_eq!(c.subtitle.encoding, "auto");
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let c = AppConfig::from_toml_str("[bilinmeyen]\nx = 1\n[theme]\nmode = \"system\"\n").unwrap();
        assert_eq!(c.theme.mode, ThemeMode::System);
    }

    #[test]
    fn invalid_toml_is_error() {
        assert!(AppConfig::from_toml_str("[theme\nmode =").is_err());
    }

    #[test]
    fn values_are_clamped() {
        let c = AppConfig::from_toml_str(
            "[playback]\nspeed = 9.0\nvolume = 500.0\n[audio]\nsync_offset_ms = -99999\n",
        )
        .unwrap();
        assert_eq!(c.playback.speed, 4.0);
        assert_eq!(c.playback.volume, 150.0);
        assert_eq!(c.audio.sync_offset_ms, -SYNC_OFFSET_LIMIT_MS);
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = unique_temp_dir("config");
        let path = dir.join("config.toml");
        let mut mpv_options = std::collections::BTreeMap::new();
        mpv_options.insert("demuxer-max-bytes".to_string(), "64MiB".to_string());
        let mut eq = crate::eq::EqSettings::default();
        eq.bands_db[0] = 4.5;
        let c = AppConfig {
            theme: ThemeConfig { mode: ThemeMode::System, ..ThemeConfig::default() },
            audio: AudioConfig { eq, ..AudioConfig::default() },
            advanced: AdvancedConfig { mpv_options, ..AdvancedConfig::default() },
            ..AppConfig::default()
        };
        c.save(&path).unwrap();
        let loaded = AppConfig::load(&path).unwrap();
        assert_eq!(loaded, c);
        assert!(!path.with_extension("toml.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_yields_defaults_without_creating_it() {
        let dir = unique_temp_dir("config-missing");
        let path = dir.join("config.toml");
        assert_eq!(AppConfig::load(&path).unwrap(), AppConfig::default());
        assert!(!path.exists());
    }
}
