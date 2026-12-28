//! Hakkında sayfasının verileri, sistem bilgisi metni ve klasör açma.

use i18n::{tr, trf};
use std::path::Path;
use std::process::Command;

use player_core::Player;

pub const APP_NAME: &str = "Shero Media Player";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LICENSE: &str = "MIT OR Apache-2.0";
/// Bağımlılık listesi (`tools/third_party.py` üretir).
pub const THIRD_PARTY: &str = include_str!("../../../THIRD_PARTY_LICENSES.txt");

/// Derleme tarihi (build.rs yazar; `SHERO_BUILD_DATE` ile değiştirilebilir).
pub fn build_date() -> &'static str {
    env!("SHERO_BUILD_DATE")
}

/// (bileşen, sürüm, lisans). libmpv ve FFmpeg sürümleri yüklü DLL'den okunur.
pub fn components(player: Option<&Player>) -> Vec<(String, String, String)> {
    let engine = |name: &str| player.and_then(|p| p.get_property(name)).unwrap_or_else(|| tr("yüklenemedi", "not loaded").into());
    [
        ("libmpv", engine("mpv-version"), tr("LGPL-2.1+ / GPL-2.0+ (derlemeye bağlı)", "LGPL-2.1+ / GPL-2.0+ (depends on the build)")),
        ("FFmpeg", engine("ffmpeg-version"), tr("LGPL-2.1+ / GPL (derlemeye bağlı)", "LGPL-2.1+ / GPL (depends on the build)")),
        ("wasmtime", "52.0.1".into(), "Apache-2.0 WITH LLVM-exception"),
        ("egui / eframe", "0.38.1".into(), "MIT OR Apache-2.0"),
    ]
    .into_iter()
    .map(|(n, v, l)| (n.to_string(), v, l.to_string()))
    .collect()
}

pub fn platform_string() -> String {
    format!("{} {}", os_version(), std::env::consts::ARCH)
}

#[cfg(windows)]
fn os_version() -> String {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let build: Option<String> = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|k| k.get_value("CurrentBuild"))
        .ok();
    let Some(build) = build else {
        return "Windows".into();
    };
    // Kayıt defterindeki ürün adı Windows 11'de de "Windows 10" der; ayrım yapı numarasındadır.
    let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) { "Windows 11" } else { "Windows 10" };
    trf!("{name} (yapı {build})", "{name} (build {build})")
}

#[cfg(not(windows))]
fn os_version() -> String {
    std::env::consts::OS.to_string()
}

/// Hata bildirimi için özet. Dosya yolu içermez: kullanıcı adı paylaşılmasın.
pub fn system_info_text(player: Option<&Player>, hwdec: &str) -> String {
    let mut text = trf!("{APP_NAME} v{APP_VERSION}\nDerleme: {}\nPlatform: {}\nhwdec: {hwdec}", "{APP_NAME} v{APP_VERSION}\nBuilt: {}\nPlatform: {}\nhwdec: {hwdec}", build_date(), platform_string());
    for (name, version, _) in components(player) {
        text.push_str(&format!("\n{name}: {version}"));
    }
    text
}

/// Bir klasörü işletim sisteminin dosya yöneticisinde açar.
pub fn open_folder(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    let result = if cfg!(target_os = "windows") {
        Command::new("explorer").arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        Command::new("open").arg(path).spawn()
    } else {
        Command::new("xdg-open").arg(path).spawn()
    };
    result.map(|_| ()).map_err(|e| trf!("klasör açılamadı: {e}", "could not open the folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_info_contains_version_and_hwdec() {
        let text = system_info_text(None, "d3d11va");
        assert!(text.contains(APP_VERSION));
        assert!(text.contains("hwdec: d3d11va"));
        assert!(text.contains("libmpv: yüklenemedi"));
    }

    #[test]
    fn version_comes_from_manifest() {
        assert_eq!(APP_VERSION.split('.').filter(|n| n.parse::<u32>().is_ok()).count(), 3);
    }
}
