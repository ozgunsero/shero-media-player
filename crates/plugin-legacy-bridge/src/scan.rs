//! PotPlayer/KMPlayer eklenti klasörü taraması ve uyumluluk raporu.
//!
//! Yalnızca `.dll`, `.ax`, `.vpy`, `.avs` dosyalarına bakılır; diğerleri yok sayılır.
//! Sınıflandırma:
//! - `Supported`: mevcut kodla tam çalışır. Şu an hiçbir tür bu duruma ulaşmaz,
//!   çünkü DSP/DirectShow/betik çalıştırma köprüleri henüz tamamlanmadı (bkz. TODO'lar).
//! - `Partial`: dosya doğru türde ve yüklenebilir/profil oluşturulabilir, ama
//!   oynatma yolu eksik.
//! - `Unsupported`: geçersiz dosya, yanlış bit yüksekliği, eksik motor vb.

use i18n::{tr, trf};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::arch::{read_pe_header, PeArch, PeInfo};
use crate::client::HostSet;
use crate::error::{BridgeError, Result};
use crate::script::{probe_engine, ScriptKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatStatus {
    Supported,
    Partial,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    /// `.dll` — Winamp/DSP eklentisi.
    Dll,
    /// `.ax` — DirectShow filtresi.
    DirectShowFilter,
    /// `.vpy` — VapourSynth betiği.
    VapourSynthScript,
    /// `.avs` — AviSynth betiği.
    AviSynthScript,
}

impl PluginKind {
    pub fn from_path(path: &Path) -> Option<PluginKind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "dll" => Some(PluginKind::Dll),
            "ax" => Some(PluginKind::DirectShowFilter),
            "vpy" => Some(PluginKind::VapourSynthScript),
            "avs" => Some(PluginKind::AviSynthScript),
            _ => None,
        }
    }
}

/// Tarama ortamı: hangi host mimarileri var, hangi betik motorları kurulu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanOptions {
    pub recursive: bool,
    pub host_arches: Vec<PeArch>,
    pub vapoursynth_available: bool,
    pub avisynth_available: bool,
}

