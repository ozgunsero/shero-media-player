//! Sistem taraması: Windows kayıt defteri (Uninstall, DirectShow CLSID, Media Foundation)
//! ve yerel program dizinleri.
//!
//! Windows dışı platformlarda `scan_system()` `CodecError::Unsupported` döner.
//! Kayıt/dizin okumaları `detect::ScanInput`'a toplanır; durum hesabı `detect::evaluate` ile yapılır.

use crate::detect::{evaluate, ComponentKind, ComponentReport};
use crate::error::Result;

/// Bu platformda tarama yapılabiliyor mu?
pub const fn is_supported() -> bool {
    cfg!(windows)
}

/// Tüm bileşenleri sistemde tarar.
///
/// Windows: Uninstall anahtarları (HKLM 64/32-bit, HKCU), DirectShow CLSID adları
/// (HKLM/HKCU `Classes\CLSID`), Media Foundation `Classes\MediaFoundation\Transforms`
/// ve Program Files / Program Files (x86) / ProgramW6432 / %LOCALAPPDATA%\Programs
/// altındaki klasörler.
///
/// Diğer platformlar: `Err(CodecError::Unsupported)`.
pub fn scan_system() -> Result<Vec<ComponentReport>> {
    #[cfg(windows)]
    {
        let input = windows_impl::collect();
        Ok(ComponentKind::ALL.iter().map(|k| evaluate(*k, &input)).collect())
    }
    #[cfg(not(windows))]
    {
        Err(crate::error::CodecError::Unsupported)
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::io::ErrorKind;
    use std::path::PathBuf;

    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;

    use crate::detect::{ScanInput, UninstallEntry};

    /// Tüm Windows kaynaklarını okur. Okuma hataları `incomplete` bayrağına yansır.
    pub(super) fn collect() -> ScanInput {
        let mut input = ScanInput::default();

        let uninstall_roots: [(RegKey, &str); 3] = [
            (RegKey::predef(HKEY_LOCAL_MACHINE), r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
            (RegKey::predef(HKEY_LOCAL_MACHINE), r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
            (RegKey::predef(HKEY_CURRENT_USER), r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        ];
        for (hive, path) in uninstall_roots {
            read_uninstall(&hive, path, &mut input);
        }

        let clsid_roots: [(RegKey, &str); 3] = [
            (RegKey::predef(HKEY_LOCAL_MACHINE), r"SOFTWARE\Classes\CLSID"),
            (RegKey::predef(HKEY_LOCAL_MACHINE), r"SOFTWARE\WOW6432Node\Classes\CLSID"),
            (RegKey::predef(HKEY_CURRENT_USER), r"SOFTWARE\Classes\CLSID"),
        ];
        for (hive, path) in clsid_roots {
            read_default_names(&hive, path, &mut input);
        }

        let mf = RegKey::predef(HKEY_LOCAL_MACHINE);
        read_mf_names(&mf, r"SOFTWARE\Classes\MediaFoundation\Transforms", &mut input);

        collect_install_dirs(&mut input);
        input
    }

    /// Bir anahtarı açar. `NotFound` normal kabul edilir; diğer hatalar `incomplete` yapar.
    fn open(hive: &RegKey, path: &str, input: &mut ScanInput) -> Option<RegKey> {
        match hive.open_subkey_with_flags(path, KEY_READ) {
            Ok(k) => Some(k),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => {
                tracing::warn!(path, error = %e, "registry anahtarı okunamadı");
                input.incomplete = true;
                None
            }
        }
    }

    fn read_uninstall(hive: &RegKey, path: &str, input: &mut ScanInput) {
        let Some(key) = open(hive, path, input) else { return };
        for sub_name in key.enum_keys().flatten() {
            let Ok(sub) = key.open_subkey_with_flags(&sub_name, KEY_READ) else {
                input.incomplete = true;
                continue;
            };
            let Ok(display_name) = sub.get_value::<String, _>("DisplayName") else { continue };
            let display_version = sub.get_value::<String, _>("DisplayVersion").ok();
            input.uninstall.push(UninstallEntry { display_name, display_version });
        }
    }

    /// CLSID alt anahtarlarının varsayılan değerlerini (filtre adları) toplar.
    fn read_default_names(hive: &RegKey, path: &str, input: &mut ScanInput) {
        let Some(key) = open(hive, path, input) else { return };
        for sub_name in key.enum_keys().flatten() {
            if let Ok(sub) = key.open_subkey_with_flags(&sub_name, KEY_READ) {
                if let Ok(name) = sub.get_value::<String, _>("") {
                    if !name.trim().is_empty() {
                        input.registered_names.push(name);
                    }
                }
            }
        }
    }

    /// Media Foundation dönüşüm kayıtlarının `FriendlyName` / varsayılan adlarını toplar.
    fn read_mf_names(hive: &RegKey, path: &str, input: &mut ScanInput) {
        let Some(key) = open(hive, path, input) else { return };
        for sub_name in key.enum_keys().flatten() {
            if let Ok(sub) = key.open_subkey_with_flags(&sub_name, KEY_READ) {
                let name = sub
                    .get_value::<String, _>("FriendlyName")
                    .or_else(|_| sub.get_value::<String, _>(""));
                if let Ok(name) = name {
                    if !name.trim().is_empty() {
                        input.registered_names.push(name);
                    }
                }
            }
        }
    }

    /// Yerel program dizinlerinin alt klasörlerini listeler.
    fn collect_install_dirs(input: &mut ScanInput) {
        let mut roots: Vec<PathBuf> = Vec::new();
        for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(p) = std::env::var(var) {
                roots.push(PathBuf::from(p));
            }
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            roots.push(PathBuf::from(&local).join("Programs"));
            roots.push(PathBuf::from(local));
        }
        roots.sort();
        roots.dedup();

        for root in roots {
            match std::fs::read_dir(&root) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            input.install_dirs.push(entry.path());
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    tracing::warn!(dir = %root.display(), error = %e, "program dizini okunamadı");
                    input.incomplete = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(windows))]
    use crate::error::CodecError;

    #[test]
    fn support_flag_matches_platform() {
        assert_eq!(is_supported(), cfg!(windows));
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_scan_is_unsupported() {
        assert!(matches!(scan_system(), Err(CodecError::Unsupported)));
    }

    #[cfg(windows)]
    #[test]
    fn windows_scan_returns_one_report_per_component() {
        let reports = scan_system().expect("windows taraması hata vermemeli");
        assert_eq!(reports.len(), ComponentKind::ALL.len());
        for (report, kind) in reports.iter().zip(ComponentKind::ALL) {
            assert_eq!(report.kind, kind);
        }
    }
}
