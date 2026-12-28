//! wasmtime tabanlı sandbox: modül derleme, host fonksiyonları, yakıt ve bellek limitleri.
//!
//! ABI (core WebAssembly modülü, Component Model değil):
//!
//! Eklenti dışa aktarır (hepsi isteğe bağlı, `memory` hariç):
//! - `memory`                         — doğrusal bellek (string alışverişi için)
//! - `shero_plugin_init() -> i32`     — yükleme sonrası bir kez çağrılır; 0 = başarılı
//! - `shero_on_timer(id: i32)`        — `timer_every` ile kaydedilen zamanlayıcı tetiklenince
//! - `shero_on_shortcut(id: i32)`     — `shortcut_bind` ile kaydedilen kısayol basılınca
//!
//! Host `shero` modülü altında fonksiyonlar sağlar (bkz. [`add_host_functions`]). WASI
//! veya başka bir modül import eden eklenti, bağlanmamış import nedeniyle yüklenmez;
//! yani dosya sistemi ve ağ erişimi yoktur.

use i18n::tr;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use wasmtime::{
    Caller, Config, Engine, Extern, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, Trap, Val,
};

use crate::error::PluginError;
use crate::host::{Permission, PlayerHost};
use crate::manifest::PluginManifest;

/// Host API hata kodları (negatif dönüşler).
pub const ERR_DENIED: i32 = -1;
pub const ERR_BAD_MEMORY: i32 = -2;
pub const ERR_INVALID: i32 = -3;
pub const ERR_BUFFER_TOO_SMALL: i32 = -4;

/// Host'tan okunabilecek tek bir string'in en fazla bayt sayısı.
pub const MAX_STRING_BYTES: usize = 4096;
/// `timer_every` için en küçük aralık (ms).
pub const MIN_TIMER_INTERVAL_MS: i64 = 100;

/// Tüm eklentiler arasında paylaşılan oynatıcı host'u.
pub type SharedHost = Arc<Mutex<dyn PlayerHost>>;

/// Sandbox kaynak limitleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxConfig {
    /// Eklentinin doğrusal belleğinin üst sınırı (bayt).
    pub memory_limit_bytes: usize,
    /// Her dışa aktarılmış fonksiyon çağrısına verilen yakıt bütçesi.
    /// Bütçe bitince çağrı `PluginError::OutOfFuel` ile sonlandırılır.
    pub fuel_per_call: u64,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            memory_limit_bytes: 16 * 1024 * 1024,
            fuel_per_call: 10_000_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimerReg {
    pub id: i32,
    pub interval_ms: i64,
    pub next_due_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShortcutReg {
    pub key: String,
    pub id: i32,
}

/// Her eklentinin `Store`'unda tutulan durum.
pub struct PluginState {
    pub(crate) plugin_id: String,
    pub(crate) permissions: HashSet<Permission>,
    pub(crate) host: SharedHost,
    pub(crate) limits: StoreLimits,
    /// Son çağrının zamanı (ms); `timer_every` ilk tetiklenme zamanını buradan hesaplar.
    pub(crate) now_ms: i64,
    pub(crate) timers: Vec<TimerReg>,
    pub(crate) shortcuts: Vec<ShortcutReg>,
}

impl PluginState {
    fn allowed(&self, perm: Permission) -> bool {
        self.permissions.contains(&perm)
    }

    fn deny(&self, api: &str) -> i32 {
        tracing::warn!(plugin = %self.plugin_id, api, "eklenti izinsiz host API çağrısı yaptı");
        ERR_DENIED
    }

    fn with_host<R>(&self, f: impl FnOnce(&mut dyn PlayerHost) -> R) -> R {
        let mut guard = self.host.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut *guard)
    }
}

/// Derlenmiş wasmtime motoru; paylaşılan host ve sandbox ayarlarını tutar.
pub struct WasmEngine {
    engine: Engine,
    host: SharedHost,
    config: SandboxConfig,
}

impl WasmEngine {
    pub fn new(host: SharedHost, config: SandboxConfig) -> Result<Self, PluginError> {
        let mut wt = Config::new();
        wt.consume_fuel(true);
        let engine = Engine::new(&wt).map_err(wasm_err)?;
        Ok(Self {
            engine,
            host,
            config,
        })
    }

