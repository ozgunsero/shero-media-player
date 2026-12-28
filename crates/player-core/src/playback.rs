//! Oynatma kontrolleri: hız (0.25x-4x), A-B döngüsü ve ses/altyazı senkron kaydırması.
//!
//! Bu modüller saf durum tutar; mpv'ye uygulama `player` modülünde yapılır.

use i18n::tr;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Minimum oynatma hızı.
pub const SPEED_MIN: f64 = 0.25;
/// Maksimum oynatma hızı.
pub const SPEED_MAX: f64 = 4.0;
/// Klavye ile adım adım değiştirilen hız basamakları.
pub const SPEED_STEPS: [f64; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
/// Senkron kaydırma sınırı (± ms).
pub const SYNC_OFFSET_LIMIT_MS: i64 = 10_000;
/// Senkron kaydırma klavye adımı (ms).
pub const SYNC_OFFSET_STEP_MS: i64 = 50;

/// Hızı `[0.25, 4.0]` aralığına sıkıştırır. NaN ise 1.0 döner.
pub fn clamp_speed(speed: f64) -> f64 {
    if speed.is_nan() {
        1.0
    } else {
        speed.clamp(SPEED_MIN, SPEED_MAX)
    }
}

/// Mevcut hızdan bir basamak daha hızlı olan değer (en üstte sabit kalır).
pub fn next_speed_step(current: f64) -> f64 {
    SPEED_STEPS
        .iter()
        .copied()
        .find(|s| *s > current + 1e-9)
        .unwrap_or(SPEED_MAX)
}

/// Mevcut hızdan bir basamak daha yavaş olan değer (en altta sabit kalır).
pub fn prev_speed_step(current: f64) -> f64 {
    SPEED_STEPS
        .iter()
        .rev()
        .copied()
        .find(|s| *s < current - 1e-9)
        .unwrap_or(SPEED_MIN)
}

/// A-B döngüsü durumu (saniye cinsinden). `a < b` her zaman sağlanır.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct AbLoop {
    a: Option<f64>,
    b: Option<f64>,
}

impl AbLoop {
    /// Döngü başlangıcını (A) ayarlar. B, A'dan küçük/eşit kalıyorsa temizlenir.
    pub fn set_a(&mut self, position_secs: f64) {
        self.a = Some(position_secs.max(0.0));
        if let (Some(a), Some(b)) = (self.a, self.b) {
            if b <= a {
                self.b = None;
            }
        }
    }

    /// Döngü bitişini (B) ayarlar. A yoksa ya da `position <= A` ise hata döner.
    pub fn set_b(&mut self, position_secs: f64) -> Result<()> {
        match self.a {
            Some(a) if position_secs > a => {
                self.b = Some(position_secs);
                Ok(())
            }
            Some(_) => Err(CoreError::InvalidArgument(
                tr("B noktası A noktasından sonra olmalı", "point B must come after point A").to_string(),
            )),
            None => Err(CoreError::InvalidArgument(
                tr("önce A noktası ayarlanmalı", "set point A first").to_string(),
            )),
        }
    }

    /// Tek tuşla döngü: boşken A, yalnız A varken B, ikisi de varken temizle.
    pub fn cycle(&mut self, position_secs: f64) {
        match (self.a, self.b) {
            (None, _) => self.set_a(position_secs),
            (Some(_), None) => {
                if self.set_b(position_secs).is_err() {
                    // Konum A'dan önce/eşitse yeni A olarak kabul et.
                    self.set_a(position_secs);
                }
            }
            (Some(_), Some(_)) => self.clear(),
        }
    }

    /// Döngüyü temizler.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Hem A hem B tanımlıysa `(a, b)` aralığı.
    pub fn bounds(&self) -> Option<(f64, f64)> {
        match (self.a, self.b) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        }
    }

    /// Döngü aktif mi (A ve B tanımlı)?
    pub fn is_active(&self) -> bool {
        self.bounds().is_some()
    }

    /// mpv `ab-loop-a` ve `ab-loop-b` özellikleri için değerler (`none` ya da saniye).
    pub fn mpv_values(&self) -> (String, String) {
        let fmt = |v: Option<f64>| v.map(|s| format!("{s:.3}")).unwrap_or_else(|| "no".to_string());
        (fmt(self.a), fmt(self.b))
    }
}

