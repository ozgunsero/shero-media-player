//! libmpv çalışma zamanı sarmalayıcısı.
//!
//! libmpv derleme zamanında **bağlanmaz**: DLL `libloading` ile çalışma zamanında
//! yüklenir. Bu sayede `cargo check --workspace` libmpv kurulu olmadan da geçer ve
//! DLL yoksa uygulama link hatası yerine [`CoreError::LibmpvNotFound`] döner.
//!
//! Arama sırası (Windows): `libmpv-2.dll`, `mpv-2.dll`, `libmpv.dll` — önce
//! uygulamanın yanı, sonra sistem arama yolu (PATH).
//! Config'te `advanced.libmpv_path` verilmişse yalnızca o yol denenir.
//!
//! # Kapsam ve TODO
//! * Video şu an mpv'nin kendi penceresinde ya da `wid` ile verilen bir native pencerede
//!   oynatılır.
//! * TODO(player-ui): egui içine gömme için OpenGL render API (`mpv_render_context_*`)
//!   sarmalanmalı. Bu dosyada henüz yoktur.

use i18n::tr;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

use libloading::{Library, Symbol};

use crate::config::AppConfig;
use crate::eq::EqSettings;
use crate::error::{CoreError, Result};
use crate::playback::{clamp_speed, AbLoop, SyncOffset};
use crate::render::{self, RenderSymbols};
use crate::state::{PlaybackStatus, PlayerState};
use crate::subtitle::SubtitleSelection;

/// Opak mpv istemci tanıtıcısı (`mpv_handle`).
#[repr(C)]
pub struct MpvHandle {
    _private: [u8; 0],
}

type MpvCreateFn = unsafe extern "C" fn() -> *mut MpvHandle;
type MpvInitializeFn = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type MpvTerminateDestroyFn = unsafe extern "C" fn(*mut MpvHandle);
type MpvSetStringFn = unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type MpvGetPropertyStringFn = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type MpvCommandFn = unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int;
type MpvFreeFn = unsafe extern "C" fn(*mut c_void);
type MpvErrorStringFn = unsafe extern "C" fn(c_int) -> *const c_char;

#[cfg(windows)]
const LIB_FILE_NAMES: &[&str] = &["libmpv-2.dll", "mpv-2.dll", "libmpv.dll"];
#[cfg(target_os = "macos")]
const LIB_FILE_NAMES: &[&str] = &["libmpv.2.dylib", "libmpv.dylib"];
#[cfg(all(unix, not(target_os = "macos")))]
const LIB_FILE_NAMES: &[&str] = &["libmpv.so.2", "libmpv.so.1", "libmpv.so"];

/// Yüklenmiş libmpv kütüphanesi ve fonksiyon işaretçileri.
///
/// Fonksiyon işaretçileri `_lib` ile aynı ömürde tutulur; `_lib` düşmeden kullanılmamalıdır
/// (alanlar bildirildiği sırayla düşer ve `_lib` son alandır).
pub struct MpvLibrary {
    create: MpvCreateFn,
    initialize: MpvInitializeFn,
    terminate_destroy: MpvTerminateDestroyFn,
    set_option_string: MpvSetStringFn,
    set_property_string: MpvSetStringFn,
    get_property_string: MpvGetPropertyStringFn,
    command: MpvCommandFn,
    free: MpvFreeFn,
    error_string: MpvErrorStringFn,
    /// Render API sembolleri; bu libmpv sürümünde yoksa `None`.
    render: Option<RenderSymbols>,
    loaded_from: PathBuf,
    _lib: Library,
}

impl MpvLibrary {
    /// libmpv'yi yükler. `override_path` verilirse yalnızca o dosya denenir.
    pub fn load(override_path: Option<&Path>) -> Result<Self> {
        let candidates = match override_path {
            Some(p) => vec![p.to_path_buf()],
            None => default_candidates(),
        };
        let mut tried = Vec::new();
        for candidate in candidates {
            // SAFETY: Kütüphane başlatıcı kodu çalıştırabilir; yalnızca kullanıcının kendi
            // libmpv kurulumunu ya da config'te verdiği yolu yüklüyoruz.
            match unsafe { Library::new(&candidate) } {
                Ok(lib) => return Self::from_library(lib, candidate),
                Err(_) => tried.push(candidate.display().to_string()),
            }
        }
        Err(CoreError::LibmpvNotFound {
            tried: tried.join(", "),
        })
    }