    pub fn config(&self) -> SandboxConfig {
        self.config
    }

    /// `.wasm` ikili verisini (veya WAT metnini) derler ve bir eklenti örneği oluşturur.
    /// Başlangıç (start) fonksiyonları da yakıt bütçesiyle çalışır.
    pub fn instantiate(
        &self,
        manifest: &PluginManifest,
        wasm: impl AsRef<[u8]>,
    ) -> Result<PluginRuntime, PluginError> {
        let module = Module::new(&self.engine, wasm).map_err(wasm_err)?;

        let mut linker: Linker<PluginState> = Linker::new(&self.engine);
        add_host_functions(&mut linker)?;

        let state = PluginState {
            plugin_id: manifest.id.clone(),
            permissions: manifest.permissions.iter().copied().collect(),
            host: Arc::clone(&self.host),
            limits: StoreLimitsBuilder::new()
                .memory_size(self.config.memory_limit_bytes)
                .build(),
            now_ms: 0,
            timers: Vec::new(),
            shortcuts: Vec::new(),
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(self.config.fuel_per_call).map_err(wasm_err)?;

        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|e| {
                if e.downcast_ref::<Trap>().is_some() {
                    classify(e, tr("başlatma", "start"))
                } else {
                    // Bağlanmamış import (ör. WASI) gibi yükleme hataları.
                    wasm_err(e)
                }
            })?;

        Ok(PluginRuntime {
            store,
            instance,
            fuel_per_call: self.config.fuel_per_call,
            plugin_id: manifest.id.clone(),
        })
    }
}

/// Yüklenmiş ve başlatılmış bir eklenti örneği.
pub struct PluginRuntime {
    store: Store<PluginState>,
    instance: Instance,
    fuel_per_call: u64,
    plugin_id: String,
}

impl PluginRuntime {
    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    /// Kayıtlı zamanlayıcı sayısı.
    pub fn timer_count(&self) -> usize {
        self.store.data().timers.len()
    }

    /// `shero_plugin_init` varsa çağırır. Eksikse sessizce başarılı sayılır.
    pub fn call_init(&mut self, now_ms: i64) -> Result<(), PluginError> {
        self.store.data_mut().now_ms = now_ms;
        match self.call_export("shero_plugin_init", &[])? {
            None | Some(0) => Ok(()),
            Some(code) => Err(PluginError::InitFailed(code)),
        }
    }

    /// Zamanı `now_ms` olan zamanlayıcıları ilerletir. Vadesi gelen her zamanlayıcının
    /// `shero_on_timer` fonksiyonunu çağırır; tetiklenen zamanlayıcı sayısını döndürür.
    pub fn tick(&mut self, now_ms: i64) -> Result<usize, PluginError> {
        self.store.data_mut().now_ms = now_ms;
        let mut due = Vec::new();
        for t in &mut self.store.data_mut().timers {
            if t.next_due_ms <= now_ms {
                due.push(t.id);
                t.next_due_ms = now_ms + t.interval_ms;
            }
        }
        for id in &due {
            self.call_export("shero_on_timer", &[Val::I32(*id)])?;
        }
        Ok(due.len())
    }

    /// `key` ile eşleşen kısayolların `shero_on_shortcut` fonksiyonunu çağırır.
    pub fn dispatch_shortcut(&mut self, key: &str, now_ms: i64) -> Result<usize, PluginError> {
        self.store.data_mut().now_ms = now_ms;
        let ids: Vec<i32> = self
            .store
            .data()
            .shortcuts
            .iter()
            .filter(|s| s.key.eq_ignore_ascii_case(key))
            .map(|s| s.id)
            .collect();
        for id in &ids {
            self.call_export("shero_on_shortcut", &[Val::I32(*id)])?;
        }
        Ok(ids.len())
    }

