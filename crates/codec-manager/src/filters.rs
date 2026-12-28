//! Zip olarak dağıtılan DirectShow filtrelerinin kurulumu ve kaldırılması.
//!
//! Filtreler `%ProgramFiles%\Shero Codecs\<id>` altına açılır ve `regsvr32` ile Windows'a
//! kaydedilir. Bu iş yönetici yetkisi ister: uygulama kendisini [`HELPER_ARG`] ile UAC onayından
//! geçirip yeniden başlatır ([`run_helper`]). Zip'in SHA-256 özeti yetkili süreçte bellekte
//! yeniden doğrulanır; doğrulama ile açma arasında dosya değiştirilemez. Kurulum programları
//! (`exe`, `msi`) da aynı süreçte çalışır, böylece tek onay hepsine yeter.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::download::{normalize_expected, sha256_hex, verify_file_sha256};
use crate::install::{build_install_plan, run_installer, BatchItem, RawRun};
use crate::manifest::InstallerKind;

/// Uygulamayı yardımcı kipte başlatan ilk argüman.
pub const HELPER_ARG: &str = "--codec-helper";

pub(crate) const EXIT_USAGE: i32 = 20;
pub(crate) const EXIT_CHECKSUM: i32 = 21;
pub(crate) const EXIT_EXTRACT: i32 = 22;
pub(crate) const EXIT_REGISTER: i32 = 23;
pub(crate) const EXIT_IN_USE: i32 = 24;

const VERSION_FILE: &str = "shero-version.txt";

/// Kurulabilen filtreler ve Windows'a kaydedilecek dosyaları.
const FILTERS: [(&str, &[&str]); 2] = [
    ("mpc-video-renderer", &["MpcVideoRenderer.ax", "MpcVideoRenderer64.ax"]),
    ("xy-vsfilter", &["VSFilter.dll"]),
];

type Outcome = std::result::Result<(), i32>;

fn root() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("ProgramFiles")?).join("Shero Codecs"))
}

fn targets_of(id: &str) -> Option<&'static [&'static str]> {
    FILTERS.iter().find(|(known, _)| *known == id).map(|(_, files)| *files)
}

/// Bu uygulamanın kurduğu filtrenin sürümü; başka yolla kurulduysa `None`.
pub fn installed_version(id: &str) -> Option<String> {
    targets_of(id)?;
    let text = std::fs::read_to_string(root()?.join(id).join(VERSION_FILE)).ok()?;
    Some(text.trim().to_string())
}

/// Yetkili yardımcı süreç: `install <sonuç dosyası> <BatchItem listesi (JSON)>` ya da `remove <id>`.
/// Dönen değer sürecin çıkış kodudur.
pub fn run_helper(args: &[String]) -> i32 {
    let Some(root) = root() else {
        return EXIT_USAGE;
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["install", result_file, items] => {
            let Ok(items) = serde_json::from_str::<Vec<BatchItem>>(items) else {
                return EXIT_USAGE;
            };
            let codes: Vec<Option<i32>> = items.iter().map(|item| install_item(&root, item)).collect();
            let written = serde_json::to_string(&codes).is_ok_and(|json| std::fs::write(result_file, json).is_ok());
            if written { 0 } else { EXIT_USAGE }
        }
        ["remove", id] => remove(&root, id, &regsvr32).err().unwrap_or(0),
        _ => EXIT_USAGE,
    }
}

/// Tek kurulumu yapar ve çıkış kodunu döner (`None`: süreç kodsuz bitti).
fn install_item(root: &Path, item: &BatchItem) -> Option<i32> {
    let entry = &item.entry;
    if entry.installer == InstallerKind::Zip {
        return Some(install(root, &entry.id, &entry.version, &entry.sha256, &item.file, &regsvr32).err().unwrap_or(0));
    }
    // Dosya, doğrulamadan kurulumun sonuna kadar yazmaya ve silmeye kilitli tutulur.
    let Ok(_lock) = open_locked(&item.file) else {
        return Some(EXIT_CHECKSUM);
    };
    if verify_file_sha256(&item.file, &entry.sha256).is_err() {
        return Some(EXIT_CHECKSUM);
    }
    match run_installer(&build_install_plan(entry, &item.file)) {
        RawRun::Exited(code) => code,
        RawRun::SpawnFailed { raw_os_error, .. } => raw_os_error,
    }
}

/// Dosyayı, başkalarının yalnızca okuyabileceği biçimde açar.
fn open_locked(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path)
}