    /// Yüklenen DLL'in yolu (ya da adı).
    pub fn loaded_from(&self) -> &Path {
        &self.loaded_from
    }

    /// Bu libmpv OpenGL render API'sini (`mpv_render_context_*`) sunuyor mu?
    pub fn has_render_api(&self) -> bool {
        self.render.is_some()
    }

    fn from_library(lib: Library, loaded_from: PathBuf) -> Result<Self> {
        // SAFETY: Semboller libmpv'nin C API imzalarıyla eşleşir (mpv/client.h).
        unsafe {
            Ok(Self {
                create: symbol::<MpvCreateFn>(&lib, b"mpv_create\0")?,
                initialize: symbol::<MpvInitializeFn>(&lib, b"mpv_initialize\0")?,
                terminate_destroy: symbol::<MpvTerminateDestroyFn>(&lib, b"mpv_terminate_destroy\0")?,
                set_option_string: symbol::<MpvSetStringFn>(&lib, b"mpv_set_option_string\0")?,
                set_property_string: symbol::<MpvSetStringFn>(&lib, b"mpv_set_property_string\0")?,
                get_property_string: symbol::<MpvGetPropertyStringFn>(&lib, b"mpv_get_property_string\0")?,
                command: symbol::<MpvCommandFn>(&lib, b"mpv_command\0")?,
                free: symbol::<MpvFreeFn>(&lib, b"mpv_free\0")?,
                error_string: symbol::<MpvErrorStringFn>(&lib, b"mpv_error_string\0")?,
                render: render::load_symbols(&lib),
                loaded_from,
                _lib: lib,
            })
        }
    }
}

/// Bir C sembolünü kopyalar (fonksiyon işaretçisi `Copy`'dir).
///
/// # Safety
/// `T` gerçek sembolün imzasıyla birebir eşleşmelidir.
pub(crate) unsafe fn symbol<T: Copy>(lib: &Library, name_with_nul: &'static [u8]) -> Result<T> {
    let sym: Symbol<T> = lib.get(name_with_nul).map_err(|e| {
        let name = String::from_utf8_lossy(&name_with_nul[..name_with_nul.len() - 1]).into_owned();
        CoreError::LibmpvLoad(format!("{name}: {e}"))
    })?;
    Ok(*sym)
}

fn default_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        for name in LIB_FILE_NAMES {
            out.push(dir.join(name));
        }
    }
    for name in LIB_FILE_NAMES {
        out.push(PathBuf::from(name));
    }
    out
}

/// Oynatıcı başlatma seçenekleri.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerOptions {
    /// Donanım hızlandırma (`hwdec`). Varsayılan `auto-safe`.
    pub hwdec: String,
    /// Video çıkış sürücüsü (`vo`). Varsayılan `gpu`.
    pub video_output: String,
    /// mpv mesaj log seviyesi (`msg-level all=...`).
    pub log_level: String,
    /// Videonun gömüleceği native pencere tutamacı (HWND). `None` ise mpv kendi penceresini açar.
    pub wid: Option<isize>,
    /// Ek mpv seçenekleri; `mpv_options` config'ten gelir ve öncelikli uygulanır.
    pub extra: Vec<(String, String)>,
    /// OpenGL render API modu: `vo=libmpv` kullanılır, `wid` ve `video_output` yok sayılır.
    /// Bu modda video [`crate::render::RenderContext`] ile çizilir.
    pub render_api: bool,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self {
            hwdec: "auto-safe".to_string(),
            video_output: "gpu".to_string(),
            log_level: "warn".to_string(),
            wid: None,
            extra: Vec::new(),
            render_api: false,
        }
    }
}

