//! Windows "Varsayılan uygulamalar" listesine kayıt.
//!
//! Windows bir uygulamanın kendini varsayılan yapmasına izin vermez; uygulama yalnızca
//! açabildiği türleri bildirir, seçimi kullanıcı Windows ayarlarında yapar.
//! Kurulum programı kaydı tüm kullanıcılar için (HKLM), Ayarlar düğmesi yalnızca
//! geçerli kullanıcı için (HKCU) yazar.

use std::io;
use std::path::Path;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS};
use winreg::RegKey;

use crate::playlist::MEDIA_EXTENSIONS;

/// Kurulum programının verdiği komut satırı anahtarları.
pub const REGISTER_ARG: &str = "--register-default-apps";
pub const UNREGISTER_ARG: &str = "--unregister-default-apps";

const APP: &str = "Shero Media Player";
const PROG_ID: &str = "SheroMediaPlayer.Media";
const CLIENT: &str = r"Clients\Media\Shero Media Player";

/// `SOFTWARE` anahtarının altına kaydı yazar; yeniden çağrılınca exe yolunu günceller.
fn register(software: &RegKey, exe: &Path) -> io::Result<()> {
    let exe = exe.display();
    let icon = format!("\"{exe}\",0");
    let class = software.create_subkey(format!(r"Classes\{PROG_ID}"))?.0;
    class.set_value("", &APP)?;
    class.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
    class.create_subkey(r"shell\open\command")?.0.set_value("", &format!("\"{exe}\" \"%1\""))?;

    let capabilities = software.create_subkey(format!(r"{CLIENT}\Capabilities"))?.0;
    capabilities.set_value("ApplicationName", &APP)?;
    capabilities.set_value("ApplicationDescription", &"Video ve müzik oynatıcı / Video and music player")?;
    capabilities.set_value("ApplicationIcon", &icon)?;
    let associations = capabilities.create_subkey("FileAssociations")?.0;
    for ext in MEDIA_EXTENSIONS {
        associations.set_value(format!(".{ext}"), &PROG_ID)?;
        // Sağ tuş > Birlikte aç listesi.
        software.create_subkey(format!(r"Classes\.{ext}\OpenWithProgids"))?.0.set_value(PROG_ID, &"")?;
    }
    software.create_subkey("RegisteredApplications")?.0.set_value(APP, &format!(r"Software\{CLIENT}\Capabilities"))
}

/// Yalnızca [`register`]'ın yazdıklarını siler.
fn unregister(software: &RegKey) -> io::Result<()> {
    let missing_ok = |result: io::Result<()>| match result {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    let delete_value = |key: String, name: &str| missing_ok(software.open_subkey_with_flags(key, KEY_ALL_ACCESS).and_then(|k| k.delete_value(name)));
    delete_value("RegisteredApplications".into(), APP)?;
    for ext in MEDIA_EXTENSIONS {
        delete_value(format!(r"Classes\.{ext}\OpenWithProgids"), PROG_ID)?;
    }
    missing_ok(software.delete_subkey_all(format!(r"Classes\{PROG_ID}")))?;
    missing_ok(software.delete_subkey_all(CLIENT))
}

fn software(root: winreg::HKEY) -> io::Result<RegKey> {
    RegKey::predef(root).open_subkey_with_flags("Software", KEY_ALL_ACCESS)
}

/// Explorer'a dosya türlerinin değiştiğini bildirir.
fn notify_shell() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // SAFETY: bu olayda iki işaretçi de kullanılmaz, boş verilir.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

/// Kurulum programının çağrısı (yönetici yetkisiyle). Dönen değer sürecin çıkış kodudur.
pub fn run_installer_command(add: bool) -> i32 {
    let result = software(HKEY_LOCAL_MACHINE).and_then(|key| if add { register(&key, &std::env::current_exe()?) } else { unregister(&key) });
    notify_shell();
    result.is_err() as i32
}

/// Ayarlar düğmesi: gerekiyorsa kaydı yazar ve Windows'un varsayılan uygulama sayfasını açar.
pub fn choose_in_windows() -> io::Result<()> {
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"Software\RegisteredApplications");
    let scope = if machine.is_ok_and(|key| key.get_value::<String, _>(APP).is_ok()) {
        "registeredAppMachine"
    } else {
        register(&software(HKEY_CURRENT_USER)?, &std::env::current_exe()?)?;
        notify_shell();
        "registeredAppUser"
    };
    let page = format!("ms-settings:defaultapps?{scope}={}", APP.replace(' ', "%20"));
    std::process::Command::new("explorer.exe").arg(page).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_then_unregister_leaves_only_foreign_values() {
        let path = format!(r"Software\SheroMediaPlayerTest-{}", std::process::id());
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let root = user.create_subkey(&path).unwrap().0;
        let open_with = root.create_subkey(r"Classes\.mkv\OpenWithProgids").unwrap().0;
        open_with.set_value("Other.App", &"").unwrap();

        register(&root, Path::new(r"C:\Program Files\Shero\player.exe")).unwrap();
        let capabilities: String = root.open_subkey("RegisteredApplications").unwrap().get_value(APP).unwrap();
        let relative = capabilities.strip_prefix(r"Software\").unwrap();
        let mkv: String = root.open_subkey(format!(r"{relative}\FileAssociations")).unwrap().get_value(".mkv").unwrap();
        let command: String = root.open_subkey(format!(r"Classes\{mkv}\shell\open\command")).unwrap().get_value("").unwrap();
        assert_eq!(command, r#""C:\Program Files\Shero\player.exe" "%1""#);

        unregister(&root).unwrap();
        unregister(&root).expect("ikinci kaldırma da sorunsuz olmalı");
        assert!(root.open_subkey(CLIENT).is_err());
        assert!(root.open_subkey(format!(r"Classes\{PROG_ID}")).is_err());
        assert!(open_with.get_value::<String, _>(PROG_ID).is_err());
        assert!(open_with.get_value::<String, _>("Other.App").is_ok(), "başka uygulamanın kaydına dokunulmamalı");
        user.delete_subkey_all(&path).unwrap();
    }
}
