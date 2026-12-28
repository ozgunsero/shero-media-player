//! bridge-host tarafı: istekleri okur, bir `ModuleBackend` üzerinden işletir,
//! yanıtları yazar. Bu modül süreç sınırının "sunucu" tarafıdır.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

use tracing::{debug, warn};

use crate::arch::{read_pe_header, PeArch};
use crate::error::{BridgeError, Result};
use crate::ipc::{read_frame, write_frame, AudioBlock, ErrorCode, Request, Response};

/// Yüklenmiş modüller üzerinde işlem yapan arka uç. Üretimde `LibraryBackend`,
/// testlerde ayrı bir uygulama kullanılabilir.
pub trait ModuleBackend {
    /// Modülü yükler. `Ok(true)` dönerse `winampDSPGetHeader2` sembolü bulunmuştur.
    fn load(&mut self, id: u32, path: &Path, host_arch: PeArch) -> Result<(PeArch, bool)>;
    fn process(&mut self, id: u32, block: &AudioBlock) -> Result<AudioBlock>;
    fn unload(&mut self, id: u32) -> Result<()>;
}

/// Tek bir isteği işler; ikinci değer `true` ise sunucu döngüsü sonlanır (`Shutdown`).
fn dispatch<B: ModuleBackend>(backend: &mut B, host_arch: PeArch, req: Request) -> (Response, bool) {
    match req {
        Request::Ping { nonce } => (Response::Pong { nonce, host_arch }, false),
        Request::Load { id, path } => match backend.load(id, &path, host_arch) {
            Ok((arch, dsp_symbol_found)) => (
                Response::Loaded { id, arch, dsp_symbol_found },
                false,
            ),
            Err(e) => (error_response(Some(id), &e), false),
        },
        Request::ProcessAudioBlock { id, block } => match backend.process(id, &block) {
            Ok(block) => (Response::Processed { id, block }, false),
            Err(e) => (error_response(Some(id), &e), false),
        },
        Request::Unload { id } => match backend.unload(id) {
            Ok(()) => (Response::Unloaded { id }, false),
            Err(e) => (error_response(Some(id), &e), false),
        },
        Request::Shutdown => (Response::Bye, true),
    }
}

fn error_response(id: Option<u32>, err: &BridgeError) -> Response {
    let code = match err {
        BridgeError::ArchMismatch { .. } => ErrorCode::ArchMismatch,
        BridgeError::DllNotFound(_) => ErrorCode::DllNotFound,
        BridgeError::LoadFailed(_) => ErrorCode::LoadFailed,
        BridgeError::UnknownModule(_) => ErrorCode::UnknownModule,
        BridgeError::Unsupported(_) => ErrorCode::Unsupported,
        BridgeError::Protocol(_) | BridgeError::Pe(_) => ErrorCode::BadRequest,
        _ => ErrorCode::Internal,
    };
    Response::Error { id, code, message: err.to_string() }
}

/// Stdin/stdout (veya başka bir okuyucu/yazıcı çifti) üzerinde istek döngüsü.
/// Girdi temiz kapanırsa veya `Shutdown` alınırsa `Ok(())` döner.
pub fn serve<R, W, B>(input: &mut R, output: &mut W, backend: &mut B, host_arch: PeArch) -> Result<()>
where
    R: Read,
    W: Write,
    B: ModuleBackend,
{
    loop {
        let req: Request = match read_frame(input)? {
            Some(r) => r,
            None => {
                debug!("girdi kapandı, host sonlanıyor");
                return Ok(());
            }
        };
        debug!(?req, "istek alındı");
        let (resp, stop) = dispatch(backend, host_arch, req);
        write_frame(output, &resp)?;
        if stop {
            return Ok(());
        }
    }
}

// ---------------------------------------------------------------------------
// Gerçek arka uç: libloading ile DLL yükleme
// ---------------------------------------------------------------------------

/// Winamp DSP eklentilerinin giriş noktası (sembol adı).
pub const WINAMP_DSP_HEADER_SYMBOL: &[u8] = b"winampDSPGetHeader2\0";

struct LoadedLibrary {
    // Kütüphane, modül kullanımdayken düşürülmemeli.
    _lib: libloading::Library,
    _arch: PeArch,
}

/// `libloading` ile gerçek DLL yükleyen arka uç.
///
/// TODO(winamp-dsp): `winampDSPGetHeader2` çağrılıp `winampDSPHeader` yapısı
/// okunmalı, `init`/`modify_samples`/`quit` yaşam döngüsü uygulanmalı. Şu an yalnızca
/// sembolün varlığı raporlanır ve `ProcessAudioBlock` açıkça `Unsupported` döner.
/// Ayrıca PotPlayer/KMPlayer'ın kendi API'si bu SDK'ya ait değildir; ayrı bir
/// `LegacyPluginAdapter` olarak eklenmelidir.
#[derive(Default)]
pub struct LibraryBackend {
    modules: HashMap<u32, LoadedLibrary>,
}

impl LibraryBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ModuleBackend for LibraryBackend {
    fn load(&mut self, id: u32, path: &Path, host_arch: PeArch) -> Result<(PeArch, bool)> {
        if !path.is_file() {
            return Err(BridgeError::DllNotFound(path.to_path_buf()));
        }
        let info = read_pe_header(path)?;
        if info.arch != host_arch {
            // Ayrı bir host sürecinin çözmesi gereken durum: bu host yanlış bit yüksekliğinde.
            warn!(?path, module = ?info.arch, host = ?host_arch, "bit yüksekliği uyumsuz");
            return Err(BridgeError::ArchMismatch { module: info.arch, host: host_arch });
        }
        // SAFETY: Kütüphane yüklenmesi DllMain çalıştırabilir; bu, bridge-host sürecinin
        // izolasyonu içinde yapılır ve ana uygulama süreci etkilenmez.
        let lib = unsafe { libloading::Library::new(path) }
            .map_err(|e| BridgeError::LoadFailed(format!("{}: {e}", path.display())))?;
        // SAFETY: Sembol yalnızca varlık kontrolü için alınır; çağrılmaz.
        let dsp_symbol_found = unsafe {
            lib.get::<unsafe extern "C" fn()>(WINAMP_DSP_HEADER_SYMBOL).is_ok()
        };
        self.modules.insert(id, LoadedLibrary { _lib: lib, _arch: info.arch });
        Ok((info.arch, dsp_symbol_found))
    }

    fn process(&mut self, id: u32, _block: &AudioBlock) -> Result<AudioBlock> {
        if !self.modules.contains_key(&id) {
            return Err(BridgeError::UnknownModule(id));
        }
        Err(BridgeError::Unsupported(
            "DSP ses işleme henüz uygulanmadı (TODO: winampDSPHeader ABI)".into(),
        ))
    }

    fn unload(&mut self, id: u32) -> Result<()> {
        self.modules
            .remove(&id)
            .map(|_| ())
            .ok_or(BridgeError::UnknownModule(id))
    }
}
