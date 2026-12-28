//! Eklentilerin çağırabildiği host API'nin soyutlaması ve izin modeli.

use std::fmt;

/// Eklentiye verilebilecek yetkiler. `plugin.toml` içinde `permissions = [...]` ile istenir.
/// İstenmeyen bir yetki, ilgili host fonksiyonunda `ERR_DENIED` döndürür.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    /// `osd_show` — ekranda bildirim göster.
    Osd,
    /// `playback_state`, `playback_position_ms`, `playback_duration_ms` — oynatma durumunu oku.
    PlaybackRead,
    /// `playback_play`, `playback_pause`, `playback_seek_ms` — oynatmayı kontrol et.
    PlaybackControl,
    /// `subtitle_text` — aktif altyazı metnini oku.
    SubtitlesRead,
    /// `timer_every` — periyodik zamanlayıcı kaydet (`shero_on_timer` ile geri çağrılır).
    Timer,
    /// `shortcut_bind` — klavye kısayolu kaydet (`shero_on_shortcut` ile geri çağrılır).
    Shortcut,
}

impl Permission {
    pub const ALL: [Permission; 6] = [
        Permission::Osd,
        Permission::PlaybackRead,
        Permission::PlaybackControl,
        Permission::SubtitlesRead,
        Permission::Timer,
        Permission::Shortcut,
    ];

    /// Manifest'te kullanılan ad.
    pub fn name(self) -> &'static str {
        match self {
            Permission::Osd => "osd",
            Permission::PlaybackRead => "playback.read",
            Permission::PlaybackControl => "playback.control",
            Permission::SubtitlesRead => "subtitles.read",
            Permission::Timer => "timer",
            Permission::Shortcut => "shortcut",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Oynatıcının durumu. Host API'de `i32` olarak kodlanır: 0, 1, 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

impl PlaybackState {
    pub fn code(self) -> i32 {
        match self {
            PlaybackState::Stopped => 0,
            PlaybackState::Playing => 1,
            PlaybackState::Paused => 2,
        }
    }
}

/// Oynatıcının (UI/player katmanının) eklentilere açtığı işlemler.
///
/// Gerçek uygulamada `player-core` bu trait'i uygular; testlerde [`MockHost`] kullanılır.
/// Trait `Send` gerektirir, çünkü motor host'u birden fazla eklenti arasında paylaşır.
pub trait PlayerHost: Send {
    fn playback_state(&mut self) -> PlaybackState;
    fn position_ms(&mut self) -> i64;
    fn duration_ms(&mut self) -> i64;
    fn play(&mut self);
    fn pause(&mut self);
    fn seek_ms(&mut self, position_ms: i64);
    /// Aktif altyazı metni; altyazı yoksa `None`.
    fn subtitle_text(&mut self) -> Option<String>;
    fn show_osd(&mut self, text: &str);
}

/// Test ve geliştirme için bellek içi host. Çağrıları kaydeder.
#[derive(Debug, Clone)]
pub struct MockHost {
    pub state: PlaybackState,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub subtitle: Option<String>,
    /// Gösterilen OSD mesajları, sırayla.
    pub osd_messages: Vec<String>,
    /// Oynatma kontrol çağrılarının kaydı (`"play"`, `"pause"`, `"seek:<ms>"`).
    pub control_calls: Vec<String>,
}

impl MockHost {
    pub fn new() -> Self {
        Self {
            state: PlaybackState::Stopped,
            position_ms: 0,
            duration_ms: 0,
            subtitle: None,
            osd_messages: Vec::new(),
            control_calls: Vec::new(),
        }
    }
}

impl Default for MockHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerHost for MockHost {
    fn playback_state(&mut self) -> PlaybackState {
        self.state
    }
    fn position_ms(&mut self) -> i64 {
        self.position_ms
    }
    fn duration_ms(&mut self) -> i64 {
        self.duration_ms
    }
    fn play(&mut self) {
        self.state = PlaybackState::Playing;
        self.control_calls.push("play".into());
    }
    fn pause(&mut self) {
        self.state = PlaybackState::Paused;
        self.control_calls.push("pause".into());
    }
    fn seek_ms(&mut self, position_ms: i64) {
        self.position_ms = position_ms;
        self.control_calls.push(format!("seek:{position_ms}"));
    }
    fn subtitle_text(&mut self) -> Option<String> {
        self.subtitle.clone()
    }
    fn show_osd(&mut self, text: &str) {
        self.osd_messages.push(text.to_string());
    }
}