/// `register(dosya, 64 bit mi, kaydet mi)` başarıyı döner.
type Register<'a> = dyn Fn(&Path, bool, bool) -> bool + 'a;

fn install(root: &Path, id: &str, version: &str, sha256: &str, zip: &Path, register: &Register) -> Outcome {
    let names = targets_of(id).ok_or(EXIT_USAGE)?;
    let bytes = std::fs::read(zip).map_err(|_| EXIT_EXTRACT)?;
    if normalize_expected(sha256).as_deref() != Some(sha256_hex(&bytes).as_str()) {
        return Err(EXIT_CHECKSUM);
    }

    let staging = root.join(format!("{id}.new"));
    let _ = std::fs::remove_dir_all(&staging);
    let extracted = extract(&bytes, &staging).and_then(|()| {
        let has_64_bit = filter_files(&staging, names).iter().any(|(_, x64)| *x64);
        std::fs::write(staging.join(VERSION_FILE), version).map_err(|_| EXIT_EXTRACT)?;
        if has_64_bit { Ok(()) } else { Err(EXIT_EXTRACT) }
    });
    if let Err(code) = extracted {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(code);
    }

    let dir = root.join(id);
    if dir.exists() {
        if let Err(code) = remove(root, id, register) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(code);
        }
    }
    std::fs::rename(&staging, &dir).map_err(|_| EXIT_EXTRACT)?;

    // 32 bit parça eski oynatıcılar içindir; kaydı başarısız olsa da 64 bit kurulum geçerlidir.
    let failed = filter_files(&dir, names).iter().filter(|(file, x64)| !register(file, *x64, true) && *x64).count();
    if failed > 0 {
        let _ = remove(root, id, register);
        return Err(EXIT_REGISTER);
    }
    Ok(())
}

fn remove(root: &Path, id: &str, register: &Register) -> Outcome {
    let names = targets_of(id).ok_or(EXIT_USAGE)?;
    let dir = root.join(id);
    if !dir.exists() {
        return Ok(());
    }
    // Önce taşınır: açık bir oynatıcı dosyayı kullanıyorsa hiçbir şey değişmeden vazgeçilir.
    let files = filter_files(&dir, names);
    let trash = root.join(format!("{id}.old"));
    let _ = std::fs::remove_dir_all(&trash);
    std::fs::rename(&dir, &trash).map_err(|_| EXIT_IN_USE)?;
    std::fs::rename(&trash, &dir).map_err(|_| EXIT_IN_USE)?;
    for (file, x64) in &files {
        register(file, *x64, false);
    }
    std::fs::remove_dir_all(&dir).map_err(|_| EXIT_IN_USE)?;
    let _ = std::fs::remove_dir(root); // Yalnızca boşsa silinir.
    Ok(())
}

fn extract(bytes: &[u8], dir: &Path) -> Outcome {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| EXIT_EXTRACT)?;
    for i in 0..archive.len() {
        let mut item = archive.by_index(i).map_err(|_| EXIT_EXTRACT)?;
        // Klasörün dışına çıkan adlar (`..\`, `C:\`) reddedilir.
        let path = dir.join(item.enclosed_name().ok_or(EXIT_EXTRACT)?);
        if item.is_dir() {
            continue;
        }
        let mut content = Vec::new();
        item.read_to_end(&mut content).map_err(|_| EXIT_EXTRACT)?;
        let parent = path.parent().ok_or(EXIT_EXTRACT)?;
        std::fs::create_dir_all(parent).and_then(|()| std::fs::write(&path, content)).map_err(|_| EXIT_EXTRACT)?;
    }
    Ok(())
}

/// Klasörde kaydedilecek filtre dosyaları ve 64 bit olup olmadıkları.
fn filter_files(dir: &Path, names: &[&str]) -> Vec<(PathBuf, bool)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(filter_files(&path, names));
        } else if names.iter().any(|n| entry.file_name().eq_ignore_ascii_case(n)) {
            if let Some(x64) = std::fs::read(&path).ok().and_then(|bytes| is_x64(&bytes)) {
                found.push((path, x64));
            }
        }
    }
    found
}

/// PE başlığındaki mimari: x64 `true`, x86 `false`, diğerleri `None`.
fn is_x64(bytes: &[u8]) -> Option<bool> {
    let offset = u32::from_le_bytes(bytes.get(0x3c..0x40)?.try_into().ok()?) as usize;
    let header = bytes.get(offset..offset.checked_add(6)?)?;
    match (&header[..4], u16::from_le_bytes([header[4], header[5]])) {
        (b"PE\0\0", 0x8664) => Some(true),
        (b"PE\0\0", 0x014c) => Some(false),
        _ => None,
    }
}

