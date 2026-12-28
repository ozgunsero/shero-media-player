//! Crate genelinde kullanılan hata tipi.

use std::path::PathBuf;

/// `player-core` hata türü. Her varyant kullanıcıya gösterilebilecek bir Türkçe mesaj taşır.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// libmpv paylaşımlı kütüphanesi bulunamadı. Uygulama bunu net bir hata olarak göstermelidir.
    #[error(
        "libmpv bulunamadı (denenen konumlar: {tried}). \
         libmpv-2.dll (veya mpv-2.dll) dosyasını uygulamanın yanına ya da PATH üzerine koyun."
    )]
    LibmpvNotFound { tried: String },

    /// Kütüphane bulundu ama beklenen bir sembol yok (sürüm uyumsuzluğu gibi).
    #[error("libmpv yüklenemedi: {0}")]
    LibmpvLoad(String),

    /// libmpv bir API çağrısını hata koduyla reddetti.
    #[error("libmpv işlemi başarısız ({op}): {message} (kod {code})")]
    Mpv {
        op: &'static str,
        code: i32,
        message: String,
    },

    /// `config.toml` ayrıştırılamadı.
    #[error("config okunamadı ({path}): {source}")]
    ConfigParse {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },

    /// Config serileştirilemedi.
    #[error("config yazılamadı: {0}")]
    ConfigSerialize(#[source] Box<toml::ser::Error>),

    /// JSON dosyası (presetler, resume) ayrıştırılamadı veya yazılamadı.
    #[error("JSON hatası ({path}): {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: Box<serde_json::Error>,
    },

    /// Dosya sistemi hatası.
    #[error("dosya işlemi başarısız ({path}): {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Geçersiz kullanıcı girdisi (ör. var olmayan playlist indeksi, boş preset adı).
    #[error("geçersiz değer: {0}")]
    InvalidArgument(String),

    /// `%APPDATA%` dizini işletim sisteminden alınamadı.
    #[error("uygulama veri dizini belirlenemedi (%APPDATA% bulunamadı)")]
    NoAppDataDir,
}

/// Crate genelinde `Result` takma adı.
pub type Result<T> = std::result::Result<T, CoreError>;