    /// Dışa aktarılmış bir fonksiyonu yeni bir yakıt bütçesiyle çağırır.
    /// Fonksiyon yoksa `Ok(None)`, varsa ilk dönüş değerini (yoksa 0) döndürür.
    fn call_export(&mut self, name: &str, args: &[Val]) -> Result<Option<i32>, PluginError> {
        let Some(func) = self.instance.get_func(&mut self.store, name) else {
            return Ok(None);
        };
        self.store
            .set_fuel(self.fuel_per_call)
            .map_err(wasm_err)?;
        let result_count = func.ty(&self.store).results().len();
        let mut results = vec![Val::I32(0); result_count];
        func.call(&mut self.store, args, &mut results)
            .map_err(|e| classify(e, name))?;
        Ok(Some(match results.first() {
            Some(Val::I32(v)) => *v,
            _ => 0,
        }))
    }
}

fn wasm_err(e: impl std::fmt::Display) -> PluginError {
    PluginError::Wasm(e.to_string())
}

fn classify(e: wasmtime::Error, context: &str) -> PluginError {
    if matches!(e.downcast_ref::<Trap>(), Some(Trap::OutOfFuel)) {
        PluginError::OutOfFuel
    } else {
        PluginError::Runtime(format!("{context}: {e}"))
    }
}

// ---------------------------------------------------------------------------
// Host fonksiyonları
// ---------------------------------------------------------------------------

fn guest_memory(caller: &mut Caller<'_, PluginState>) -> Option<Memory> {
    match caller.get_export("memory") {
        Some(Extern::Memory(m)) => Some(m),
        _ => None,
    }
}

/// Eklentinin belleğinden `[ptr, ptr+len)` aralığını okur.
fn read_guest(caller: &mut Caller<'_, PluginState>, ptr: i32, len: i32) -> Result<Vec<u8>, i32> {
    if ptr < 0 || len < 0 || len as usize > MAX_STRING_BYTES {
        return Err(ERR_INVALID);
    }
    let mem = guest_memory(caller).ok_or(ERR_BAD_MEMORY)?;
    let mut buf = vec![0u8; len as usize];
    mem.read(&*caller, ptr as usize, &mut buf)
        .map_err(|_| ERR_BAD_MEMORY)?;
    Ok(buf)
}

fn read_guest_string(caller: &mut Caller<'_, PluginState>, ptr: i32, len: i32) -> Result<String, i32> {
    let bytes = read_guest(caller, ptr, len)?;
    String::from_utf8(bytes).map_err(|_| ERR_INVALID)
}

