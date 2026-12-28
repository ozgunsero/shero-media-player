//! libmpv video yüzeyi: OpenGL render API ile egui penceresi içine çizim.
//!
//! Akış: libmpv, `RenderContext` üzerinden kendi kare tamponunu kendi FBO'sunda üretir
//! (boyut = oynatma alanının piksel boyutu). Kare, egui'nin `PaintCallback`'i içinde
//! ara bir FBO'ya çizilir, sonra `glBlitFramebuffer` ile oynatma alanına kopyalanır.
//! Her boyamada render çağrılır (egui framebuffer'ı temizlediği için); GL durumu
//! (framebuffer, viewport, scissor, texture bağlaması) çağrı öncesi/sonrası geri yüklenir.

use i18n::tr;
use std::ffi::{c_void, CStr};
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, MutexGuard};

use eframe::egui;
use eframe::glow::{self, HasContext};
use player_core::{AppConfig, MpvLibrary, Player, PlayerOptions, RenderContext};

use crate::config::UiConfig;

/// Oynatıcı ve video yüzeyi. `video` her boyamada ve kapanışta kilitlenir.
pub struct Engine {
    pub player: Arc<Player>,
    pub video: Arc<Mutex<SharedVideo>>,
}

struct Target {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    w: i32,
    h: i32,
}

/// GL kaynaklarına yalnızca GL/UI thread'inden erişilir; `Mutex` dışarıdan
/// erişimi tek seferde tutar.
pub struct SharedVideo {
    ctx: Option<RenderContext>,
    target: Option<Target>,
}

// SAFETY: `RenderContext` ham işaretçiler taşır, ama tüm erişim `Mutex` arkasında ve
// yalnızca OpenGL bağlamının güncel olduğu thread'de (eframe paint/on_exit) yapılır.
unsafe impl Send for SharedVideo {}

/// Uygulama ayarlarından libmpv'ye giden çekirdek yapılandırma.
pub fn core_config(ui: &UiConfig) -> AppConfig {
    let mut core = AppConfig::default();
    core.playback.hwdec = ui.playback.hwdec.clone();
    core.audio.output_device = if ui.audio.device.is_empty() { "auto".into() } else { ui.audio.device.clone() };
    core.playback.cache_secs = ui.advanced.cache_secs;
    core.advanced.log_level = ui.advanced.log_level.clone();
    for line in ui.advanced.extra_mpv_args.lines() {
        let line = line.trim().trim_start_matches("--");
        if let Some((k, v)) = line.split_once('=') {
            if !k.trim().is_empty() {
                core.advanced.mpv_options.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    core
}

/// libmpv'yi yükler, render modunda oynatıcı başlatır ve render context'i kurar.
/// Hata durumunda kullanıcıya gösterilecek net bir metin döner.
pub fn init(cc: &eframe::CreationContext<'_>, ui_cfg: &UiConfig) -> Result<Engine, String> {
    let lib = MpvLibrary::load(None).map_err(|e| e.to_string())?;
    let core = core_config(ui_cfg);
    let opts = PlayerOptions {
        render_api: true,
        ..PlayerOptions::from_config(&core)
    };
    // Arc yalnızca UI (GL) thread'inde paylaşılır; Player Send/Sync değildir ama bu kullanım güvenlidir.
    #[allow(clippy::arc_with_non_send_sync)]
    let player = Arc::new(Player::new(lib, &opts).map_err(|e| e.to_string())?);
    // Harici altyazıları yalnızca uygulama ekler (mpv kendi otomatik yüklemesini yapmaz: çift ekleme olmaz).
    player.set_property("sub-auto", "no").map_err(|e| e.to_string())?;

    let get_proc = cc
        .get_proc_address
        .clone()
        .ok_or_else(|| tr("OpenGL fonksiyon adresi alınamadı (glow render backend gerekli)", "could not get the OpenGL function address (the glow renderer is required)").to_string())?;
    // SAFETY: CreationContext çağrıldığında GL bağlamı güncel; proc adresleri bu bağlama ait.
    let mut ctx = unsafe {
        RenderContext::new(player.clone(), move |name: &CStr| get_proc(name) as *mut c_void)
    }
    .map_err(|e| e.to_string())?;

    let repaint = cc.egui_ctx.clone();
    ctx.set_update_callback(move || repaint.request_repaint());

    Ok(Engine {
        player,
        video: Arc::new(Mutex::new(SharedVideo { ctx: Some(ctx), target: None })),
    })
}

/// Oynatma alanını (egui rect) video ile dolduran boyama geri çağrısı.
pub fn paint_callback(video: Arc<Mutex<SharedVideo>>, rect: egui::Rect) -> egui::PaintCallback {
    egui::PaintCallback {
        rect,
        callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let mut guard: MutexGuard<'_, SharedVideo> = match video.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.draw(painter.gl(), info.viewport_in_pixels());
        })),
    }
}

