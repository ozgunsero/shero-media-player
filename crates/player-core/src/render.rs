//! mpv OpenGL render API sarmalayıcısı.
//!
//! Sabitler ve imzalar resmi `include/mpv/render.h` ve `include/mpv/render_gl.h`
//! başlıklarıyla karşılaştırıldı (mpv master). `MPV_RENDER_API_TYPE_OPENGL` değeri
//! `"opengl"` olarak kullanılır (başlıkta metin değeri yazmıyor; bu değer yaygın
//! kullanımdan alındı).
//!
//! # Kullanım ilkeleri
//! * Render modunda oynatıcı `vo=libmpv` ile başlatılır ([`PlayerOptions::render_api`]).
//! * [`RenderContext`] bir `Arc<Player>` tutar: oynatıcı, render context'ten sonra düşer
//!   (Arc sayesinde); self-referans/lifetime gerekmez.
//! * Render context, oluşturulduğu ve serbest bırakıldığı OpenGL bağlamı güncelken
//!   kullanılmalıdır. Bu bir sürücü sözleşmesidir; Rust tipi ile ifade edilemediği için
//!   `new` ve `render` `unsafe`'tir.
//! * Güncelleme callback'i mpv'nin herhangi bir iş parçacığından çağrılabilir. Callback
//!   içinde mpv API'si çağrılmaz; yalnızca yeniden çizim istenir.

use i18n::tr;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;
use std::sync::Arc;

use crate::error::{CoreError, Result};
use crate::mpv::{symbol, MpvHandle, Player};

/// Opak `mpv_render_context` tanıtıcısı.
#[repr(C)]
pub struct RenderCtx {
    _private: [u8; 0],
}

/// `mpv_render_param_type` değerleri (render.h).
pub const PARAM_INVALID: c_int = 0;
pub const PARAM_API_TYPE: c_int = 1;
pub const PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const PARAM_OPENGL_FBO: c_int = 3;
pub const PARAM_FLIP_Y: c_int = 4;

/// `MPV_RENDER_UPDATE_FRAME` bayrağı (`1 << 0`).
pub const UPDATE_FRAME: u64 = 1 << 0;

/// `MPV_RENDER_API_TYPE_OPENGL` değeri.
pub const API_TYPE_OPENGL: &str = "opengl";

/// `mpv_render_param { enum type; void *data; }`
#[repr(C)]
pub(crate) struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

/// `mpv_opengl_init_params` (render_gl.h).
#[repr(C)]
struct OpenGlInitParams {
    get_proc_address: Option<GetProcAddressFn>,
    get_proc_address_ctx: *mut c_void,
}

/// `mpv_opengl_fbo` (render_gl.h).
#[repr(C)]
struct OpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

/// `void *(*get_proc_address)(void *ctx, const char *name)`
pub(crate) type GetProcAddressFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
/// `void (*mpv_render_update_fn)(void *cb_ctx)`
pub(crate) type UpdateFn = unsafe extern "C" fn(*mut c_void);

pub(crate) type RenderCreateFn =
    unsafe extern "C" fn(*mut *mut RenderCtx, *mut MpvHandle, *mut RenderParam) -> c_int;
pub(crate) type RenderSetUpdateCallbackFn =
    unsafe extern "C" fn(*mut RenderCtx, Option<UpdateFn>, *mut c_void);
pub(crate) type RenderUpdateFn = unsafe extern "C" fn(*mut RenderCtx) -> u64;
pub(crate) type RenderRenderFn = unsafe extern "C" fn(*mut RenderCtx, *mut RenderParam) -> c_int;
pub(crate) type RenderReportSwapFn = unsafe extern "C" fn(*mut RenderCtx);
pub(crate) type RenderFreeFn = unsafe extern "C" fn(*mut RenderCtx);

/// Render API fonksiyon işaretçileri. DLL'de yoksa `None` olur.
#[derive(Clone, Copy)]
pub(crate) struct RenderSymbols {
    pub create: RenderCreateFn,
    pub set_update_callback: RenderSetUpdateCallbackFn,
    pub update: RenderUpdateFn,
    pub render: RenderRenderFn,
    pub report_swap: RenderReportSwapFn,
    pub free: RenderFreeFn,
}

