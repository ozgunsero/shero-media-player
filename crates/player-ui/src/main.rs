//! `shero-media-player` binary'si.
//! Kullanım: `shero-media-player [--data-dir <klasör>] [dosya-veya-url]`

// Yayın derlemesinde konsol penceresi açılmaz; günlük `logs` klasörüne yazılır.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    let mut options = player_ui::RunOptions::default();
    let mut args = std::env::args().skip(1).peekable();
    // Codec Yöneticisi'nin yönetici onayıyla başlattığı, penceresiz filtre kurucu.
    if args.next_if(|arg| arg == codec_manager::filters::HELPER_ARG).is_some() {
        std::process::exit(codec_manager::filters::run_helper(&args.collect::<Vec<_>>()));
    }
    // Kurulum programı, uygulamayı Windows'un varsayılan uygulamalar listesine bununla ekler ve çıkarır.
    #[cfg(windows)]
    if let Some(arg) = args.next_if(|arg| [player_ui::default_apps::REGISTER_ARG, player_ui::default_apps::UNREGISTER_ARG].contains(&arg.as_str())) {
        std::process::exit(player_ui::default_apps::run_installer_command(arg == player_ui::default_apps::REGISTER_ARG));
    }
    while let Some(arg) = args.next() {
        if arg == "--data-dir" {
            options.data_dir = args.next().map(std::path::PathBuf::from);
        } else if options.initial.is_none() {
            options.initial = Some(arg);
        }
    }
    player_ui::run_with(options)
}
