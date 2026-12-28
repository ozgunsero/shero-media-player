//! `shero-media-player` binary'si.
//! Kullanım: `shero-media-player [--data-dir <klasör>] [dosya-veya-url]`

// Yayın derlemesinde konsol penceresi açılmaz; günlük `logs` klasörüne yazılır.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    let mut options = player_ui::RunOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--data-dir" {
            options.data_dir = args.next().map(std::path::PathBuf::from);
        } else if options.initial.is_none() {
            options.initial = Some(arg);
        }
    }
    player_ui::run_with(options)
}