/// Tüm render sembollerini yükler; biri eksikse `None`.
///
/// # Safety
/// Semboller libmpv'nin render.h imzalarıyla eşleşmelidir.
pub(crate) unsafe fn load_symbols(lib: &libloading::Library) -> Option<RenderSymbols> {
    Some(RenderSymbols {
        create: symbol::<RenderCreateFn>(lib, b"mpv_render_context_create\0").ok()?,
        set_update_callback: symbol::<RenderSetUpdateCallbackFn>(
            lib,
            b"mpv_render_context_set_update_callback\0",
        )
        .ok()?,
        update: symbol::<RenderUpdateFn>(lib, b"mpv_render_context_update\0").ok()?,
        render: symbol::<RenderRenderFn>(lib, b"mpv_render_context_render\0").ok()?,
        report_swap: symbol::<RenderReportSwapFn>(lib, b"mpv_render_context_report_swap\0").ok()?,
        free: symbol::<RenderFreeFn>(lib, b"mpv_render_context_free\0").ok()?,
    })
}

type ProcAddrFn = dyn Fn(&CStr) -> *mut c_void;
type UpdateCb = dyn Fn() + Send + Sync;

/// `mpv_get_proc_address` köprüsü. `ctx`, `Box<Box<ProcAddrFn>>` değerine işaret eder.
unsafe extern "C" fn get_proc_trampoline(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    let f = &*(ctx as *const Box<ProcAddrFn>);
    f(CStr::from_ptr(name))
}

/// Güncelleme callback köprüsü. `cb_ctx`, `Box<Box<UpdateCb>>` değerine işaret eder.
/// Yalnızca kullanıcı closure'ını çağırır; mpv API'sine dokunmaz.
unsafe extern "C" fn update_trampoline(cb_ctx: *mut c_void) {
    if cb_ctx.is_null() {
        return;
    }
    let f = &*(cb_ctx as *const Box<UpdateCb>);
    f();
}

/// Bir [`Player`] için OpenGL render context. Drop edildiğinde callback temizlenir ve
/// `mpv_render_context_free` çağrılır.
pub struct RenderContext {
    player: Arc<Player>,
    ctx: *mut RenderCtx,
    syms: RenderSymbols,
    // Bu kutular mpv'ye verilen C işaretçilerinin ömrünü uzatır; taşınmamalı.
    _proc_addr: Box<Box<ProcAddrFn>>,
    update_cb: Option<Box<Box<UpdateCb>>>,
}