/// `shero` modülündeki host API'yi linker'a ekler.
///
/// Her fonksiyon önce ilgili izni kontrol eder; izin yoksa `ERR_DENIED` döner ve
/// oynatıcıya hiçbir şey yapılmaz.
pub fn add_host_functions(linker: &mut Linker<PluginState>) -> Result<(), PluginError> {
    const M: &str = "shero";
    let map = |e: wasmtime::Error| wasm_err(e);

    // --- OSD -------------------------------------------------------------
    linker
        .func_wrap(M, "osd_show", |mut caller: Caller<'_, PluginState>, ptr: i32, len: i32| -> i32 {
            if !caller.data().allowed(Permission::Osd) {
                return caller.data().deny("osd_show");
            }
            let text = match read_guest_string(&mut caller, ptr, len) {
                Ok(t) => t,
                Err(code) => return code,
            };
            caller.data().with_host(|h| h.show_osd(&text));
            0
        })
        .map_err(map)?;

    // --- Oynatma durumu (okuma) -------------------------------------------
    linker
        .func_wrap(M, "playback_state", |caller: Caller<'_, PluginState>| -> i32 {
            if !caller.data().allowed(Permission::PlaybackRead) {
                return caller.data().deny("playback_state");
            }
            caller.data().with_host(|h| h.playback_state().code())
        })
        .map_err(map)?;

    linker
        .func_wrap(M, "playback_position_ms", |caller: Caller<'_, PluginState>| -> i64 {
            if !caller.data().allowed(Permission::PlaybackRead) {
                return caller.data().deny("playback_position_ms") as i64;
            }
            caller.data().with_host(|h| h.position_ms())
        })
        .map_err(map)?;

    linker
        .func_wrap(M, "playback_duration_ms", |caller: Caller<'_, PluginState>| -> i64 {
            if !caller.data().allowed(Permission::PlaybackRead) {
                return caller.data().deny("playback_duration_ms") as i64;
            }
            caller.data().with_host(|h| h.duration_ms())
        })
        .map_err(map)?;

    // --- Oynatma kontrolü ---------------------------------------------------
    linker
        .func_wrap(M, "playback_play", |caller: Caller<'_, PluginState>| -> i32 {
            if !caller.data().allowed(Permission::PlaybackControl) {
                return caller.data().deny("playback_play");
            }
            caller.data().with_host(|h| h.play());
            0
        })
        .map_err(map)?;

    linker
        .func_wrap(M, "playback_pause", |caller: Caller<'_, PluginState>| -> i32 {
            if !caller.data().allowed(Permission::PlaybackControl) {
                return caller.data().deny("playback_pause");
            }
            caller.data().with_host(|h| h.pause());
            0
        })
        .map_err(map)?;

    linker
        .func_wrap(M, "playback_seek_ms", |caller: Caller<'_, PluginState>, ms: i64| -> i32 {
            if !caller.data().allowed(Permission::PlaybackControl) {
                return caller.data().deny("playback_seek_ms");
            }
            if ms < 0 {
                return ERR_INVALID;
            }
            caller.data().with_host(|h| h.seek_ms(ms));
            0
        })
        .map_err(map)?;

    // --- Altyazı ------------------------------------------------------------
    // Altyazı metnini eklentinin belleğindeki [ptr, ptr+cap) alanına UTF-8 olarak yazar.
    // Dönüş: yazılan bayt sayısı; altyazı yoksa 0; hata durumunda negatif kod.
    linker
        .func_wrap(
            M,
            "subtitle_text",
            |mut caller: Caller<'_, PluginState>, ptr: i32, cap: i32| -> i32 {
                if !caller.data().allowed(Permission::SubtitlesRead) {
                    return caller.data().deny("subtitle_text");
                }
                if ptr < 0 || cap < 0 {
                    return ERR_INVALID;
                }
                let Some(text) = caller.data().with_host(|h| h.subtitle_text()) else {
                    return 0;
                };
                let bytes = text.as_bytes();
                if bytes.len() > cap as usize {
                    return ERR_BUFFER_TOO_SMALL;
                }
                let Some(mem) = guest_memory(&mut caller) else {
                    return ERR_BAD_MEMORY;
                };
                if mem.write(&mut caller, ptr as usize, bytes).is_err() {
                    return ERR_BAD_MEMORY;
                }
                bytes.len() as i32
            },
        )
        .map_err(map)?;

    // --- Zamanlayıcı ----------------------------------------------------------
    linker
        .func_wrap(
            M,
            "timer_every",
            |mut caller: Caller<'_, PluginState>, interval_ms: i64, timer_id: i32| -> i32 {
                if !caller.data().allowed(Permission::Timer) {
                    return caller.data().deny("timer_every");
                }
                if interval_ms < MIN_TIMER_INTERVAL_MS {
                    return ERR_INVALID;
                }
                let state = caller.data_mut();
                let next_due_ms = state.now_ms + interval_ms;
                state.timers.retain(|t| t.id != timer_id);
                state.timers.push(TimerReg {
                    id: timer_id,
                    interval_ms,
                    next_due_ms,
                });
                0
            },
        )
        .map_err(map)?;

    // --- Kısayol --------------------------------------------------------------
    linker
        .func_wrap(
            M,
            "shortcut_bind",
            |mut caller: Caller<'_, PluginState>, ptr: i32, len: i32, shortcut_id: i32| -> i32 {
                if !caller.data().allowed(Permission::Shortcut) {
                    return caller.data().deny("shortcut_bind");
                }
                let key = match read_guest_string(&mut caller, ptr, len) {
                    Ok(k) if !k.trim().is_empty() => k,
                    Ok(_) => return ERR_INVALID,
                    Err(code) => return code,
                };
                let state = caller.data_mut();
                state.shortcuts.retain(|s| s.id != shortcut_id);
                state.shortcuts.push(ShortcutReg {
                    key,
                    id: shortcut_id,
                });
                0
            },
        )
        .map_err(map)?;

    Ok(())
}