fn regsvr32(file: &Path, x64: bool, on: bool) -> bool {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let program = Path::new(&windows).join(if x64 { "System32" } else { "SysWOW64" }).join("regsvr32.exe");
    let mut command = Command::new(program);
    command.arg("/s");
    if !on {
        command.arg("/u");
    }
    command.arg(file).status().is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Write;

    fn pe(machine: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x50];
        bytes[0x3c] = 0x40;
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        bytes[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    fn make_zip(dir: &Path, files: &[(&str, Vec<u8>)]) -> (PathBuf, String) {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(content).unwrap();
        }
        let bytes = writer.finish().unwrap().into_inner();
        let path = dir.join("f.zip");
        std::fs::write(&path, &bytes).unwrap();
        (path, sha256_hex(&bytes))
    }

    fn both(machine: u16) -> Vec<(&'static str, Vec<u8>)> {
        vec![("x64/VSFilter.dll", pe(machine)), ("x86/VSFilter.dll", pe(0x014c)), ("readme.txt", vec![1])]
    }

    #[test]
    fn installs_updates_and_removes_a_filter() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let (zip, sha) = make_zip(tmp.path(), &both(0x8664));
        let calls = RefCell::new(Vec::new());
        let register = |_: &Path, x64: bool, on: bool| {
            calls.borrow_mut().push((x64, on));
            true
        };
        let version = || std::fs::read_to_string(root.join("xy-vsfilter").join(VERSION_FILE)).unwrap();
        install(&root, "xy-vsfilter", "1", &sha, &zip, &register).unwrap();
        assert_eq!(version(), "1");
        calls.borrow_mut().sort();
        assert_eq!(*calls.borrow(), [(false, true), (true, true)]);

        install(&root, "xy-vsfilter", "2", &sha, &zip, &register).unwrap();
        assert_eq!(version(), "2");
        remove(&root, "xy-vsfilter", &register).unwrap();
        assert!(!root.exists(), "geride klasör kalmamalı");
        assert_eq!(calls.borrow().iter().filter(|c| c.1).count(), calls.borrow().iter().filter(|c| !c.1).count());
    }

    #[test]
    fn locked_file_cannot_be_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a.exe");
        std::fs::write(&path, b"1").unwrap();
        let lock = open_locked(&path).unwrap();
        assert_eq!(cfg!(windows), std::fs::write(&path, b"2").is_err());
        assert!(verify_file_sha256(&path, &sha256_hex(b"1")).is_ok() || !cfg!(windows));
        drop(lock);
        std::fs::write(&path, b"2").unwrap();
    }

    #[test]
    fn failed_installs_leave_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let left = || std::fs::read_dir(&root).map(|d| d.count()).unwrap_or(0);
        let (zip, sha) = make_zip(tmp.path(), &both(0x8664));
        let ok = |_: &Path, _: bool, _: bool| true;
        assert_eq!(install(&root, "xy-vsfilter", "1", &"0".repeat(64), &zip, &ok), Err(EXIT_CHECKSUM));
        assert_eq!(install(&root, "bilinmeyen", "1", &sha, &zip, &ok), Err(EXIT_USAGE));
        assert_eq!(install(&root, "xy-vsfilter", "1", &sha, &zip, &|_, x64, _| !x64), Err(EXIT_REGISTER));
        assert_eq!(left(), 0);
        // 32 bit kaydın başarısızlığı kurulumu bozmaz.
        assert_eq!(install(&root, "xy-vsfilter", "1", &sha, &zip, &|_, x64, _| x64), Ok(()));
        remove(&root, "xy-vsfilter", &ok).unwrap();

        let (zip, sha) = make_zip(tmp.path(), &both(0x014c));
        assert_eq!(install(&root, "xy-vsfilter", "1", &sha, &zip, &ok), Err(EXIT_EXTRACT), "64 bit dosya yok");
        let (zip, sha) = make_zip(tmp.path(), &[("../VSFilter.dll", pe(0x8664))]);
        assert_eq!(install(&root, "xy-vsfilter", "1", &sha, &zip, &ok), Err(EXIT_EXTRACT), "klasör dışına çıkış");
        assert!(!tmp.path().join("VSFilter.dll").exists() && !root.join("VSFilter.dll").exists());
        assert_eq!(left(), 0);
    }
}