impl PlayerOptions {
    /// Uygulama config'inden başlatma seçenekleri üretir.
    pub fn from_config(config: &AppConfig) -> Self {
        let mut extra = vec![
            ("cache-secs".to_string(), config.playback.cache_secs.to_string()),
            ("audio-device".to_string(), config.audio.output_device.clone()),
        ];
        extra.extend(
            config
                .advanced
                .mpv_options
                .iter()
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        Self {
            hwdec: config.playback.hwdec.clone(),
            log_level: config.advanced.log_level.clone(),
            extra,
            ..Self::default()
        }
    }
}

/// Çalışan bir libmpv örneği. Drop edildiğinde `mpv_terminate_destroy` çağrılır.
pub struct Player {
    lib: MpvLibrary,
    handle: *mut MpvHandle,
}

// SAFETY: libmpv API çağrıları belgeye göre thread-safe'tir ve tanıtıcıya yalnızca
// `&self`/`&mut self` üzerinden erişiyoruz. `Sync` bilinçli olarak uygulanmadı.
unsafe impl Send for Player {}

impl Player {
    /// Yeni bir mpv örneği oluşturur ve başlatır.
    pub fn new(lib: MpvLibrary, options: &PlayerOptions) -> Result<Self> {
        // SAFETY: create fonksiyonu parametre almaz; NULL dönüşü aşağıda kontrol edilir.
        let handle = unsafe { (lib.create)() };
        if handle.is_null() {
            return Err(CoreError::Mpv {
                op: "mpv_create",
                code: -1,
                message: tr("mpv örneği oluşturulamadı", "could not create the mpv instance").to_string(),
            });
        }
        // Hata durumunda `player` düşer ve handle serbest bırakılır.
        let player = Player { lib, handle };

        player.set_option("terminal", "no")?;
        player.set_option("msg-level", &format!("all={}", options.log_level))?;
        player.set_option("idle", "yes")?;
        player.set_option("keep-open", "yes")?;
        if options.render_api {
            player.set_option("vo", "libmpv")?;
        } else {
            player.set_option("vo", &options.video_output)?;
        }
        if let Err(err) = player.set_option("hwdec", &options.hwdec) {
            tracing::warn!(error = %err, hwdec = %options.hwdec, "geçersiz hwdec, auto-safe kullanılıyor");
            player.set_option("hwdec", "auto-safe")?;
        }
        if let Some(wid) = options.wid.filter(|_| !options.render_api) {
            player.set_option("wid", &wid.to_string())?;
        }
        for (name, value) in &options.extra {
            player.set_option(name, value).map_err(|err| {
                tracing::error!(option = %name, error = %err, "mpv seçeneği uygulanamadı");
                err
            })?;
        }

        player.check("mpv_initialize", unsafe { (player.lib.initialize)(player.handle) })?;
        tracing::info!(library = %player.lib.loaded_from().display(), "libmpv başlatıldı");
        Ok(player)
    }

    /// Yüklenen libmpv'nin sürüm metni (`mpv-version` özelliği).
    pub fn version(&self) -> Option<String> {
        self.get_property("mpv-version")
    }

    /// Verilen config'in oynatıcı ayarlarını uygular (ses, altyazı görünümü, kodlama).
    pub fn apply_config(&self, config: &AppConfig) -> Result<()> {
        self.set_volume(config.playback.volume)?;
        self.set_speed(config.playback.speed)?;
        self.set_eq(&config.audio.eq)?;
        self.set_sync_offset(&SyncOffset {
            audio_ms: config.audio.sync_offset_ms,
            subtitle_ms: config.subtitle.delay_ms,
        })?;
        let s = &config.subtitle;
        self.set_property("sub-font", &s.font)?;
        self.set_property("sub-font-size", &s.size.to_string())?;
        self.set_property("sub-color", &s.color)?;
        self.set_property("sub-border-color", &s.border_color)?;
        self.set_property("sub-border-size", &format!("{:.2}", s.border_size))?;
        let codepage = crate::subtitle::SubtitleEncoding::from_config(&s.encoding)
            .map(|e| e.mpv_codepage())
            .unwrap_or("auto");
        self.set_property("sub-codepage", codepage)?;
        Ok(())
    }

    /// Dosya veya URL'yi yükler ve hemen oynatmaya başlar.
    pub fn load_file(&self, location: &str) -> Result<()> {
        self.command(&["loadfile", location, "replace"])
    }

    /// Oynatmayı durdurur ve dosyayı boşaltır.
    pub fn stop(&self) -> Result<()> {
        self.command(&["stop"])
    }

    /// Duraklatır (`true`) ya da devam ettirir (`false`).
    pub fn set_paused(&self, paused: bool) -> Result<()> {
        self.set_property("pause", yes_no(paused))
    }

