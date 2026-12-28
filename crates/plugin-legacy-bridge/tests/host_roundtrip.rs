//! Gerçek bridge-host süreciyle uçtan uca IPC testi.

use std::path::{Path, PathBuf};

use plugin_legacy_bridge::arch::PeArch;
use plugin_legacy_bridge::client::{BridgeProcess, HostSet};
use plugin_legacy_bridge::error::BridgeError;

fn host_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_bridge-host"))
}

fn host_arch() -> PeArch {
    PeArch::host().expect("test host architecture is supported")
}

/// Host mimarisinin tersi olan sahte bir PE DLL yazar (yalnızca başlık; yüklenemez).
fn write_opposite_arch_dll(dir: &Path) -> PathBuf {
    let machine: u16 = match host_arch() {
        PeArch::X64 => 0x014c,   // x86
        PeArch::X86 => 0x8664,   // x64
        PeArch::Arm64 => 0x014c,
    };
    let mut buf = vec![0u8; 0x80 + 24];
    buf[0..2].copy_from_slice(b"MZ");
    buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    buf[0x80..0x84].copy_from_slice(b"PE\0\0");
    buf[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
    buf[0x84 + 18..0x84 + 20].copy_from_slice(&0x2000u16.to_le_bytes());
    let path = dir.join("opposite_arch.dll");
    std::fs::write(&path, buf).unwrap();
    path
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plb-it-{tag}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn ping_reports_host_architecture() {
    let mut proc = BridgeProcess::spawn(&host_exe(), host_arch()).expect("spawn host");
    assert_eq!(proc.ping().unwrap(), host_arch());
    proc.shutdown().unwrap();
}

#[test]
fn missing_dll_yields_dll_not_found() {
    let mut proc = BridgeProcess::spawn(&host_exe(), host_arch()).unwrap();
    let err = proc.load(1, Path::new(r"Z:\no\such\plugin.dll")).unwrap_err();
    assert!(
        matches!(err, BridgeError::Remote { code: plugin_legacy_bridge::ipc::ErrorCode::DllNotFound, .. }),
        "beklenen DllNotFound, gelen: {err:?}"
    );
    proc.shutdown().unwrap();
}

#[test]
fn arch_mismatch_is_detected_and_reported() {
    let dir = temp_dir("mismatch");
    let dll = write_opposite_arch_dll(&dir);
    let mut proc = BridgeProcess::spawn(&host_exe(), host_arch()).unwrap();
    let err = proc.load(2, &dll).unwrap_err();
    assert!(
        matches!(err, BridgeError::Remote { code: plugin_legacy_bridge::ipc::ErrorCode::ArchMismatch, .. }),
        "beklenen ArchMismatch, gelen: {err:?}"
    );
    proc.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn host_selection_reports_missing_architecture() {
    let other = match host_arch() {
        PeArch::X64 => PeArch::X86,
        _ => PeArch::X64,
    };
    let set = HostSet::from_entries(vec![(host_arch(), host_exe())]);
    let err = set.host_for(other).unwrap_err();
    assert!(matches!(err, BridgeError::HostMissing(a) if a == other));
}

#[test]
fn process_audio_on_unknown_module_is_error() {
    use plugin_legacy_bridge::ipc::AudioBlock;
    let mut proc = BridgeProcess::spawn(&host_exe(), host_arch()).unwrap();
    let block = AudioBlock { sample_rate: 48_000, channels: 2, samples: vec![0.0; 4] };
    assert!(proc.process(9, block).is_err());
    proc.shutdown().unwrap();
}
