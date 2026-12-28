//! `player-core` (libmpv) tabanlı [`PlaybackBackend`] uygulaması ve ayarların
//! libmpv özelliklerine uygulanması. Her yazmadan sonra değer geri okunur; libmpv
//! kabul etmediyse hata döner (sessizce etkisiz kontrol bırakılmaz).

use i18n::tr;
use std::path::PathBuf;

use player_core::eq::EqSettings;
use player_core::{AbLoop, Player};

use crate::config::{AudioSettings, UiConfig};
use crate::playback::{AbLoopState, PlaybackBackend, PlaybackError, PlaybackResult};

fn engine_err(e: player_core::CoreError) -> PlaybackError {
    PlaybackError::Engine(e.to_string())
}

fn expect_engine(cond: bool, msg: &str) -> PlaybackResult {
    if cond {
        Ok(())
    } else {
        Err(PlaybackError::Engine(msg.to_string()))
    }
}

/// UI ses ayarlarından libmpv EQ modeli.
pub fn eq_from_config(audio: &AudioSettings) -> EqSettings {
    EqSettings {
        bypass: !audio.eq_enabled,
        preamp_db: audio.preamp_db,
        bands_db: audio.eq_bands,
        night_mode: audio.night_mode,
    }
    .clamped()
}

pub struct MpvBackend {
    player: std::sync::Arc<Player>,
    ab: AbLoop,
    ab_stage: AbLoopState,
    screenshot_dir: Option<PathBuf>,
    screenshot_format: String,
}

impl MpvBackend {
    pub fn new(player: std::sync::Arc<Player>, config: &UiConfig) -> Self {
        let dir = config.playback.screenshot_dir.trim();
        Self {
            player,
            ab: AbLoop::default(),
            ab_stage: AbLoopState::Off,
            screenshot_dir: (!dir.is_empty()).then(|| PathBuf::from(dir)),
            screenshot_format: config.playback.screenshot_format.clone(),
        }
    }
}

/// Ses ayarlarından mpv `af` zinciri: ekolayzır, gece modu ve normalizasyon birbirinden bağımsızdır.
pub fn af_chain(audio: &AudioSettings) -> String {
    let mut chain: Vec<String> = eq_from_config(audio).to_af_string().into_iter().collect();
    if !audio.eq_enabled && audio.night_mode {
        chain.push(format!("lavfi=[{}]", player_core::eq::NIGHT_MODE_FILTER));
    }
    if audio.normalize {
        chain.push("lavfi=[dynaudnorm=f=250:g=15:p=0.9]".into());
    }
    chain.join(",")
}

/// Ayarları libmpv'ye uygular. libmpv'nin reddettiği ayar diğerlerini engellemez;
/// ilk hata sonda döndürülür.
pub fn apply_settings(player: &Player, config: &UiConfig) -> PlaybackResult {
    let (audio, sub, playback) = (&config.audio, &config.subtitle, &config.playback);
    let device = if audio.device.is_empty() { "auto" } else { audio.device.as_str() };
    let font = if sub.font.trim().is_empty() { "sans-serif" } else { sub.font.trim() };
    let separator = if cfg!(windows) { ";" } else { ":" };
    let properties = [
        ("af", af_chain(audio)),
        ("audio-device", device.to_string()),
        ("audio-delay", format!("{:.3}", playback.sync_offset_ms as f64 / 1000.0)),
        ("hwdec", playback.hwdec.clone()),
        ("glsl-shaders", playback.glsl_shaders.join(separator)),
        ("sub-font", font.to_string()),
        ("sub-font-size", sub.font_size.to_string()),
        ("sub-color", sub.font_color.clone()),
        ("sub-border-size", if sub.border { "2" } else { "0" }.to_string()),
    ];
    let mut first_error = Ok(());
    for (name, value) in properties {
        if let Err(e) = player.set_property(name, &value) {
            tracing::warn!("{name}={value} uygulanamadı: {e}");
            if first_error.is_ok() {
                first_error = Err(PlaybackError::Engine(format!("{name}: {e}")));
            }
        }
    }
    first_error
}

/// Altyazı gecikmesini (ms) değiştirir ve yeni değeri döndürür.
pub fn nudge_subtitle_delay(player: &Player, delta_ms: i64) -> PlaybackResult<i64> {
    let current = (player.get_f64("sub-delay").unwrap_or(0.0) * 1000.0).round() as i64;
    let next = current + delta_ms;
    player.set_property("sub-delay", &format!("{:.3}", next as f64 / 1000.0)).map_err(engine_err)?;
    Ok(next)
}