    /// Duraklat / devam et geçişi.
    pub fn toggle_pause(&self) -> Result<()> {
        self.command(&["cycle", "pause"])
    }

    /// Göreli arama (saniye, negatif geri sarar).
    pub fn seek_relative(&self, secs: f64) -> Result<()> {
        self.command(&["seek", &format!("{secs:.3}"), "relative+exact"])
    }

    /// Mutlak arama (saniye).
    pub fn seek_absolute(&self, secs: f64) -> Result<()> {
        self.command(&["seek", &format!("{:.3}", secs.max(0.0)), "absolute+exact"])
    }

    /// Bir kare ileri (duraklatır).
    pub fn frame_step(&self) -> Result<()> {
        self.command(&["frame-step"])
    }

    /// Bir kare geri (duraklatır).
    pub fn frame_back_step(&self) -> Result<()> {
        self.command(&["frame-back-step"])
    }

    /// Oynatma hızını ayarlar (`[0.25, 4.0]` aralığına sıkıştırılır).
    pub fn set_speed(&self, speed: f64) -> Result<()> {
        self.set_property("speed", &format!("{:.3}", clamp_speed(speed)))
    }

    /// Ses seviyesini ayarlar (0-150).
    pub fn set_volume(&self, volume: f64) -> Result<()> {
        self.set_property("volume", &format!("{:.1}", volume.clamp(0.0, 150.0)))
    }

    /// Ses/video ve altyazı senkron kaydırmasını uygular.
    pub fn set_sync_offset(&self, offset: &SyncOffset) -> Result<()> {
        self.set_property("audio-delay", &format!("{:.3}", offset.audio_secs()))?;
        self.set_property("sub-delay", &format!("{:.3}", offset.subtitle_secs()))
    }

    /// Birincil ve ikincil altyazı izlerini uygular.
    pub fn set_subtitles(&self, selection: &SubtitleSelection) -> Result<()> {
        self.set_property("sid", &selection.mpv_sid())?;
        self.set_property("secondary-sid", &selection.mpv_secondary_sid())
    }

    /// A-B döngüsünü uygular (`ab-loop-a` / `ab-loop-b`).
    pub fn set_ab_loop(&self, ab: &AbLoop) -> Result<()> {
        let (a, b) = ab.mpv_values();
        self.set_property("ab-loop-a", &a)?;
        self.set_property("ab-loop-b", &b)
    }

    /// Ekolayzır filtresini uygular. Bypass ya da tüm bantlar 0 ise filtre temizlenir.
    pub fn set_eq(&self, eq: &EqSettings) -> Result<()> {
        self.set_property("af", &eq.mpv_af_value())
    }

    /// Ses çıkış cihazını değiştirir (`auto` varsayılan).
    pub fn set_audio_device(&self, device: &str) -> Result<()> {
        self.set_property("audio-device", device)
    }

    /// Geçerli kareyi dosyaya kaydeder (biçim uzantıdan çıkarılır: png, jpg, webp).
    pub fn screenshot(&self, path: &Path) -> Result<()> {
        let text = path.to_str().ok_or_else(|| {
            CoreError::InvalidArgument(tr("ekran görüntüsü yolu UTF-8 olmalı", "the screenshot path must be UTF-8").to_string())
        })?;
        self.command(&["screenshot-to-file", text, "video"])
    }

    /// Oynatıcının anlık durumunu okur.
    pub fn snapshot(&self) -> PlayerState {
        let flag = |name: &str| self.get_property(name).as_deref() == Some("yes");
        let status = if flag("idle-active") {
            PlaybackStatus::Idle
        } else if flag("eof-reached") {
            PlaybackStatus::Finished
        } else if flag("pause") {
            PlaybackStatus::Paused
        } else {
            PlaybackStatus::Playing
        };
        PlayerState {
            status,
            position_secs: self.get_f64("time-pos").unwrap_or(0.0),
            duration_secs: self.get_f64("duration").unwrap_or(0.0),
            speed: self.get_f64("speed").unwrap_or(1.0),
            volume: self.get_f64("volume").unwrap_or(100.0),
        }
    }

    /// Ham mpv tanıtıcısı (render modülü için).
    pub(crate) fn raw_handle(&self) -> *mut MpvHandle {
        self.handle
    }

