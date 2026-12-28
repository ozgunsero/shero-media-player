//! Sessiz kurulum: argüman oluşturma, süreç çalıştırma ve çıkış kodu yorumlama.
//!
//! - Yönetici yetkisi **otomatik yükseltilmez**. Kurulum yetki gerektirirse
//!   `InstallOutcome::NeedsElevation` döner ve kullanıcıya "yönetici olarak yeniden dene"
//!   bilgisi verilir.
//! - Argümanlar shell'e verilmez; `std::process::Command` ile her biri ayrı argüman olarak geçer.

use i18n::{tr, trf};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::manifest::{CodecEntry, InstallerKind};

/// Bir codec kurulumunun nihai sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum InstallOutcome {
    /// Kurulum başarılı. `reboot_required` ise yeniden başlatma gerekir (3010 / 1641).
    Installed { exit_code: i32, reboot_required: bool },
    /// Kurulum yönetici yetkisi gerektiriyor; kullanıcı uygulamayı yönetici olarak yeniden başlatmalı.
    NeedsElevation { message: String },
    /// UAC istemi kullanıcı tarafından reddedildi (ERROR_CANCELLED / 1223).
    ElevationDeclined,
    /// Kurulum başarısız.
    Failed { exit_code: Option<i32>, message: String },
    /// Codec bu nedenle atlandı (ör. SHA-256 tanımlı değil, manifestte yok).
    Skipped { reason: String },
    /// İndirme veya doğrulama başarısız.
    DownloadFailed { message: String },
    /// Kullanıcı iptal etti.
    Cancelled,
}

/// Çalıştırılacak süreç tanımı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Süreç çalıştırmasının ham sonucu (yorumlamadan önce).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawRun {
    /// Süreç bitti; çıkış kodu yoksa `None` (ör. sonlandırıldı).
    Exited(Option<i32>),
    /// Süreç hiç başlatılamadı; `raw_os_error` Windows hata kodudur.
    SpawnFailed { raw_os_error: Option<i32>, message: String },
}

/// Kurulum planını oluşturur.
///
/// - `exe`: installer'ın kendisi, `silent_args` ile.
/// - `msi`: `msiexec.exe /i <dosya> <silent_args...>`.
pub fn build_install_plan(entry: &CodecEntry, installer: &Path) -> InstallPlan {
    match entry.installer {
        InstallerKind::Exe => InstallPlan {
            program: installer.to_path_buf(),
            args: entry.silent_args.clone(),
        },
        InstallerKind::Msi => {
            let mut args = vec!["/i".to_string(), installer.display().to_string()];
            args.extend(entry.silent_args.iter().cloned());
            InstallPlan {
                program: PathBuf::from("msiexec.exe"),
                args,
            }
        }
    }
}

/// Planı senkron olarak çalıştırır ve ham sonucu döner. Bloklayıcıdır; async bağlamda
/// `tokio::task::spawn_blocking` ile çağrılmalıdır.
pub fn run_installer(plan: &InstallPlan) -> RawRun {
    match Command::new(&plan.program).args(&plan.args).status() {
        Ok(status) => RawRun::Exited(status.code()),
        Err(e) => RawRun::SpawnFailed {
            raw_os_error: e.raw_os_error(),
            message: e.to_string(),
        },
    }
}

