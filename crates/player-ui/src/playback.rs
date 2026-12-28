//! Oynatma motoru soyutlaması. Gerçek motor `player-core` (libmpv) tabanlı `MpvBackend`'dir.
//! Motor yoksa her işlem [`PlaybackError::EngineUnavailable`] döner ve UI bunu gösterir.

use i18n::{trf, Text};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackError {
    /// libmpv / player-core bağlı değil veya başlatılamadı.
    EngineUnavailable(String),
    /// Kaynak açılamadı.
    Load { source: String, reason: String },
    /// libmpv çağrısı başarısız oldu.
    Engine(String),
}

impl fmt::Display for PlaybackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlaybackError::EngineUnavailable(why) => f.write_str(&trf!("Oynatma motoru kullanılamıyor: {why}", "The playback engine is unavailable: {why}")),
            PlaybackError::Load { source, reason } => f.write_str(&trf!("Açılamadı ({source}): {reason}", "Could not open ({source}): {reason}")),
            PlaybackError::Engine(msg) => f.write_str(&trf!("Oynatma hatası: {msg}", "Playback error: {msg}")),
        }
    }
}

impl std::error::Error for PlaybackError {}

pub type PlaybackResult<T = ()> = Result<T, PlaybackError>;

/// Motorun UI'ya sunduğu minimal komut yüzeyi.
pub trait PlaybackBackend {
    fn load(&mut self, source: &str) -> PlaybackResult;
    fn set_paused(&mut self, paused: bool) -> PlaybackResult;
    fn seek_relative_secs(&mut self, delta: f64) -> PlaybackResult;
    fn seek_absolute_secs(&mut self, pos: f64) -> PlaybackResult;
    fn set_volume(&mut self, volume: u8) -> PlaybackResult;
    fn set_muted(&mut self, muted: bool) -> PlaybackResult;
    fn set_speed(&mut self, speed: f64) -> PlaybackResult;
    fn stop(&mut self) -> PlaybackResult;
    fn screenshot(&mut self) -> PlaybackResult<String>;
    fn frame_step(&mut self, forward: bool) -> PlaybackResult;
    fn set_sync_offset_ms(&mut self, offset_ms: i32) -> PlaybackResult;
    /// A-B döngüsü: ilk çağrı A noktasını, ikinci çağrı B noktasını koyar, üçüncüsü temizler.
    fn toggle_ab_loop(&mut self) -> PlaybackResult<AbLoopState>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbLoopState {
    Off,
    SetA,
    Active,
}

/// libmpv yüklenemediğinde kullanılan motor: her çağrı açıklayıcı hata döner.
#[derive(Debug, Default)]
pub struct UnavailableBackend;

const UNAVAILABLE_REASON: Text = Text("libmpv yüklenemedi; oynatma kullanılamıyor", "libmpv could not be loaded; playback is unavailable");

impl UnavailableBackend {
    fn err<T>() -> PlaybackResult<T> {
        Err(PlaybackError::EngineUnavailable(UNAVAILABLE_REASON.get().to_string()))
    }
}

impl PlaybackBackend for UnavailableBackend {
    fn load(&mut self, source: &str) -> PlaybackResult {
        let _ = source;
        Self::err()
    }
    fn set_paused(&mut self, _paused: bool) -> PlaybackResult {
        Self::err()
    }
    fn seek_relative_secs(&mut self, _delta: f64) -> PlaybackResult {
        Self::err()
    }
    fn seek_absolute_secs(&mut self, _pos: f64) -> PlaybackResult {
        Self::err()
    }
    fn set_volume(&mut self, _volume: u8) -> PlaybackResult {
        Self::err()
    }
    fn set_muted(&mut self, _muted: bool) -> PlaybackResult {
        Self::err()
    }
    fn set_speed(&mut self, _speed: f64) -> PlaybackResult {
        Self::err()
    }
    fn stop(&mut self) -> PlaybackResult {
        Self::err()
    }
    fn screenshot(&mut self) -> PlaybackResult<String> {
        Self::err()
    }
    fn frame_step(&mut self, _forward: bool) -> PlaybackResult {
        Self::err()
    }
    fn set_sync_offset_ms(&mut self, _offset_ms: i32) -> PlaybackResult {
        Self::err()
    }
    fn toggle_ab_loop(&mut self) -> PlaybackResult<AbLoopState> {
        Self::err()
    }
}

/// Saniyeyi `H:MM:SS` / `M:SS` olarak biçimlendirir.
pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "--:--".to_string();
    }
    let total = secs.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Hız adımları: 0.25x – 4x.
pub const SPEED_STEPS: &[f64] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 3.5, 4.0];

/// Bir sonraki/önceki hız adımını döndürür (sınırda sabit kalır).
pub fn step_speed(current: f64, up: bool) -> f64 {
    let idx = SPEED_STEPS
        .iter()
        .position(|s| (s - current).abs() < 1e-3)
        .unwrap_or_else(|| SPEED_STEPS.iter().position(|s| *s > current).unwrap_or(SPEED_STEPS.len() - 1));
    let next = if up {
        (idx + 1).min(SPEED_STEPS.len() - 1)
    } else {
        idx.saturating_sub(1)
    };
    SPEED_STEPS[next]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_backend_reports_engine_error() {
        let mut b = UnavailableBackend;
        match b.load("x.mp4") {
            Err(PlaybackError::EngineUnavailable(why)) => assert!(why.contains("libmpv")),
            other => panic!("beklenmeyen sonuç: {other:?}"),
        }
    }

    #[test]
    fn time_formatting() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(75.4), "1:15");
        assert_eq!(format_time(3725.0), "1:02:05");
        assert_eq!(format_time(f64::NAN), "--:--");
    }

    #[test]
    fn speed_steps_clamp_at_bounds() {
        assert_eq!(step_speed(1.0, true), 1.25);
        assert_eq!(step_speed(1.0, false), 0.75);
        assert_eq!(step_speed(4.0, true), 4.0);
        assert_eq!(step_speed(0.25, false), 0.25);
    }
}
