//! `plugin-wasm` `PlayerHost` adaptörü.
//!
//! Eklenti çağrıları UI thread'inde `PluginManager` üzerinden yapılır. Host, oynatıcı
//! durumunu bu paylaşımlı tampon üzerinden okur ve komutları (play/pause/seek/OSD)
//! tampona yazar; UI her karede tamponu doldurur, eklenti çağrısını yapar, sonra
//! komutları boşaltıp oynatıcıya uygular. Böylece eklenti çağrısı sırasında UI aynı
//! kilidi tutmaz ve oynatıcı nesnesine doğrudan erişilmez.

use std::sync::{Arc, Mutex, MutexGuard};

use plugin_wasm::{PlaybackState, PlayerHost};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeCommand {
    Play,
    Pause,
    SeekMs(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeState {
    pub playback: PlaybackState,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub subtitle: Option<String>,
    /// Eklentilerin istediği komutlar (UI tarafından boşaltılır).
    pub commands: Vec<BridgeCommand>,
    /// Eklentilerin göstermek istediği OSD mesajları (UI tarafından boşaltılır).
    pub osd: Vec<String>,
}

impl Default for BridgeState {
    /// Oynatıcı yokken: durdu, konum/süre 0, altyazı yok ("Idle").
    fn default() -> Self {
        Self {
            playback: PlaybackState::Stopped,
            position_ms: 0,
            duration_ms: 0,
            subtitle: None,
            commands: Vec::new(),
            osd: Vec::new(),
        }
    }
}

pub type BridgeHandle = Arc<Mutex<BridgeState>>;

pub fn new_handle() -> BridgeHandle {
    Arc::new(Mutex::new(BridgeState::default()))
}

fn lock(handle: &BridgeHandle) -> MutexGuard<'_, BridgeState> {
    // Zehirlenmiş kilit oynatıcıyı düşürmesin: içerik yine kullanılabilir.
    handle.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// UI tarafı: oynatıcı durumunu tampona yazar.
pub fn publish_state(handle: &BridgeHandle, state: BridgeState) {
    let mut guard = lock(handle);
    guard.playback = state.playback;
    guard.position_ms = state.position_ms;
    guard.duration_ms = state.duration_ms;
    guard.subtitle = state.subtitle;
}

/// UI tarafı: eklentilerin bekleyen komut ve OSD mesajlarını alır.
pub fn drain(handle: &BridgeHandle) -> (Vec<BridgeCommand>, Vec<String>) {
    let mut guard = lock(handle);
    (std::mem::take(&mut guard.commands), std::mem::take(&mut guard.osd))
}

/// `PluginManager`'a verilen host. Yalnızca paylaşımlı tampona erişir.
pub struct UiHost {
    shared: BridgeHandle,
}

impl UiHost {
    pub fn new(shared: BridgeHandle) -> Self {
        Self { shared }
    }
}

impl PlayerHost for UiHost {
    fn playback_state(&mut self) -> PlaybackState {
        lock(&self.shared).playback
    }
    fn position_ms(&mut self) -> i64 {
        lock(&self.shared).position_ms
    }
    fn duration_ms(&mut self) -> i64 {
        lock(&self.shared).duration_ms
    }
    fn play(&mut self) {
        lock(&self.shared).commands.push(BridgeCommand::Play);
    }
    fn pause(&mut self) {
        lock(&self.shared).commands.push(BridgeCommand::Pause);
    }
    fn seek_ms(&mut self, position_ms: i64) {
        lock(&self.shared).commands.push(BridgeCommand::SeekMs(position_ms.max(0)));
    }
    fn subtitle_text(&mut self) -> Option<String> {
        lock(&self.shared).subtitle.clone()
    }
    fn show_osd(&mut self, text: &str) {
        lock(&self.shared).osd.push(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_defaults_without_player() {
        let handle = new_handle();
        let mut host = UiHost::new(handle.clone());
        assert_eq!(host.playback_state(), PlaybackState::Stopped);
        assert_eq!(host.position_ms(), 0);
        assert_eq!(host.duration_ms(), 0);
        assert!(host.subtitle_text().is_none());
    }

    #[test]
    fn commands_and_osd_are_queued_then_drained() {
        let handle = new_handle();
        let mut host = UiHost::new(handle.clone());
        host.play();
        host.seek_ms(-5);
        host.show_osd("merhaba");
        let (cmds, osd) = drain(&handle);
        assert_eq!(cmds, vec![BridgeCommand::Play, BridgeCommand::SeekMs(0)]);
        assert_eq!(osd, vec!["merhaba".to_string()]);
        let (cmds, osd) = drain(&handle);
        assert!(cmds.is_empty() && osd.is_empty());
    }

    #[test]
    fn published_state_is_visible_to_plugins() {
        let handle = new_handle();
        publish_state(
            &handle,
            BridgeState {
                playback: PlaybackState::Paused,
                position_ms: 1500,
                duration_ms: 9000,
                subtitle: Some("altyazı".into()),
                ..BridgeState::default()
            },
        );
        let mut host = UiHost::new(handle);
        assert_eq!(host.playback_state(), PlaybackState::Paused);
        assert_eq!(host.position_ms(), 1500);
        assert_eq!(host.subtitle_text().as_deref(), Some("altyazı"));
    }
}
