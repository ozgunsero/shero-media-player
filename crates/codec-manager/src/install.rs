//! Sessiz kurulum: argüman oluşturma, süreç çalıştırma ve çıkış kodu yorumlama.
//!
//! - Uygulamanın kendisi yükseltilmez. Kurulum yönetici yetkisi isterse yalnızca o kurulum
//!   programı Windows'un UAC onay penceresiyle yeniden başlatılır; kullanıcı reddederse
//!   `InstallOutcome::ElevationDeclined` döner.
//! - Argümanlar shell'e verilmez; `std::process::Command` ile her biri ayrı argüman olarak geçer.

use i18n::{tr, trf};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::filters::{self, HELPER_ARG};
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
        // Zip'i `filters` açar; bu plan yalnızca türlerin eksiksiz ele alınması içindir.
        InstallerKind::Zip => helper_plan(&[]),
    }
}

/// Uygulamanın kendisini filtre kurucu olarak çalıştıran plan.
fn helper_plan(args: &[&str]) -> InstallPlan {
    InstallPlan {
        program: std::env::current_exe().unwrap_or_default(),
        args: std::iter::once(HELPER_ARG).chain(args.iter().copied()).map(String::from).collect(),
    }
}

/// Bu uygulamanın kurduğu bir filtreyi kaldırır (senkron).
pub fn remove_blocking(id: &str) -> InstallOutcome {
    let plan = helper_plan(&["remove", id]);
    interpret(InstallerKind::Zip, &run_with_rights(&plan), is_elevated())
}

/// Yönetici yetkisi gerektiren planı, süreç zaten yetkili değilse UAC onayıyla çalıştırır.
fn run_with_rights(plan: &InstallPlan) -> RawRun {
    if is_elevated() == Some(true) {
        run_installer(plan)
    } else {
        run_elevated(plan)
    }
}

/// Planı senkron olarak çalıştırır ve ham sonucu döner. Bloklayıcıdır; async bağlamda
/// `tokio::task::spawn_blocking` ile çağrılmalıdır.
pub fn run_installer(plan: &InstallPlan) -> RawRun {
    match Command::new(&plan.program).args(&plan.args).status() {
        Ok(status) => RawRun::Exited(status.code()),
        // 740: ERROR_ELEVATION_REQUIRED
        Err(e) if e.raw_os_error() == Some(740) => run_elevated(plan),
        Err(e) => spawn_failed(&e),
    }
}

fn spawn_failed(error: &std::io::Error) -> RawRun {
    RawRun::SpawnFailed { raw_os_error: error.raw_os_error(), message: error.to_string() }
}

/// Kurulum programını UAC onayıyla başlatır ve bitmesini bekler.
#[cfg(windows)]
fn run_elevated(plan: &InstallPlan) -> RawRun {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain(Some(0)).collect() };
    let verb = wide("runas".as_ref());
    let file = wide(plan.program.as_os_str());
    let args = wide(command_line(&plan.args).as_ref());

    // SAFETY: Metinler NUL ile biter ve çağrı boyunca yaşar; yapı sıfırlanıp boyutu verilir;
    // süreç tutamacı kapatılır, COM yalnızca başarıyla açıldıysa kapatılır.
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = args.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        let result = if ShellExecuteExW(&mut info) == 0 {
            spawn_failed(&std::io::Error::last_os_error())
        } else if info.hProcess.is_null() {
            RawRun::Exited(None)
        } else {
            let mut code = 0u32;
            WaitForSingleObject(info.hProcess, INFINITE);
            let ok = GetExitCodeProcess(info.hProcess, &mut code) != 0;
            CloseHandle(info.hProcess);
            RawRun::Exited(ok.then_some(code as i32))
        };
        if com >= 0 {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn run_elevated(_plan: &InstallPlan) -> RawRun {
    RawRun::SpawnFailed { raw_os_error: Some(740), message: String::new() }
}

/// Argümanları Windows komut satırı kurallarıyla tek metne çevirir.
#[cfg(any(windows, test))]
fn command_line(args: &[String]) -> String {
    let quote = |arg: &String| {
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            return arg.clone();
        }
        let mut out = String::from("\"");
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.push_str(&"\\".repeat(slashes + 1));
                    slashes = 0;
                }
                _ => slashes = 0,
            }
            out.push(c);
        }
        out.push_str(&"\\".repeat(slashes));
        out.push('"');
        out
    };
    args.iter().map(quote).collect::<Vec<_>>().join(" ")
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
        (InstallerKind::Zip, filters::EXIT_CHECKSUM) => Some(tr("Dosya doğrulanamadı.", "The file could not be verified.")),
        (InstallerKind::Zip, filters::EXIT_EXTRACT) => Some(tr("Dosyalar Program Files klasörüne açılamadı.", "The files could not be extracted to Program Files.")),
        (InstallerKind::Zip, filters::EXIT_REGISTER) => Some(tr("Windows filtreyi kaydedemedi.", "Windows could not register the filter.")),
        (InstallerKind::Zip, filters::EXIT_IN_USE) => Some(tr("Filtre şu an kullanılıyor; açık oynatıcıları kapatıp tekrar deneyin.", "The filter is in use; close any open players and try again.")),
        (InstallerKind::Exe, filters::EXIT_CHECKSUM) => Some(tr("Dosya doğrulanamadı.", "The file could not be verified.")),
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

/// Doğrulanmış kurulum dosyalarını sırayla kurar (senkron).
///
/// Hepsi, uygulamanın yetkili yardımcı sürecinde ([`filters::run_helper`]) çalışır; böylece
/// kaç codec seçilirse seçilsin Windows yalnızca bir kez yönetici onayı ister.
pub fn install_batch(items: &[BatchItem], work_dir: &Path) -> Vec<InstallOutcome> {
    let result_file = work_dir.join("install-result.json");
    let _ = std::fs::remove_file(&result_file);
    let plan = match serde_json::to_string(items) {
        Ok(json) => helper_plan(&["install", &result_file.display().to_string(), &json]),
        Err(e) => return vec![InstallOutcome::Failed { exit_code: None, message: e.to_string() }; items.len()],
    };
    let raw = run_with_rights(&plan);
    let codes: Option<Vec<Option<i32>>> =
        std::fs::read_to_string(&result_file).ok().and_then(|text| serde_json::from_str(&text).ok());
    let _ = std::fs::remove_file(&result_file);
    match codes {
        Some(codes) if raw == RawRun::Exited(Some(0)) && codes.len() == items.len() => {
            items.iter().zip(codes).map(|(item, code)| interpret(item.entry.installer, &RawRun::Exited(code), Some(true))).collect()
        }
        _ => {
            // Yardımcı süreç başlamadı ya da sonuç yazamadan bitti.
            let raw = if raw == RawRun::Exited(Some(0)) { RawRun::Exited(None) } else { raw };
            vec![interpret(InstallerKind::Zip, &raw, is_elevated()); items.len()]
        }
    }
}

/// Kurulacak girdi ve doğrulanmış dosyası.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchItem {
    pub entry: CodecEntry,
    pub file: PathBuf,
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
    fn command_line_quotes_only_when_needed() {
        let args = ["/VERYSILENT", r"/DIR=C:\a b\", r#"x"y"#, ""].map(String::from);
        assert_eq!(command_line(&args), r#"/VERYSILENT "/DIR=C:\a b\\" "x\"y" """#);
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
