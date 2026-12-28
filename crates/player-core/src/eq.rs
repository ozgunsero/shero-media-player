//! 10 bantlık grafik ekolayzır modeli, mpv `af` filtre dizesi üretimi ve hazır presetler.
//!
//! Filtre dizesi saf bir fonksiyondur (`EqSettings::to_af_string`), böylece mpv
//! olmadan test edilebilir. Presetler yerleşik (`builtin_presets`) ve kullanıcı
//! tanımlı olmak üzere iki kaynaktan gelir; kullanıcı presetleri JSON'da tutulur.

use i18n::{tr, trf};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Ekolayzır bant merkez frekansları (Hz).
pub const EQ_FREQUENCIES_HZ: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Bant ve preamp kazancı alt sınırı (dB).
pub const EQ_GAIN_MIN_DB: f32 = -12.0;
/// Bant ve preamp kazancı üst sınırı (dB).
pub const EQ_GAIN_MAX_DB: f32 = 12.0;

/// Ekolayzır durumu. `bypass` açıkken filtre uygulanmaz ama bant değerleri korunur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqSettings {
    /// EQ'yu devre dışı bırakır (bant değerleri silinmez).
    pub bypass: bool,
    /// Tüm bantlara uygulanan ön kazanç (dB, -12..+12).
    pub preamp_db: f32,
    /// 31 Hz'den 16 kHz'e 10 bant kazançları (dB, -12..+12).
    pub bands_db: [f32; 10],
    /// Dinamik aralık sıkıştırma (gece modu): yüksek sesleri bastırır.
    pub night_mode: bool,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            bypass: false,
            preamp_db: 0.0,
            bands_db: [0.0; 10],
            night_mode: false,
        }
    }
}

impl EqSettings {
    /// Tüm kazançları `[-12, +12]` dB aralığına sıkıştırır. NaN değerler 0 olur.
    pub fn clamped(&self) -> Self {
        let mut out = self.clone();
        out.preamp_db = clamp_gain(out.preamp_db);
        for band in out.bands_db.iter_mut() {
            *band = clamp_gain(*band);
        }
        out
    }

    /// Belirli bir bandın kazancını ayarlar (değer sınırlandırılır).
    pub fn set_band(&mut self, index: usize, gain_db: f32) -> Result<()> {
        if index >= EQ_FREQUENCIES_HZ.len() {
            return Err(CoreError::InvalidArgument(trf!(
                "EQ bant indeksi 0-9 arasında olmalı, verilen: {index}", "the EQ band index must be 0-9, got {index}"
            )));
        }
        self.bands_db[index] = clamp_gain(gain_db);
        Ok(())
    }

    /// Ön kazancı ayarlar (değer sınırlandırılır).
    pub fn set_preamp(&mut self, preamp_db: f32) {
        self.preamp_db = clamp_gain(preamp_db);
    }

    /// Bu ayarlardan mpv `af` özelliği için filtre dizesi üretir.
    ///
    /// * `bypass` açıksa `None` döner: filtre zinciri temizlenmelidir.
    /// * Aksi halde `lavfi=[...]` biçiminde sırasıyla: `volume` (preamp, dB),
    ///   10 `equalizer` filtresi (`width_type=o` = oktav genişlik) ve `night_mode`
    ///   açıksa `acompressor` gelir. Sözdizimi FFmpeg 9.1 ile doğrulanmıştır.
    ///
    /// Örnek: `lavfi=[volume=0.00dB,equalizer=f=31:width_type=o:width=1:g=0.00,...]`
    pub fn to_af_string(&self) -> Option<String> {
        if self.bypass {
            return None;
        }
        let s = self.clamped();
        // Sıra önemli: önce preamp (EQ'nun iç işlemde taşmasını önlemek için), sonra bantlar,
        // en son gece modu sıkıştırıcısı.
        let mut filters = vec![format!("volume={:.2}dB", s.preamp_db)];
        filters.extend(EQ_FREQUENCIES_HZ.iter().zip(s.bands_db.iter()).map(|(freq, gain)| {
            format!("equalizer=f={freq}:width_type=o:width=1:g={gain:.2}")
        }));
        if s.night_mode {
            filters.push(NIGHT_MODE_FILTER.to_string());
        }
        Some(format!("lavfi=[{}]", filters.join(",")))
    }

    /// mpv'ye gönderilecek `af` değeri: aktif değilse boş dize (filtreyi temizler).
    pub fn mpv_af_value(&self) -> String {
        self.to_af_string().unwrap_or_default()
    }
}