/// Ham sonucu kullanıcıya gösterilecek `InstallOutcome`'a çevirir.
///
/// `elevated`: süreç yönetici mi (`None` = bilinmiyor). Yönetici olmasına rağmen erişim
/// reddedilirse yetki sorunu değil kurulum hatası olarak raporlanır.
pub fn interpret(kind: InstallerKind, raw: &RawRun, elevated: Option<bool>) -> InstallOutcome {
    match raw {
        RawRun::Exited(Some(0)) => InstallOutcome::Installed {
            exit_code: 0,
            reboot_required: false,
        },
        RawRun::Exited(Some(code @ (3010 | 1641))) => InstallOutcome::Installed {
            exit_code: *code,
            reboot_required: true,
        },
        // 740: ERROR_ELEVATION_REQUIRED, 5: ERROR_ACCESS_DENIED
        RawRun::Exited(Some(code @ (740 | 5))) => {
            if elevated == Some(true) {
                InstallOutcome::Failed {
                    exit_code: Some(*code),
                    message: tr("Yönetici yetkisiyle bile erişim reddedildi; kurulum programı beklenmeyen bir kısıt koydu.", "Access was denied even with administrator rights; the installer hit an unexpected restriction.").into(),
                }
            } else {
                InstallOutcome::NeedsElevation {
                    message: tr("Kurulum yönetici yetkisi gerektiriyor. Shero Media Player'ı yönetici olarak yeniden başlatıp tekrar deneyin.", "The installer needs administrator rights. Restart Shero Media Player as administrator and try again.").into(),
                }
            }
        }
        RawRun::Exited(Some(code)) => InstallOutcome::Failed {
            exit_code: Some(*code),
            message: describe_exit_code(kind, *code),
        },
        RawRun::Exited(None) => InstallOutcome::Failed {
            exit_code: None,
            message: tr("Kurulum programı çıkış kodu vermeden sonlandı.", "The installer ended without an exit code.").into(),
        },
        RawRun::SpawnFailed { raw_os_error: Some(1223), .. } => InstallOutcome::ElevationDeclined,
        RawRun::SpawnFailed { raw_os_error: Some(740), .. } => InstallOutcome::NeedsElevation {
            message: tr("Kurulum yönetici yetkisi gerektiriyor. Shero Media Player'ı yönetici olarak yeniden başlatıp tekrar deneyin.", "The installer needs administrator rights. Restart Shero Media Player as administrator and try again.").into(),
        },
        RawRun::SpawnFailed { message, .. } => InstallOutcome::Failed {
            exit_code: None,
            message: trf!("Kurulum başlatılamadı: {message}", "Could not start the installer: {message}"),
        },
    }
}

/// Bilinen çıkış kodlarını Türkçe açıklamaya çevirir.
pub fn describe_exit_code(kind: InstallerKind, code: i32) -> String {
    let known = match (kind, code) {
        (InstallerKind::Msi, 1602) => Some(tr("Kurulum kullanıcı tarafından iptal edildi.", "The installation was cancelled by the user.")),
        (InstallerKind::Msi, 1603) => Some(tr("Ciddi kurulum hatası (MSI 1603).", "Fatal installation error (MSI 1603).")),
        (InstallerKind::Msi, 1618) => Some(tr("Başka bir Windows Installer kurulumu çalışıyor; bitmesini bekleyip tekrar deneyin.", "Another Windows Installer setup is running; wait for it to finish and try again.")),
        (InstallerKind::Msi, 1639) => Some(tr("Kurulum komut satırı argümanları geçersiz.", "The installer command-line arguments are invalid.")),
        _ => None,
    };
    match known {
        Some(text) => trf!("{text} (çıkış kodu {code})", "{text} (exit code {code})"),
        None => trf!("Kurulum beklenmeyen çıkış kodu {code} ile bitti.", "The installer ended with unexpected exit code {code}."),
    }
}

/// Mevcut sürecin yönetici yetkisine sahip olup olmadığı. Bilinmiyorsa veya Windows dışıysa `None`.
#[cfg(windows)]
pub fn is_elevated() -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    // SAFETY: Tüm çağrılar belgelenmiş Win32 API'leridir; token handle'ı her yolda kapatılır,
    // TOKEN_ELEVATION yapısı doğru boyutta ve yazılabilir bir belleğe işaret eder.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        if ok == 0 {
            None
        } else {
            Some(elevation.TokenIsElevated != 0)
        }
    }
}

/// Windows dışında yetki durumu bilinmez.
#[cfg(not(windows))]
pub fn is_elevated() -> Option<bool> {
    None
}