impl ScanOptions {
    /// Gerçek ortamı yoklar: kurulu host'lar ve motor kütüphaneleri.
    pub fn detect(hosts: &HostSet, recursive: bool) -> Self {
        Self {
            recursive,
            host_arches: hosts.architectures(),
            vapoursynth_available: probe_engine(ScriptKind::VapourSynth).is_some(),
            avisynth_available: probe_engine(ScriptKind::AviSynth).is_some(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanEntry {
    pub file_name: String,
    pub path: PathBuf,
    pub kind: PluginKind,
    pub status: CompatStatus,
    /// Kullanıcıya gösterilecek neden (Türkçe).
    pub reason: String,
    /// PE dosyaları için tespit edilen mimari.
    pub arch: Option<PeArch>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanSummary {
    pub supported: usize,
    pub partial: usize,
    pub unsupported: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanReport {
    pub root: PathBuf,
    pub entries: Vec<ScanEntry>,
    pub summary: ScanSummary,
}

impl ScanReport {
    pub fn to_json_pretty(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn write_json(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_json_pretty()?)?;
        Ok(())
    }
}

/// PE dosyası olan türler için sınıflandırma (saf fonksiyon, test edilebilir).
pub fn classify_pe(
    kind: PluginKind,
    pe: std::result::Result<PeInfo, &BridgeError>,
    host_arches: &[PeArch],
) -> (CompatStatus, String, Option<PeArch>) {
    let info = match pe {
        Ok(info) => info,
        Err(e) => {
            return (CompatStatus::Unsupported, trf!("geçerli bir PE dosyası değil: {e}", "not a valid PE file: {e}"), None);
        }
    };
    if !info.is_dll {
        return (
            CompatStatus::Unsupported,
            tr("çalıştırılabilir (EXE) dosya; eklenti DLL'i değil", "executable (EXE) file, not a plugin DLL").into(),
            Some(info.arch),
        );
    }
    if !host_arches.contains(&info.arch) {
        return (
            CompatStatus::Unsupported,
            trf!(
                "{} modül; bu mimari için bridge-host bulunamadı (bit yüksekliği uyumsuz)", "{} module; no bridge-host found for this architecture (bitness mismatch)",
                info.arch.label()
            ),
            Some(info.arch),
        );
    }
    let reason = match kind {
        PluginKind::DirectShowFilter => {
            tr("DirectShow filtresi; bridge üzerinden yüklenebilir, grafik entegrasyonu henüz yok (TODO)", "DirectShow filter; can be loaded through the bridge, graph integration is not available yet (TODO)")
        }
        _ => tr("DLL bridge üzerinden yüklenebilir; DSP ses işleme ABI'si henüz uygulanmadı (TODO)", "The DLL can be loaded through the bridge; the DSP audio ABI is not implemented yet (TODO)"),
    };
    (CompatStatus::Partial, reason.into(), Some(info.arch))
}

/// Betik türleri için sınıflandırma.
pub fn classify_script(kind: ScriptKind, engine_available: bool) -> (CompatStatus, String) {
    if engine_available {
        (
            CompatStatus::Partial,
            trf!("{kind:?} motoru bulundu; betik profili oluşturulabilir, oynatma köprüsü henüz bağlanmadı (TODO)", "{kind:?} engine found; a script profile can be created, but the playback bridge is not connected yet (TODO)"),
        )
    } else {
        (
            CompatStatus::Unsupported,
            trf!("{kind:?} motoru bulunamadı; kurulum yapılmadan betik çalıştırılamaz", "{kind:?} engine not found; scripts cannot run until it is installed"),
        )
    }
}

/// Tek bir dosyayı sınıflandırır.
pub fn classify_file(path: &Path, kind: PluginKind, opts: &ScanOptions) -> (CompatStatus, String, Option<PeArch>) {
    match kind {
        PluginKind::Dll | PluginKind::DirectShowFilter => {
            let pe = read_pe_header(path);
            match pe {
                Ok(info) => classify_pe(kind, Ok(info), &opts.host_arches),
                Err(e) => classify_pe(kind, Err(&e), &opts.host_arches),
            }
        }
        PluginKind::VapourSynthScript => {
            let (s, r) = classify_script(ScriptKind::VapourSynth, opts.vapoursynth_available);
            (s, r, None)
        }
        PluginKind::AviSynthScript => {
            let (s, r) = classify_script(ScriptKind::AviSynth, opts.avisynth_available);
            (s, r, None)
        }
    }
}

/// Bir klasörü tarar ve rapor üretir. Okunamayan tek dosya tüm taramayı durdurmaz.
pub fn scan_directory(root: &Path, opts: &ScanOptions) -> Result<ScanReport> {
    if !root.is_dir() {
        return Err(BridgeError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            trf!("klasör bulunamadı: {}", "folder not found: {}", root.display()),
        )));
    }
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                if opts.recursive {
                    stack.push(path);
                }
            } else if PluginKind::from_path(&path).is_some() {
                files.push(path);
            }
        }
    }
    files.sort();

    let mut entries = Vec::with_capacity(files.len());
    for path in files {
        let kind = match PluginKind::from_path(&path) {
            Some(k) => k,
            None => continue,
        };
        let (status, reason, arch) = classify_file(&path, kind, opts);
        entries.push(ScanEntry {
            file_name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path,
            kind,
            status,
            reason,
            arch,
        });
    }

    let mut summary = ScanSummary::default();
    for e in &entries {
        match e.status {
            CompatStatus::Supported => summary.supported += 1,
            CompatStatus::Partial => summary.partial += 1,
            CompatStatus::Unsupported => summary.unsupported += 1,
        }
    }
    Ok(ScanReport { root: root.to_path_buf(), entries, summary })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch::fake_pe;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plb-scan-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn opts(host: &[PeArch]) -> ScanOptions {
        ScanOptions {
            recursive: false,
            host_arches: host.to_vec(),
            vapoursynth_available: false,
            avisynth_available: true,
        }
    }

    #[test]
    fn extension_classification() {
        assert_eq!(PluginKind::from_path(Path::new("a.DLL")), Some(PluginKind::Dll));
        assert_eq!(PluginKind::from_path(Path::new("a.ax")), Some(PluginKind::DirectShowFilter));
        assert_eq!(PluginKind::from_path(Path::new("a.vpy")), Some(PluginKind::VapourSynthScript));
        assert_eq!(PluginKind::from_path(Path::new("a.avs")), Some(PluginKind::AviSynthScript));
        assert_eq!(PluginKind::from_path(Path::new("readme.txt")), None);
        assert_eq!(PluginKind::from_path(Path::new("noext")), None);
    }

    #[test]
    fn pe_dll_matching_host_is_partial() {
        let info = PeInfo { arch: PeArch::X86, is_dll: true };
        let (s, _, arch) = classify_pe(PluginKind::Dll, Ok(info), &[PeArch::X86]);
        assert_eq!(s, CompatStatus::Partial);
        assert_eq!(arch, Some(PeArch::X86));
    }

    #[test]
    fn pe_dll_arch_mismatch_is_unsupported() {
        let info = PeInfo { arch: PeArch::X86, is_dll: true };
        let (s, reason, _) = classify_pe(PluginKind::Dll, Ok(info), &[PeArch::X64]);
        assert_eq!(s, CompatStatus::Unsupported);
        assert!(reason.contains("bit yüksekliği"));
    }

    #[test]
    fn pe_exe_is_unsupported() {
        let info = PeInfo { arch: PeArch::X64, is_dll: false };
        let (s, _, _) = classify_pe(PluginKind::Dll, Ok(info), &[PeArch::X64]);
        assert_eq!(s, CompatStatus::Unsupported);
    }

    #[test]
    fn invalid_pe_is_unsupported_with_reason() {
        let err = BridgeError::Pe(crate::arch::PeError::NotMz);
        let (s, reason, arch) = classify_pe(PluginKind::Dll, Err(&err), &[PeArch::X64]);
        assert_eq!(s, CompatStatus::Unsupported);
        assert!(reason.contains("MZ"));
        assert_eq!(arch, None);
    }

    #[test]
    fn script_without_engine_is_unsupported() {
        let (s, reason) = classify_script(ScriptKind::VapourSynth, false);
        assert_eq!(s, CompatStatus::Unsupported);
        assert!(reason.contains("bulunamadı"));
        let (s2, _) = classify_script(ScriptKind::AviSynth, true);
        assert_eq!(s2, CompatStatus::Partial);
    }

    #[test]
    fn scan_directory_builds_report_with_fake_headers() {
        let dir = temp_dir("report");
        std::fs::write(dir.join("dsp_x86.dll"), fake_pe(0x014c, true)).unwrap();
        std::fs::write(dir.join("dsp_x64.dll"), fake_pe(0x8664, true)).unwrap();
        std::fs::write(dir.join("broken.dll"), b"not a pe").unwrap();
        std::fs::write(dir.join("sharpen.avs"), b"Version()").unwrap();
        std::fs::write(dir.join("deint.vpy"), b"import vapoursynth").unwrap();
        std::fs::write(dir.join("notes.txt"), b"ignored").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("nested.ax"), fake_pe(0x8664, true)).unwrap();

        // Yalnızca x64 host var.
        let report = scan_directory(&dir, &opts(&[PeArch::X64])).unwrap();
        assert_eq!(report.entries.len(), 5, "txt ve alt klasör (recursive=false) yok sayılır");
        let by_name = |n: &str| report.entries.iter().find(|e| e.file_name == n).unwrap();
        assert_eq!(by_name("dsp_x64.dll").status, CompatStatus::Partial);
        assert_eq!(by_name("dsp_x86.dll").status, CompatStatus::Unsupported);
        assert_eq!(by_name("broken.dll").status, CompatStatus::Unsupported);
        assert_eq!(by_name("sharpen.avs").status, CompatStatus::Partial);
        assert_eq!(by_name("deint.vpy").status, CompatStatus::Unsupported);
        assert_eq!(report.summary, ScanSummary { supported: 0, partial: 2, unsupported: 3 });

        let recursive = scan_directory(&dir, &ScanOptions { recursive: true, ..opts(&[PeArch::X64]) }).unwrap();
        assert_eq!(recursive.entries.len(), 6);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn report_serializes_to_json() {
        let report = ScanReport {
            root: PathBuf::from(r"C:\plugins"),
            entries: vec![ScanEntry {
                file_name: "x.dll".into(),
                path: PathBuf::from(r"C:\plugins\x.dll"),
                kind: PluginKind::Dll,
                status: CompatStatus::Partial,
                reason: "test".into(),
                arch: Some(PeArch::X64),
            }],
            summary: ScanSummary { supported: 0, partial: 1, unsupported: 0 },
        };
        let json = report.to_json_pretty().unwrap();
        assert!(json.contains("\"status\": \"partial\""));
        assert!(json.contains("\"arch\": \"x64\""));
        let back: ScanReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, report);
    }

    #[test]
    fn missing_directory_is_error_not_panic() {
        let err = scan_directory(Path::new(r"Z:\definitely\missing\dir"), &opts(&[])).unwrap_err();
        assert!(matches!(err, BridgeError::Io(_)));
    }
}