    /// Render sembolleri (render modülü için).
    pub(crate) fn render_symbols(&self) -> Option<RenderSymbols> {
        self.lib.render
    }

    /// Bir mpv özelliğini metin olarak okur.
    pub fn get_property(&self, name: &str) -> Option<String> {
        let c_name = CString::new(name).ok()?;
        // SAFETY: Dönen işaretçi NULL olabilir; doluysa mpv_free ile serbest bırakılır.
        unsafe {
            let ptr = (self.lib.get_property_string)(self.handle, c_name.as_ptr());
            if ptr.is_null() {
                return None;
            }
            let value = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.lib.free)(ptr as *mut c_void);
            Some(value)
        }
    }

    /// Bir mpv özelliğini sayı olarak okur.
    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.get_property(name)?.trim().parse().ok()
    }

    /// Bir mpv özelliğini yazar.
    pub fn set_property(&self, name: &str, value: &str) -> Result<()> {
        let c_name = cstring(name)?;
        let c_value = cstring(value)?;
        // SAFETY: CString'ler çağrı boyunca canlıdır.
        let code = unsafe {
            (self.lib.set_property_string)(self.handle, c_name.as_ptr(), c_value.as_ptr())
        };
        self.check("mpv_set_property_string", code)
    }

    fn set_option(&self, name: &str, value: &str) -> Result<()> {
        let c_name = cstring(name)?;
        let c_value = cstring(value)?;
        // SAFETY: CString'ler çağrı boyunca canlıdır.
        let code = unsafe {
            (self.lib.set_option_string)(self.handle, c_name.as_ptr(), c_value.as_ptr())
        };
        self.check("mpv_set_option_string", code)
    }

    pub(crate) fn command(&self, args: &[&str]) -> Result<()> {
        let owned: Vec<CString> = args.iter().map(|a| cstring(a)).collect::<Result<_>>()?;
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: ptrs NULL ile biter; işaret ettiği CString'ler çağrı boyunca canlıdır.
        let code = unsafe { (self.lib.command)(self.handle, ptrs.as_ptr()) };
        self.check("mpv_command", code)
    }

    /// libmpv / render dönüş kodunu denetler (negatif = hata).
    pub(crate) fn check_code(&self, op: &'static str, code: c_int) -> Result<()> {
        self.check(op, code)
    }

    fn check(&self, op: &'static str, code: c_int) -> Result<()> {
        if code >= 0 {
            return Ok(());
        }
        // SAFETY: mpv_error_string statik bir C dizesi döndürür.
        let message = unsafe {
            let ptr = (self.lib.error_string)(code);
            if ptr.is_null() {
                tr("bilinmeyen libmpv hatası", "unknown libmpv error").to_string()
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        Err(CoreError::Mpv { op, code, message })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: handle mpv_create ile alındı ve yalnızca burada yok edilir.
            unsafe { (self.lib.terminate_destroy)(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

fn cstring(text: &str) -> Result<CString> {
    CString::new(text).map_err(|_| {
        CoreError::InvalidArgument(tr("libmpv metni NUL karakter içeremez", "libmpv text cannot contain NUL characters").to_string())
    })
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_override_library_reports_not_found() {
        let bogus = Path::new("Z:/yok-klasor/libmpv-2.dll");
        match MpvLibrary::load(Some(bogus)) {
            Err(CoreError::LibmpvNotFound { tried }) => assert!(tried.contains("libmpv-2.dll")),
            Err(other) => panic!("beklenmeyen hata: {other}"),
            Ok(_) => panic!("var olmayan DLL yüklendi"),
        }
    }

    #[test]
    fn options_from_config_include_hwdec_and_overrides() {
        let mut config = AppConfig::default();
        config.advanced.mpv_options.insert("hwdec".into(), "no".into());
        let opts = PlayerOptions::from_config(&config);
        assert_eq!(opts.hwdec, "auto-safe");
        // Özel seçenekler sona eklenir ve mpv'de son değer geçerli olur.
        assert_eq!(opts.extra.last().unwrap(), &("hwdec".to_string(), "no".to_string()));
    }

    #[test]
    fn default_options_use_auto_safe() {
        assert_eq!(PlayerOptions::default().hwdec, "auto-safe");
    }
}
