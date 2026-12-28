//! # player-core
//!
//! Shero Media Player'ın oynatma çekirdeği. Arayüz (`player-ui`) bu crate'in
//! public API'sini kullanır; arayüz kodu buraya girmez.
//!
//! ## Modüller ve ana tipler
//!
//! | Modül | Ana tipler | Görev |
//! |---|---|---|
//! | [`mpv`] | [`MpvLibrary`], [`Player`], [`PlayerOptions`] | libmpv'nin çalışma zamanı sarmalayıcısı |
//! | [`config`] | [`AppConfig`], [`ThemeMode`] | `config.toml` okuma/yazma ve varsayılanlar |
//! | [`eq`] | [`EqSettings`], [`Preset`], [`PresetLibrary`] | 10 bant EQ, filtre dizesi, presetler |
//! | [`playlist`] | [`Playlist`], [`PlaylistItem`], [`RepeatMode`] | Oynatma listesi |
//! | [`playback`] | [`AbLoop`], [`SyncOffset`] | A-B döngüsü, hız, senkron kaydırma |
//! | [`state`] | [`PlayerState`], [`PlaybackStatus`] | Oynatıcının anlık durumu |
//! | [`resume`] | [`ResumeStore`] | Son kalınan konum kaydı |
//! | [`subtitle`] | [`SubtitleSelection`], [`SubtitleEncoding`] | Altyazı yardımcıları |
//! | [`paths`] | [`AppPaths`] | `%APPDATA%\SheroMediaPlayer\` dosya yolları |
//!
//! ## libmpv hakkında
//!
//! libmpv derleme zamanında bağlanmaz; çalışma zamanında yüklenir. DLL yoksa
//! [`CoreError::LibmpvNotFound`] döner ve `cargo check`/`cargo test` libmpv olmadan çalışır.

pub mod config;
pub mod eq;
pub mod error;
pub mod mpv;
pub mod paths;
pub mod playback;
pub mod playlist;
pub mod render;
pub mod resume;
pub mod state;
pub mod subtitle;
pub mod tracks;

pub use config::{
    AdvancedConfig, AppConfig, AudioConfig, GeneralConfig, LetterboxColor, PlaybackConfig,
    SubtitleConfig, ThemeConfig, ThemeMode,
};
pub use eq::{builtin_presets, EqSettings, Preset, PresetLibrary, EQ_FREQUENCIES_HZ};
pub use error::{CoreError, Result};
pub use mpv::{MpvLibrary, Player, PlayerOptions};
pub use paths::AppPaths;
pub use playback::{
    clamp_speed, next_speed_step, prev_speed_step, AbLoop, SyncOffset, SPEED_MAX, SPEED_MIN,
};
pub use playlist::{is_url, Playlist, PlaylistItem, RepeatMode};
pub use render::RenderContext;
pub use tracks::{AudioDevice, SubAddFlag, TrackInfo, TrackKind};
pub use resume::ResumeStore;
pub use state::{format_time, PlaybackStatus, PlayerState};
pub use subtitle::{
    find_subtitles_for, is_subtitle_path, SubtitleEncoding, SubtitleFormat, SubtitleSelection,
    SUBTITLE_EXTENSIONS,
};