/// Gece modu sıkıştırıcısı; threshold lineer ölçektedir: 0.1 ≈ -20 dBFS.
pub const NIGHT_MODE_FILTER: &str = "acompressor=threshold=0.1:ratio=4:attack=5:release=50:makeup=2";

fn clamp_gain(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(EQ_GAIN_MIN_DB, EQ_GAIN_MAX_DB)
    }
}

/// Adlandırılmış bir EQ ayarı. Preset içindeki `eq.bypass` yok sayılır.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    /// Preset adı (benzersiz; büyük/küçük harf duyarsız).
    pub name: String,
    /// Preset kazançları.
    pub eq: EqSettings,
}

impl Preset {
    /// Yeni preset oluşturur (kazançlar sınırlandırılır, bypass kapalı).
    pub fn new(name: impl Into<String>, mut eq: EqSettings) -> Self {
        eq.bypass = false;
        Self {
            name: name.into(),
            eq: eq.clamped(),
        }
    }
}

/// Uygulamayla gelen 10 yerleşik preset.
pub fn builtin_presets() -> Vec<Preset> {
    fn p(name: &str, bands: [f32; 10], preamp: f32, night: bool) -> Preset {
        Preset::new(
            name,
            EqSettings {
                bypass: false,
                preamp_db: preamp,
                bands_db: bands,
                night_mode: night,
            },
        )
    }
    vec![
        p("Flat", [0.0; 10], 0.0, false),
        p("Rock", [5.0, 4.0, 2.5, 0.0, -1.5, -1.0, 1.5, 3.5, 4.5, 5.0], -1.0, false),
        p("Pop", [-1.5, 1.0, 3.0, 4.0, 3.0, 0.0, -1.0, -1.0, 1.0, 2.0], -1.0, false),
        p("Jazz", [3.0, 2.5, 1.0, 2.0, -2.0, -2.0, 0.0, 1.5, 2.5, 3.0], -1.0, false),
        p("Classical", [3.0, 2.5, 1.5, 0.5, 0.0, 0.0, -0.5, 1.0, 2.0, 3.0], 0.0, false),
        p("Bass Boost", [6.0, 5.0, 4.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], -3.0, false),
        p("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 5.0, 6.0], -3.0, false),
        p("Vocal/Dialogue", [-2.0, -2.0, -1.0, 1.0, 3.5, 4.0, 3.0, 1.0, 0.0, -1.0], 0.0, false),
        p("Cinema", [3.0, 2.0, 0.0, -1.0, 0.0, 1.5, 2.5, 3.0, 3.0, 2.0], -1.0, false),
        p("Night Mode", [2.0, 1.5, 0.5, 0.0, 0.0, 0.0, 1.0, 1.5, 1.0, 0.0], -2.0, true),
    ]
}

/// Kullanıcı presetlerini JSON dosyasında saklar; yerleşik presetlerle birlikte sunar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetLibrary {
    #[serde(default)]
    user: Vec<Preset>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct PresetFile {
    #[serde(default)]
    presets: Vec<Preset>,
}

impl PresetLibrary {
    /// Boş kütüphane (kalıcılık yok).
    pub fn new() -> Self {
        Self::default()
    }

    /// JSON dosyasından yükler. Dosya yoksa boş kütüphane döner.
    pub fn load(path: &Path) -> Result<Self> {
        let mut lib = if path.exists() {
            let text = std::fs::read_to_string(path).map_err(|source| CoreError::Io {
                path: path.to_path_buf(),
                source,
            })?;
            let file: PresetFile = serde_json::from_str(&text).map_err(|source| CoreError::Json {
                path: path.to_path_buf(),
                source: Box::new(source),
            })?;
            Self { user: file.presets, path: None }
        } else {
            Self::default()
        };
        lib.path = Some(path.to_path_buf());
        Ok(lib)
    }

    /// Kullanıcı presetlerini `path` dosyasına yazar (`{"presets": [...]}` biçiminde).
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let file = PresetFile {
            presets: self.user.clone(),
        };
        let text = serde_json::to_string_pretty(&file).map_err(|source| CoreError::Json {
            path: path.to_path_buf(),
            source: Box::new(source),
        })?;
        std::fs::write(path, text).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// `load` ile açılan dosyaya kaydeder; yol yoksa hata döner.
    pub fn save_to_bound_path(&self) -> Result<()> {
        match &self.path {
            Some(path) => self.save(path),
            None => Err(CoreError::InvalidArgument(
                tr("preset kütüphanesi bir dosyaya bağlı değil", "the preset library is not bound to a file").to_string(),
            )),
        }
    }

    /// Yerleşik + kullanıcı presetleri (yerleşikler önce).
    pub fn all(&self) -> Vec<Preset> {
        let mut out = builtin_presets();
        out.extend(self.user.iter().cloned());
        out
    }

    /// Kullanıcı presetleri.
    pub fn user_presets(&self) -> &[Preset] {
        &self.user
    }

    /// Verilen ad yerleşik bir preset mi?
    pub fn is_builtin(name: &str) -> bool {
        builtin_presets().iter().any(|p| names_eq(&p.name, name))
    }

    /// Ada göre preset bulur (yerleşik + kullanıcı).
    pub fn find(&self, name: &str) -> Option<Preset> {
        self.all().into_iter().find(|p| names_eq(&p.name, name))
    }

    /// Yeni kullanıcı presetini ekler. Boş ad, yerleşik/çakışan ad reddedilir.
    pub fn add(&mut self, preset: Preset) -> Result<()> {
        let name = validate_name(&preset.name)?;
        if self.all().iter().any(|p| names_eq(&p.name, &name)) {
            return Err(CoreError::InvalidArgument(trf!(
                "'{name}' adında bir preset zaten var", "a preset named '{name}' already exists"
            )));
        }
        self.user.push(Preset::new(name, preset.eq));
        Ok(())
    }

    /// Kullanıcı presetini günceller (ad değişebilir). Yerleşik presetler düzenlenemez.
    pub fn update(&mut self, old_name: &str, new: Preset) -> Result<()> {
        if Self::is_builtin(old_name) {
            return Err(CoreError::InvalidArgument(
                tr("yerleşik presetler düzenlenemez", "built-in presets cannot be edited").to_string(),
            ));
        }
        let new_name = validate_name(&new.name)?;
        let idx = self
            .user
            .iter()
            .position(|p| names_eq(&p.name, old_name))
            .ok_or_else(|| CoreError::InvalidArgument(trf!("'{old_name}' presetini bulunamadı", "preset '{old_name}' was not found")))?;
        let clash = builtin_presets().iter().any(|p| names_eq(&p.name, &new_name))
            || self
                .user
                .iter()
                .enumerate()
                .any(|(i, p)| i != idx && names_eq(&p.name, &new_name));
        if clash {
            return Err(CoreError::InvalidArgument(trf!(
                "'{new_name}' adında bir preset zaten var", "a preset named '{new_name}' already exists"
            )));
        }
        self.user[idx] = Preset::new(new_name, new.eq);
        Ok(())
    }

    /// Kullanıcı presetini siler. Yerleşik presetler silinemez.
    pub fn remove(&mut self, name: &str) -> Result<Preset> {
        if Self::is_builtin(name) {
            return Err(CoreError::InvalidArgument(
                tr("yerleşik presetler silinemez", "built-in presets cannot be deleted").to_string(),
            ));
        }
        let idx = self
            .user
            .iter()
            .position(|p| names_eq(&p.name, name))
            .ok_or_else(|| CoreError::InvalidArgument(trf!("'{name}' presetini bulunamadı", "preset '{name}' was not found")))?;
        Ok(self.user.remove(idx))
    }
}

fn names_eq(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn validate_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidArgument(tr("preset adı boş olamaz", "the preset name cannot be empty").to_string()));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::unique_temp_dir;

    #[test]
    fn flat_filter_has_ten_bands_and_preamp() {
        let s = EqSettings::default().to_af_string().unwrap();
        assert!(s.starts_with("lavfi=["));
        assert!(s.ends_with("]"));
        assert!(s.starts_with("lavfi=[volume=0.00dB,equalizer=f=31:"));
        assert_eq!(s.matches("equalizer=").count(), 10);
        for f in EQ_FREQUENCIES_HZ {
            assert!(s.contains(&format!("equalizer=f={f}:")), "missing {f} Hz");
        }
        assert!(!s.contains("acompressor"));
    }

    #[test]
    fn gains_are_formatted_and_clamped() {
        let mut eq = EqSettings::default();
        eq.set_band(0, 20.0).unwrap();
        eq.set_band(9, -40.0).unwrap();
        eq.set_preamp(3.5);
        let s = eq.to_af_string().unwrap();
        assert!(s.contains("equalizer=f=31:width_type=o:width=1:g=12.00"));
        assert!(s.contains("equalizer=f=16000:width_type=o:width=1:g=-12.00"));
        assert!(s.contains("volume=3.50dB"));
    }

    #[test]
    fn bypass_yields_no_filter() {
        let mut eq = EqSettings::default();
        eq.bands_db[3] = 6.0;
        eq.bypass = true;
        assert_eq!(eq.to_af_string(), None);
        assert_eq!(eq.mpv_af_value(), "");
        // Bypass kapatılınca bant değerleri korunmuş olmalı.
        eq.bypass = false;
        assert!(eq.to_af_string().unwrap().contains("g=6.00"));
    }

    #[test]
    fn night_mode_adds_compressor() {
        let eq = EqSettings { night_mode: true, ..Default::default() };
        assert!(eq.to_af_string().unwrap().contains("acompressor="));
    }

    #[test]
    fn set_band_rejects_bad_index() {
        let mut eq = EqSettings::default();
        assert!(eq.set_band(10, 1.0).is_err());
    }

    #[test]
    fn nan_gain_becomes_zero() {
        let mut eq = EqSettings::default();
        eq.set_band(2, f32::NAN).unwrap();
        assert_eq!(eq.bands_db[2], 0.0);
    }

    #[test]
    fn builtin_presets_are_complete_and_unique() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 10);
        let names: Vec<_> = presets.iter().map(|p| p.name.as_str()).collect();
        for expected in [
            "Flat", "Rock", "Pop", "Jazz", "Classical", "Bass Boost",
            "Treble Boost", "Vocal/Dialogue", "Cinema", "Night Mode",
        ] {
            assert!(names.contains(&expected), "{expected} yok");
        }
        assert!(presets.iter().find(|p| p.name == "Night Mode").unwrap().eq.night_mode);
    }

    #[test]
    fn preset_json_round_trip() {
        let mut lib = PresetLibrary::new();
        let eq = EqSettings {
            bands_db: [1.0, 2.0, -3.0, 0.5, 0.0, 0.0, 1.0, 2.0, 3.0, -1.5],
            preamp_db: -2.0,
            ..EqSettings::default()
        };
        lib.add(Preset::new("Benim Sesim", eq.clone())).unwrap();

        let dir = unique_temp_dir("presets");
        let path = dir.join("presets.json");
        lib.save(&path).unwrap();

        let loaded = PresetLibrary::load(&path).unwrap();
        assert_eq!(loaded.user_presets().len(), 1);
        assert_eq!(loaded.find("benim sesim").unwrap().eq, eq);
        assert_eq!(loaded.all().len(), 11);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_add_update_remove_rules() {
        let mut lib = PresetLibrary::new();
        assert!(lib.add(Preset::new("  ", EqSettings::default())).is_err());
        assert!(lib.add(Preset::new("rock", EqSettings::default())).is_err()); // yerleşikle çakışma
        lib.add(Preset::new("Gece", EqSettings::default())).unwrap();
        assert!(lib.add(Preset::new("GECE", EqSettings::default())).is_err());
        lib.update("Gece", Preset::new("Gece 2", EqSettings::default())).unwrap();
        assert!(lib.find("Gece").is_none());
        assert!(lib.update("Rock", Preset::new("X", EqSettings::default())).is_err());
        assert!(lib.remove("Flat").is_err());
        assert!(lib.remove("Yok").is_err());
        lib.remove("Gece 2").unwrap();
        assert!(lib.user_presets().is_empty());
    }

    /// Üretilen filtre dizesini gerçek FFmpeg ile doğrular.
    /// Çalıştırmak için `SPC_FFMPEG` ortam değişkenine ffmpeg.exe yolunu verin; yoksa atlanır.
    #[test]
    fn af_string_is_accepted_by_ffmpeg() {
        let Some(ffmpeg) = std::env::var_os("SPC_FFMPEG") else {
            eprintln!("SPC_FFMPEG tanımsız, ffmpeg doğrulaması atlandı");
            return;
        };
        let mut extreme = EqSettings {
            preamp_db: -12.0,
            bands_db: [12.0, -12.0, 3.5, -3.5, 0.0, 6.0, -6.0, 1.25, 9.0, -9.0],
            ..EqSettings::default()
        };
        let cases = [
            EqSettings::default(),
            extreme.clone(),
            EqSettings { night_mode: true, ..EqSettings::default() },
            {
                extreme.preamp_db = 12.0;
                extreme.clone()
            },
        ];
        for eq in cases {
            let af = eq.to_af_string().unwrap();
            let inner = af
                .strip_prefix("lavfi=[")
                .and_then(|s| s.strip_suffix(']'))
                .expect("lavfi sarmalayıcısı");
            let out = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=48000", "-t", "0.05", "-af", inner, "-f", "null", "-"])
                .output()
                .expect("ffmpeg çalıştırılamadı");
            assert!(
                out.status.success(),
                "ffmpeg reddetti: {inner}\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    #[test]
    fn missing_preset_file_is_empty_library() {
        let dir = unique_temp_dir("presets-missing");
        let lib = PresetLibrary::load(&dir.join("presets.json")).unwrap();
        assert!(lib.user_presets().is_empty());
    }
}
