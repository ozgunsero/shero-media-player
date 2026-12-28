//! Oynatıcının anlık durumu. mpv'den okunur, arayüz tarafından salt-okunur kullanılır.

/// Oynatma durumu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaybackStatus {
    /// Hiçbir dosya yüklü değil.
    #[default]
    Idle,
    /// Oynatılıyor.
    Playing,
    /// Duraklatıldı.
    Paused,
    /// Dosya sonuna gelindi.
    Finished,
}

/// Oynatıcının anlık görüntüsü (snapshot).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerState {
    /// Oynatma durumu.
    pub status: PlaybackStatus,
    /// Mevcut konum (saniye).
    pub position_secs: f64,
    /// Toplam süre (saniye, 0 = bilinmiyor).
    pub duration_secs: f64,
    /// Oynatma hızı (0.25-4.0).
    pub speed: f64,
    /// Ses seviyesi (0-150).
    pub volume: f64,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            position_secs: 0.0,
            duration_secs: 0.0,
            speed: 1.0,
            volume: 100.0,
        }
    }
}

impl PlayerState {
    /// İlerleme oranı `[0, 1]`. Süre bilinmiyorsa 0.
    pub fn progress(&self) -> f64 {
        if self.duration_secs <= 0.0 {
            return 0.0;
        }
        (self.position_secs / self.duration_secs).clamp(0.0, 1.0)
    }

    /// Kalan süre (saniye). Süre bilinmiyorsa 0.
    pub fn remaining_secs(&self) -> f64 {
        if self.duration_secs <= 0.0 {
            return 0.0;
        }
        (self.duration_secs - self.position_secs).max(0.0)
    }

    /// Bir dosya yüklü ve oynatılıyor/duraklatılmış mı?
    pub fn has_media(&self) -> bool {
        !matches!(self.status, PlaybackStatus::Idle)
    }
}

/// `HH:MM:SS` ya da `MM:SS` biçiminde süre metni.
pub fn format_time(secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 { secs as u64 } else { 0 };
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_remaining() {
        let s = PlayerState {
            status: PlaybackStatus::Playing,
            position_secs: 30.0,
            duration_secs: 120.0,
            ..Default::default()
        };
        assert!((s.progress() - 0.25).abs() < 1e-9);
        assert_eq!(s.remaining_secs(), 90.0);
        assert!(s.has_media());
        assert_eq!(PlayerState::default().progress(), 0.0);
        assert!(!PlayerState::default().has_media());
    }

    #[test]
    fn time_formatting() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(65.9), "01:05");
        assert_eq!(format_time(3725.0), "01:02:05");
        assert_eq!(format_time(f64::NAN), "00:00");
    }
}
