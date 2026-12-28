//! Ses/video/altyazı izleri ve ses çıkış cihazı listesi.
//!
//! mpv `track-list` düğüm (node) özelliğini dizi-indeksli özelliklerle okur:
//! `track-list/count`, `track-list/N/id`, `track-list/N/type` vb. Bu yaklaşım
//! `mpv_get_property_string` ile çalışır; JSON ayrıştırması gerektirmez.
//! Okuma mantığı bir `get` closure'ı alır; böylece mpv olmadan test edilebilir.

use i18n::{tr, trf};
use std::path::Path;

use crate::error::{CoreError, Result};
use crate::mpv::Player;
use crate::subtitle::is_subtitle_path;

/// İz türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
    Unknown,
}

impl TrackKind {
    /// mpv `type` değerinden (`video`, `audio`, `sub`) çevirir.
    pub fn from_mpv(value: &str) -> Self {
        match value {
            "video" => Self::Video,
            "audio" => Self::Audio,
            "sub" => Self::Subtitle,
            _ => Self::Unknown,
        }
    }
}

/// Tek bir medya izi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    /// mpv iz kimliği (`sid`, `aid`, `vid` için kullanılır).
    pub id: i64,
    pub kind: TrackKind,
    /// Dil kodu (ör. `tur`, `eng`).
    pub lang: Option<String>,
    /// İz başlığı.
    pub title: Option<String>,
    /// Şu an seçili mi?
    pub selected: bool,
    /// Harici dosyadan mı geldi?
    pub external: bool,
}

/// Ses çıkış cihazı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    /// mpv cihaz adı (`audio-device` için, ör. `wasapi/{...}`).
    pub name: String,
    /// İnsan okunabilir açıklama.
    pub description: String,
}

/// `track-list` alanlarını okur. `get` bir mpv özelliğini metin olarak döndürür.
pub fn read_tracks(get: impl Fn(&str) -> Option<String>) -> Vec<TrackInfo> {
    let count = get("track-list/count")
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let field = |name: &str| get(&format!("track-list/{i}/{name}"));
            let id = field("id")?.trim().parse::<i64>().ok()?;
            Some(TrackInfo {
                id,
                kind: TrackKind::from_mpv(&field("type").unwrap_or_default()),
                lang: field("lang"),
                title: field("title"),
                selected: field("selected").as_deref() == Some("yes"),
                external: field("external").as_deref() == Some("yes"),
            })
        })
        .collect()
}

/// `audio-device-list` alanlarını okur.
pub fn read_audio_devices(get: impl Fn(&str) -> Option<String>) -> Vec<AudioDevice> {
    let count = get("audio-device-list/count")
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let name = get(&format!("audio-device-list/{i}/name"))?;
            let description = get(&format!("audio-device-list/{i}/description")).unwrap_or_else(|| name.clone());
            Some(AudioDevice { name, description })
        })
        .collect()
}

/// `sub-add` bayrağı: dosya eklendiğinde nasıl seçileceği.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubAddFlag {
    /// Eklenen altyazıyı hemen seç.
    #[default]
    Select,
    /// Seçimi mpv'nin otomatik kararına bırak.
    Auto,
    /// Seçmeden yalnızca listeye ekle.
    Cached,
}

impl SubAddFlag {
    fn as_mpv(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Auto => "auto",
            Self::Cached => "cached",
        }
    }
}

impl Player {
    /// Mevcut ses/video/altyazı izlerini listeler.
    pub fn tracks(&self) -> Vec<TrackInfo> {
        read_tracks(|name| self.get_property(name))
    }

    /// Ses çıkış cihazlarını listeler.
    pub fn audio_devices(&self) -> Vec<AudioDevice> {
        read_audio_devices(|name| self.get_property(name))
    }

    /// Harici bir altyazı dosyasını (`sub-add`) ekler. Uzantı desteklenmiyorsa hata döner.
    pub fn add_subtitle_file(&self, path: &Path, flag: SubAddFlag) -> Result<()> {
        if !is_subtitle_path(path) {
            return Err(CoreError::InvalidArgument(trf!(
                "desteklenmeyen altyazı uzantısı: {}", "unsupported subtitle extension: {}",
                path.display()
            )));
        }
        let text = path.to_str().ok_or_else(|| {
            CoreError::InvalidArgument(tr("altyazı yolu UTF-8 olmalı", "the subtitle path must be UTF-8").to_string())
        })?;
        self.command(&["sub-add", text, flag.as_mpv()])
    }

    /// Harici altyazıyı başlık ve dil etiketiyle ekler (`sub-add <dosya> <bayrak> <başlık> <dil>`).
    pub fn add_subtitle_file_labeled(
        &self,
        path: &Path,
        flag: SubAddFlag,
        title: Option<&str>,
        lang: Option<&str>,
    ) -> Result<()> {
        if !is_subtitle_path(path) {
            return Err(CoreError::InvalidArgument(trf!(
                "desteklenmeyen altyazı uzantısı: {}", "unsupported subtitle extension: {}",
                path.display()
            )));
        }
        let text = path.to_str().ok_or_else(|| {
            CoreError::InvalidArgument(tr("altyazı yolu UTF-8 olmalı", "the subtitle path must be UTF-8").to_string())
        })?;
        let mut args = vec!["sub-add", text, flag.as_mpv()];
        if let Some(t) = title {
            args.push(t);
        }
        if let Some(l) = lang {
            if title.is_none() {
                args.push("");
            }
            args.push(l);
        }
        self.command(&args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fake(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k: &str| map.get(k).cloned()
    }

    #[test]
    fn reads_track_list_fields() {
        let get = fake(&[
            ("track-list/count", "3"),
            ("track-list/0/id", "1"),
            ("track-list/0/type", "video"),
            ("track-list/0/selected", "yes"),
            ("track-list/1/id", "1"),
            ("track-list/1/type", "audio"),
            ("track-list/1/lang", "tur"),
            ("track-list/1/title", "Türkçe 5.1"),
            ("track-list/1/selected", "yes"),
            ("track-list/2/id", "2"),
            ("track-list/2/type", "sub"),
            ("track-list/2/lang", "eng"),
            ("track-list/2/external", "yes"),
            ("track-list/2/selected", "no"),
        ]);
        let tracks = read_tracks(get);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].kind, TrackKind::Video);
        assert!(tracks[0].selected);
        assert_eq!(tracks[1].lang.as_deref(), Some("tur"));
        assert_eq!(tracks[1].title.as_deref(), Some("Türkçe 5.1"));
        assert_eq!(tracks[2].kind, TrackKind::Subtitle);
        assert!(tracks[2].external);
        assert!(!tracks[2].selected);
        assert_eq!(tracks[2].title, None);
    }

    #[test]
    fn skips_tracks_without_id_and_handles_missing_count() {
        let get = fake(&[("track-list/count", "2"), ("track-list/0/type", "audio")]);
        assert!(read_tracks(get).is_empty());
        assert!(read_tracks(fake(&[])).is_empty());
    }

    #[test]
    fn unknown_type_maps_to_unknown() {
        assert_eq!(TrackKind::from_mpv("button"), TrackKind::Unknown);
    }

    #[test]
    fn reads_audio_devices() {
        let get = fake(&[
            ("audio-device-list/count", "2"),
            ("audio-device-list/0/name", "wasapi/{a}"),
            ("audio-device-list/0/description", "Hoparlörler"),
            ("audio-device-list/1/name", "auto"),
        ]);
        let devices = read_audio_devices(get);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].description, "Hoparlörler");
        // Açıklama yoksa ad kullanılır.
        assert_eq!(devices[1].description, "auto");
    }
}