/// Kurulum planını oluşturur, çalıştırır ve sonucu yorumlar (senkron).
pub fn install_blocking(entry: &CodecEntry, installer: &Path) -> InstallOutcome {
    let plan = build_install_plan(entry, installer);
    let raw = run_installer(&plan);
    interpret(entry.installer, &raw, is_elevated())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: InstallerKind, args: &[&str]) -> CodecEntry {
        CodecEntry {
            id: "c".into(),
            name: "C".into(),
            description: String::new(),
            version: "1".into(),
            download_url: "https://example.com/PLACEHOLDER/c".into(),
            sha256: "a".repeat(64),
            installer: kind,
            silent_args: args.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn exe_plan_uses_installer_and_silent_args_verbatim() {
        let e = entry(InstallerKind::Exe, &["/S", "/D=C:\\Program Files\\X"]);
        let plan = build_install_plan(&e, Path::new(r"C:\cache\c.exe"));
        assert_eq!(plan.program, PathBuf::from(r"C:\cache\c.exe"));
        assert_eq!(plan.args, vec!["/S".to_string(), "/D=C:\\Program Files\\X".to_string()]);
    }

    #[test]
    fn msi_plan_wraps_with_msiexec() {
        let e = entry(InstallerKind::Msi, &["/qn", "/norestart"]);
        let plan = build_install_plan(&e, Path::new(r"C:\cache\c.msi"));
        assert_eq!(plan.program, PathBuf::from("msiexec.exe"));
        assert_eq!(
            plan.args,
            vec!["/i", r"C:\cache\c.msi", "/qn", "/norestart"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn success_codes_map_to_installed() {
        let ok = interpret(InstallerKind::Exe, &RawRun::Exited(Some(0)), Some(true));
        assert_eq!(ok, InstallOutcome::Installed { exit_code: 0, reboot_required: false });
        let reboot = interpret(InstallerKind::Msi, &RawRun::Exited(Some(3010)), Some(true));
        assert_eq!(reboot, InstallOutcome::Installed { exit_code: 3010, reboot_required: true });
    }

    #[test]
    fn access_denied_needs_elevation_when_not_elevated() {
        for code in [740, 5] {
            let out = interpret(InstallerKind::Exe, &RawRun::Exited(Some(code)), Some(false));
            assert!(matches!(out, InstallOutcome::NeedsElevation { .. }), "kod {code}: {out:?}");
        }
        let unknown = interpret(InstallerKind::Exe, &RawRun::Exited(Some(740)), None);
        assert!(matches!(unknown, InstallOutcome::NeedsElevation { .. }));
    }

    #[test]
    fn access_denied_while_elevated_is_plain_failure() {
        let out = interpret(InstallerKind::Exe, &RawRun::Exited(Some(5)), Some(true));
        assert!(matches!(out, InstallOutcome::Failed { exit_code: Some(5), .. }));
    }

    #[test]
    fn uac_decline_is_detected_from_spawn_error() {
        let out = interpret(
            InstallerKind::Exe,
            &RawRun::SpawnFailed { raw_os_error: Some(1223), message: "iptal".into() },
            Some(false),
        );
        assert_eq!(out, InstallOutcome::ElevationDeclined);
    }

    #[test]
    fn spawn_error_740_needs_elevation() {
        let out = interpret(
            InstallerKind::Exe,
            &RawRun::SpawnFailed { raw_os_error: Some(740), message: String::new() },
            Some(false),
        );
        assert!(matches!(out, InstallOutcome::NeedsElevation { .. }));
    }

    #[test]
    fn other_failures_carry_code_and_message() {
        let msi = interpret(InstallerKind::Msi, &RawRun::Exited(Some(1618)), Some(true));
        match msi {
            InstallOutcome::Failed { exit_code, message } => {
                assert_eq!(exit_code, Some(1618));
                assert!(message.contains("1618"));
            }
            other => panic!("beklenen Failed, gelen {other:?}"),
        }
        let killed = interpret(InstallerKind::Exe, &RawRun::Exited(None), Some(true));
        assert!(matches!(killed, InstallOutcome::Failed { exit_code: None, .. }));
        let spawn = interpret(
            InstallerKind::Exe,
            &RawRun::SpawnFailed { raw_os_error: Some(2), message: "bulunamadı".into() },
            None,
        );
        assert!(matches!(spawn, InstallOutcome::Failed { exit_code: None, .. }));
    }

    #[test]
    fn run_installer_reports_spawn_failure_for_missing_program() {
        let plan = InstallPlan {
            program: PathBuf::from("Z:/bu/yol/yok/kurulum-yok.exe"),
            args: vec![],
        };
        assert!(matches!(run_installer(&plan), RawRun::SpawnFailed { .. }));
    }

    #[cfg(not(windows))]
    #[test]
    fn elevation_unknown_outside_windows() {
        assert_eq!(is_elevated(), None);
    }

    #[cfg(windows)]
    #[test]
    fn elevation_query_returns_a_value() {
        // Yetki durumu ortama göre değişir; burada yalnızca sorgunun panik etmediğini doğrularız.
        let _ = is_elevated();
    }
}
