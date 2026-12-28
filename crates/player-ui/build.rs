//! Windows hedefinde exe ikonunu ve sürüm bilgilerini gömer.

use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icon = manifest_dir.join("../../assets/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=SHERO_BUILD_DATE");

    let date = std::env::var("SHERO_BUILD_DATE").unwrap_or_else(|_| today());
    println!("cargo:rustc-env=SHERO_BUILD_DATE={date}");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon.to_str().expect("icon yolu UTF-8 olmalı"));
        res.set("ProductName", "Shero Media Player");
        res.set("FileDescription", "Shero Media Player");
        res.set("OriginalFilename", "shero-media-player.exe");
        res.set("CompanyName", "Shero Media Player contributors");
        res.set("LegalCopyright", "MIT OR Apache-2.0");
        res.compile().expect("Windows kaynakları (ikon) derlenemedi");
    }
}

/// Bugünün UTC tarihi (YYYY-AA-GG); gün sayısından takvime (Howard Hinnant, `civil_from_days`).
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
