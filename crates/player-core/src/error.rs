//! Crate genelinde kullanılan hata tipi.

use i18n::{tr, trf};
use std::path::PathBuf;

/// `player-core` hata türü. Her varyant kullanıcıya gösterilebilecek bir Türkçe mesaj taşır.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// libmpv paylaşımlı kütüphanesi bulunamadı. Uygulama bunu net bir hata olarak göstermelidir.
    #[error("{}", trf!(
        "libmpv bulunamadı (denenen konumlar: {}). libmpv-2.dll (veya mpv-2.dll) dosyasını uygulamanın yanına ya da PATH üzerine koyun.",
        "libmpv was not found (tried: {}). Put libmpv-2.dll (or mpv-2.dll) next to the app or on PATH.",
        .tried
    ))]
    LibmpvNotFound { tried: String },

    /// Kütüphane bulundu ama beklenen bir sembol yok (sürüm uyumsuzluğu gibi).
    #[error("{}", trf!("libmpv yüklenemedi: {}", "could not load libmpv: {}", .0))]
    LibmpvLoad(String),

    /// libmpv bir API çağrısını hata koduyla reddetti.
    #[error("{}", trf!("libmpv işlemi başarısız ({}): {} (kod {})", "libmpv call failed ({}): {} (code {})", .op, .message, .code))]
    Mpv {
        op: &'static str,
        code: i32,
        message: String,
    },

    /// `config.toml` ayrıştırılamadı.
    #[error("{}", trf!("config okunamadı ({}): {}", "could not read the config ({}): {}", .path.display(), .source))]
    ConfigParse {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },

    /// Config serileştirilemedi.
    #[error("{}", trf!("config yazılamadı: {}", "could not write the config: {}", .0))]
    ConfigSerialize(#[source] Box<toml::ser::Error>),

    /// JSON dosyası (presetler, resume) ayrıştırılamadı veya yazılamadı.
    #[error("{}", trf!("JSON hatası ({}): {}", "JSON error ({}): {}", .path.display(), .source))]
    Json {
        path: PathBuf,
        #[source]
        source: Box<serde_json::Error>,
    },

    /// Dosya sistemi hatası.
    #[error("{}", trf!("dosya işlemi başarısız ({}): {}", "file operation failed ({}): {}", .path.display(), .source))]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Geçersiz kullanıcı girdisi (ör. var olmayan playlist indeksi, boş preset adı).
    #[error("{}", trf!("geçersiz değer: {}", "invalid value: {}", .0))]
    InvalidArgument(String),

    /// `%APPDATA%` dizini işletim sisteminden alınamadı.
    #[error("{}", tr("uygulama veri dizini belirlenemedi (%APPDATA% bulunamadı)", "could not find the application data folder (%APPDATA% is missing)"))]
    NoAppDataDir,
}

/// Crate genelinde `Result` takma adı.
pub type Result<T> = std::result::Result<T, CoreError>;