impl SharedVideo {
    fn draw(&mut self, gl: &glow::Context, vp: egui::epaint::ViewportInPixels) {
        let (w, h) = (vp.width_px.max(1), vp.height_px.max(1));
        let (dst_x, dst_y) = (vp.left_px, vp.from_bottom_px);
        // SAFETY: Bu çağrı egui_glow paint geri çağrısı içinde, GL bağlamı güncelken yapılır.
        unsafe {
            let fbo = self.ensure_target(gl, w, h);
            let Some(ctx) = self.ctx.as_mut() else {
                return;
            };
            let prev_draw = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            let mut prev_viewport = [0i32; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_viewport);
            let scissor_was_on = gl.is_enabled(glow::SCISSOR_TEST);

            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, w, h);
            if let Err(e) = ctx.render(fbo.0.get() as i32, w, h, true) {
                tracing::warn!("mpv render hatası: {e}");
            }

            // Oynatma alanına kopyala, sonra GL durumunu geri yükle.
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, framebuffer_from_raw(prev_draw));
            gl.blit_framebuffer(0, 0, w, h, dst_x, dst_y, dst_x + w, dst_y + h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            gl.viewport(prev_viewport[0], prev_viewport[1], prev_viewport[2], prev_viewport[3]);
            if scissor_was_on {
                gl.enable(glow::SCISSOR_TEST);
            }
        }
    }

    /// Boyut değiştiyse ara FBO/texture yeniden oluşturulur.
    unsafe fn ensure_target(&mut self, gl: &glow::Context, w: i32, h: i32) -> glow::Framebuffer {
        let stale = self.target.as_ref().is_none_or(|t| t.w != w || t.h != h);
        if stale {
            if let Some(old) = self.target.take() {
                gl.delete_framebuffer(old.fbo);
                gl.delete_texture(old.tex);
            }
            let prev_tex = gl.get_parameter_i32(glow::TEXTURE_BINDING_2D);
            let tex = gl.create_texture().expect("GL texture oluşturulamadı");
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            let prev_fb = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            let fbo = gl.create_framebuffer().expect("GL framebuffer oluşturulamadı");
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            gl.bind_framebuffer(glow::FRAMEBUFFER, framebuffer_from_raw(prev_fb));
            gl.bind_texture(glow::TEXTURE_2D, framebuffer_texture_from_raw(prev_tex));
            self.target = Some(Target { fbo, tex, w, h });
        }
        self.target.as_ref().expect("hedef yukarıda oluşturuldu").fbo
    }

    /// Kapanışta GL kaynaklarını ve render context'i serbest bırakır.
    /// `gl` yoksa (bağlam kurulamadıysa) yalnızca render context düşürülür.
    pub fn release(&mut self, gl: Option<&glow::Context>) {
        if let (Some(gl), Some(t)) = (gl, self.target.take()) {
            // SAFETY: on_exit sırasında GL bağlamı hâlâ güncel.
            unsafe {
                gl.delete_framebuffer(t.fbo);
                gl.delete_texture(t.tex);
            }
        }
        self.ctx.take();
    }
}

fn framebuffer_from_raw(id: i32) -> Option<glow::Framebuffer> {
    NonZeroU32::new(id as u32).map(glow::NativeFramebuffer)
}

fn framebuffer_texture_from_raw(id: i32) -> Option<glow::Texture> {
    NonZeroU32::new(id as u32).map(glow::NativeTexture)
}