impl RenderContext {
    /// Render context oluşturur. Oynatıcı [`PlayerOptions::render_api`](crate::mpv::PlayerOptions::render_api)
    /// ile başlatılmış olmalıdır.
    ///
    /// # Safety
    /// `get_proc_address` çağrıldığında bir OpenGL bağlamı bu iş parçacığında güncel olmalı
    /// ve döndürdüğü işaretçiler o bağlamın fonksiyonları olmalıdır. Render API sembolleri
    /// DLL'de yoksa `LibmpvLoad` hatası döner.
    pub unsafe fn new<F>(player: Arc<Player>, get_proc_address: F) -> Result<Self>
    where
        F: Fn(&CStr) -> *mut c_void + 'static,
    {
        let syms = player.render_symbols().ok_or_else(|| {
            CoreError::LibmpvLoad(
                tr("bu libmpv sürümünde render API (mpv_render_context_*) yok", "this libmpv version has no render API (mpv_render_context_*)").to_string(),
            )
        })?;
        let proc_addr: Box<Box<ProcAddrFn>> = Box::new(Box::new(get_proc_address));
        let proc_ctx = &*proc_addr as *const Box<ProcAddrFn> as *mut c_void;
        let init = OpenGlInitParams {
            get_proc_address: Some(get_proc_trampoline),
            get_proc_address_ctx: proc_ctx,
        };
        let api = CString::new(API_TYPE_OPENGL).expect("sabit dize NUL içermez");
        let mut params = [
            RenderParam {
                kind: PARAM_API_TYPE,
                data: api.as_ptr() as *mut c_void,
            },
            RenderParam {
                kind: PARAM_OPENGL_INIT_PARAMS,
                data: &init as *const OpenGlInitParams as *mut c_void,
            },
            RenderParam {
                kind: PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let mut ctx: *mut RenderCtx = ptr::null_mut();
        let code = (syms.create)(&mut ctx, player.raw_handle(), params.as_mut_ptr());
        player.check_code("mpv_render_context_create", code)?;
        if ctx.is_null() {
            return Err(CoreError::Mpv {
                op: "mpv_render_context_create",
                code: -1,
                message: tr("render context NULL döndü", "the render context came back NULL").to_string(),
            });
        }
        Ok(Self {
            player,
            ctx,
            syms,
            _proc_addr: proc_addr,
            update_cb: None,
        })
    }

    /// Ödünç alınan oynatıcı.
    pub fn player(&self) -> &Player {
        &self.player
    }

    /// Yeniden çizim callback'ini ayarlar. Callback yalnızca yeniden çizim istemelidir
    /// (ör. `egui::Context::request_repaint`); içinde mpv API'si çağrılmamalıdır.
    pub fn set_update_callback<F>(&mut self, callback: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        // Önce mpv'ye NULL verilir; böylece eski callback verisi serbest bırakılmadan önce
        // mpv onu çağırmaz.
        unsafe { (self.syms.set_update_callback)(self.ctx, None, ptr::null_mut()) };
        self.update_cb = None;
        let boxed: Box<Box<UpdateCb>> = Box::new(Box::new(callback));
        let ptr = &*boxed as *const Box<UpdateCb> as *mut c_void;
        unsafe { (self.syms.set_update_callback)(self.ctx, Some(update_trampoline), ptr) };
        self.update_cb = Some(boxed);
    }

    /// Yeni bir kare gerekip gerekmediğini döndürür (`mpv_render_context_update`).
    /// Bu çağrı mpv API'sidir; callback'in içinden değil, çizim döngüsünden yapılmalıdır.
    pub fn needs_frame(&self) -> bool {
        let flags = unsafe { (self.syms.update)(self.ctx) };
        flags & UPDATE_FRAME != 0
    }

    /// Geçerli OpenGL framebuffer'ına (`fbo`) `width` x `height` boyutunda çizer.
    /// `internal_format` 0 bırakılır (bilinmiyor). `flip_y` çoğu GL çıktısı için `true`'dur.
    ///
    /// # Safety
    /// Bu iş parçacığında, `fbo` geçerli olan bir OpenGL bağlamı güncel olmalıdır.
    pub unsafe fn render(&mut self, fbo: i32, width: i32, height: i32, flip_y: bool) -> Result<()> {
        let mut target = OpenGlFbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip: c_int = flip_y as c_int;
        let mut params = [
            RenderParam {
                kind: PARAM_OPENGL_FBO,
                data: &mut target as *mut OpenGlFbo as *mut c_void,
            },
            RenderParam {
                kind: PARAM_FLIP_Y,
                data: &mut flip as *mut c_int as *mut c_void,
            },
            RenderParam {
                kind: PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let code = (self.syms.render)(self.ctx, params.as_mut_ptr());
        self.player.check_code("mpv_render_context_render", code)
    }

    /// Takas (swap) sonrası çağrılır (`mpv_render_context_report_swap`).
    pub fn report_swap(&self) {
        unsafe { (self.syms.report_swap)(self.ctx) };
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // Callback'i kaldır, sonra context'i serbest bırak. Bu yapı `Player`'dan önce düşer
        // (ödünç alma). Serbest bırakma, context'i oluşturan GL bağlamı güncelken yapılmalıdır.
        unsafe {
            (self.syms.set_update_callback)(self.ctx, None, ptr::null_mut());
            (self.syms.free)(self.ctx);
        }
    }
}