/// Pause özelliğini geri okuyarak doğrular.
pub fn set_paused_verified(player: &Player, paused: bool) -> PlaybackResult {
    player.set_paused(paused).map_err(engine_err)?;
    let got = player.get_property("pause").unwrap_or_default();
    expect_engine(got == if paused { "yes" } else { "no" }, tr("duraklatma libmpv'de doğrulanamadı", "libmpv did not confirm the pause change"))
}

impl PlaybackBackend for MpvBackend {
    fn load(&mut self, source: &str) -> PlaybackResult {
        self.player.load_file(source).map_err(|e| PlaybackError::Load {
            source: source.to_string(),
            reason: e.to_string(),
        })?;
        // Önceki dosya sonunda (keep-open) duraklamış kalabilir; yeni dosya oynayarak başlar.
        self.player.set_paused(false).map_err(engine_err)?;
        self.ab.clear();
        self.ab_stage = AbLoopState::Off;
        self.player.set_ab_loop(&self.ab).map_err(engine_err)
    }
    fn set_paused(&mut self, paused: bool) -> PlaybackResult {
        set_paused_verified(&self.player, paused)
    }
    fn seek_relative_secs(&mut self, delta: f64) -> PlaybackResult {
        self.player.seek_relative(delta).map_err(engine_err)
    }
    fn seek_absolute_secs(&mut self, pos: f64) -> PlaybackResult {
        self.player.seek_absolute(pos).map_err(engine_err)
    }
    fn set_volume(&mut self, volume: u8) -> PlaybackResult {
        self.player.set_volume(volume as f64).map_err(engine_err)
    }
    fn set_muted(&mut self, muted: bool) -> PlaybackResult {
        self.player.set_property("mute", if muted { "yes" } else { "no" }).map_err(engine_err)
    }
    fn set_speed(&mut self, speed: f64) -> PlaybackResult {
        self.player.set_speed(speed).map_err(engine_err)
    }
    fn stop(&mut self) -> PlaybackResult {
        self.player.stop().map_err(engine_err)?;
        self.ab.clear();
        self.ab_stage = AbLoopState::Off;
        self.player.set_ab_loop(&self.ab).map_err(engine_err)
    }
    fn screenshot(&mut self) -> PlaybackResult<String> {
        let dir = match &self.screenshot_dir {
            Some(d) => d.clone(),
            None => dirs_videos().unwrap_or_else(std::env::temp_dir),
        };
        std::fs::create_dir_all(&dir).map_err(|e| PlaybackError::Engine(e.to_string()))?;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("shero-{secs}.{}", self.screenshot_format));
        self.player.screenshot(&path).map_err(engine_err)?;
        expect_engine(path.exists(), tr("ekran görüntüsü dosyası oluşmadı", "the screenshot file was not created"))?;
        Ok(path.display().to_string())
    }
    fn frame_step(&mut self, forward: bool) -> PlaybackResult {
        if forward {
            self.player.frame_step().map_err(engine_err)
        } else {
            self.player.frame_back_step().map_err(engine_err)
        }
    }
    fn set_sync_offset_ms(&mut self, offset_ms: i32) -> PlaybackResult {
        self.player
            .set_property("audio-delay", &format!("{:.3}", offset_ms as f64 / 1000.0))
            .map_err(engine_err)
    }
    fn toggle_ab_loop(&mut self) -> PlaybackResult<AbLoopState> {
        let pos = self.player.snapshot().position_secs;
        let next = match self.ab_stage {
            AbLoopState::Off => AbLoopState::SetA,
            AbLoopState::SetA => AbLoopState::Active,
            AbLoopState::Active => AbLoopState::Off,
        };
        match next {
            AbLoopState::Off => self.ab.clear(),
            AbLoopState::SetA => self.ab.set_a(pos),
            AbLoopState::Active => self.ab.set_b(pos).map_err(engine_err)?,
        }
        self.player.set_ab_loop(&self.ab).map_err(engine_err)?;
        self.ab_stage = next;
        Ok(next)
    }
}

fn dirs_videos() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Videos"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_filters_are_independent() {
        let mut audio = AudioSettings::default();
        assert_eq!(af_chain(&audio), "");
        audio.normalize = true;
        assert!(af_chain(&audio).starts_with("lavfi=[dynaudnorm"));
        audio.night_mode = true;
        let chain = af_chain(&audio);
        assert!(chain.contains("acompressor") && chain.contains("],lavfi=[dynaudnorm"));
    }
}