/// Ses ve altyazı senkron kaydırması (ms). Pozitif değer gecikme ekler.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOffset {
    /// Ses/video kaydırması (mpv `audio-delay`).
    pub audio_ms: i64,
    /// Altyazı kaydırması (mpv `sub-delay`).
    pub subtitle_ms: i64,
}

impl SyncOffset {
    /// Ses kaydırmasını değiştirir (sınırlandırılır) ve yeni değeri döner.
    pub fn nudge_audio(&mut self, delta_ms: i64) -> i64 {
        self.audio_ms = (self.audio_ms + delta_ms).clamp(-SYNC_OFFSET_LIMIT_MS, SYNC_OFFSET_LIMIT_MS);
        self.audio_ms
    }

    /// Altyazı kaydırmasını değiştirir (sınırlandırılır) ve yeni değeri döner.
    pub fn nudge_subtitle(&mut self, delta_ms: i64) -> i64 {
        self.subtitle_ms = (self.subtitle_ms + delta_ms).clamp(-SYNC_OFFSET_LIMIT_MS, SYNC_OFFSET_LIMIT_MS);
        self.subtitle_ms
    }

    /// Ses kaydırması saniye cinsinden (mpv `audio-delay`).
    pub fn audio_secs(&self) -> f64 {
        self.audio_ms as f64 / 1000.0
    }

    /// Altyazı kaydırması saniye cinsinden (mpv `sub-delay`).
    pub fn subtitle_secs(&self) -> f64 {
        self.subtitle_ms as f64 / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_clamp_and_steps() {
        assert_eq!(clamp_speed(0.01), SPEED_MIN);
        assert_eq!(clamp_speed(10.0), SPEED_MAX);
        assert_eq!(clamp_speed(f64::NAN), 1.0);
        assert_eq!(next_speed_step(1.0), 1.25);
        assert_eq!(next_speed_step(4.0), 4.0);
        assert_eq!(prev_speed_step(1.0), 0.75);
        assert_eq!(prev_speed_step(0.25), 0.25);
        assert_eq!(next_speed_step(0.6), 0.75);
    }

    #[test]
    fn ab_loop_cycle_sequence() {
        let mut ab = AbLoop::default();
        ab.cycle(10.0);
        assert_eq!(ab.bounds(), None);
        ab.cycle(20.0);
        assert_eq!(ab.bounds(), Some((10.0, 20.0)));
        assert!(ab.is_active());
        ab.cycle(30.0);
        assert!(!ab.is_active());
        assert_eq!(ab, AbLoop::default());
    }

    #[test]
    fn ab_loop_rejects_b_before_a() {
        let mut ab = AbLoop::default();
        assert!(ab.set_b(5.0).is_err());
        ab.set_a(10.0);
        assert!(ab.set_b(9.0).is_err());
        assert!(ab.set_b(10.0).is_err());
        ab.set_b(12.0).unwrap();
        // A'yı B'nin ötesine taşımak B'yi temizler.
        ab.set_a(15.0);
        assert_eq!(ab.bounds(), None);
    }

    #[test]
    fn ab_loop_mpv_values() {
        let mut ab = AbLoop::default();
        assert_eq!(ab.mpv_values(), ("no".into(), "no".into()));
        ab.set_a(1.5);
        ab.set_b(3.25).unwrap();
        assert_eq!(ab.mpv_values(), ("1.500".into(), "3.250".into()));
    }

    #[test]
    fn sync_offset_is_clamped_and_converted() {
        let mut s = SyncOffset::default();
        assert_eq!(s.nudge_audio(SYNC_OFFSET_STEP_MS), 50);
        assert_eq!(s.nudge_audio(-100), -50);
        assert_eq!(s.nudge_subtitle(1_000_000), SYNC_OFFSET_LIMIT_MS);
        assert!((s.audio_secs() + 0.05).abs() < 1e-9); // -50 ms
        assert!((s.subtitle_secs() - 10.0).abs() < 1e-9);
    }
}
