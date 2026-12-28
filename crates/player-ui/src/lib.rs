//! player-ui: Shero Media Player egui/eframe arayüzü.
//!
//! Neden eframe + glow (OpenGL)? libmpv'nin OpenGL render API'si (`mpv_render_context`)
//! doğrudan bir GL bağlamı ister; glow backend'i bu bağlamı paylaşmaya uygundur.
//! Ayrıca egui düşük RAM ve hızlı açılış sağlar.

pub mod about;
pub mod app;
pub mod codecs;
pub mod config;
#[cfg(windows)]
pub mod default_apps;
pub mod eq;
pub mod host_bridge;
pub mod icons;
pub mod menu;
pub mod mpv_backend;
pub mod video;
pub mod playback;
pub mod playlist;
pub mod plugins;
pub mod settings;
pub mod settings_catalog;
pub mod shortcuts;
pub mod subtitles;
pub mod theme;
pub mod update;

use i18n::trf;
pub use app::{ShApp, APP_TITLE};

/// Başlatma seçenekleri (komut satırından gelir).
#[derive(Debug, Default, Clone)]
pub struct RunOptions {
    /// Açılışta oynatılacak dosya/URL.
    pub initial: Option<String>,
    /// Veri klasörü (config.toml, resume.json, eq_presets.json, loglar). Yoksa `%APPDATA%\SheroMediaPlayer`.
    pub data_dir: Option<std::path::PathBuf>,
}

/// Uygulamayı varsayılan seçeneklerle başlatır.
pub fn run() -> eframe::Result {
    run_with(RunOptions::default())
}

/// Günlüğü (tracing) yapılandırmadaki seviyeyle başlatır. `RUST_LOG` öncelik taşır.
/// Çıktı `logs/shero.log` dosyasına gider; dosya her açılışta yenilenir.
pub fn init_tracing(level: &str, log_dir: &std::path::Path) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| level.into());
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    let file = std::fs::create_dir_all(log_dir).and_then(|()| std::fs::File::create(log_dir.join("shero.log")));
    let _ = match file {
        Ok(f) => builder.with_ansi(false).with_writer(std::sync::Mutex::new(f)).try_init(),
        Err(_) => builder.try_init(),
    };
}

pub fn run_with(options: RunOptions) -> eframe::Result {
    let config_path = match &options.data_dir {
        Some(dir) => dir.join(config::CONFIG_FILE_NAME),
        None => config::config_file_path(),
    };
    let cfg = config::load_from(&config_path);
    i18n::set(cfg.general.language);
    let log_dir = config_path.parent().unwrap_or(std::path::Path::new(".")).join("logs");
    init_tracing(&cfg.advanced.log_level, &log_dir);
    let initial = options.initial;

    // Pencere/görev çubuğu ikonu (şeffaf PNG, derleme zamanında gömülü).
    let app_icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png"))
        .ok()
        .map(std::sync::Arc::new);

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(APP_TITLE)
        .with_inner_size([1100.0, 680.0])
        .with_min_inner_size([640.0, 400.0])
        .with_drag_and_drop(true);
    if let Some(icon) = app_icon.clone() {
        viewport = viewport.with_icon(icon);
    }
    if cfg.general.start_maximized {
        viewport = viewport.with_maximized(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |cc| {
            let mut app = ShApp::new(cfg, config_path);
            app.app_icon = app_icon;
            match video::init(cc, &app.config) {
                Ok(engine) => app.attach_engine(engine),
                Err(e) => {
                    tracing::error!("libmpv başlatılamadı: {e}");
                    app.set_status(trf!("Oynatma motoru başlatılamadı: {e}", "Could not start the playback engine: {e}"), true);
                }
            }
            if let Some(path) = initial {
                app.open_initial(&path);
            }
            app.on_launch();
            Ok(Box::new(app))
        }),
    )
}
