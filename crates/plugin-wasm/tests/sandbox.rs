mod common;

use plugin_wasm::runtime::{SandboxConfig, WasmEngine};
use plugin_wasm::PluginError;

use common::{manifest, mock_host};

fn engine_with(config: SandboxConfig) -> (std::sync::Arc<std::sync::Mutex<plugin_wasm::MockHost>>, WasmEngine) {
    let (concrete, shared) = mock_host();
    (concrete, WasmEngine::new(shared, config).unwrap())
}

const OSD_HELLO: &str = r#"
(module
  (import "shero" "osd_show" (func $osd_show (param i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "hello")
  (func (export "shero_plugin_init") (result i32)
    (call $osd_show (i32.const 0) (i32.const 5))))
"#;

#[test]
fn example_plugin_osd_call_reaches_host() {
    let wasm = std::fs::read(common::repo_plugins_dir().join("hello-osd/hello_osd.wasm")).unwrap();
    let (host, engine) = engine_with(SandboxConfig::default());
    let mut rt = engine.instantiate(&manifest("hello-osd", &["osd"]), &wasm).unwrap();
    rt.call_init(0).unwrap();
    assert_eq!(host.lock().unwrap().osd_messages, vec!["Hello from Shero plugin!".to_string()]);
}

#[test]
fn osd_without_permission_is_denied() {
    let (host, engine) = engine_with(SandboxConfig::default());
    let mut rt = engine.instantiate(&manifest("no-perm", &[]), OSD_HELLO).unwrap();
    // init, osd_show'un dönüşünü (-1) döndürür → InitFailed(-1)
    assert!(matches!(rt.call_init(0), Err(PluginError::InitFailed(-1))));
    assert!(host.lock().unwrap().osd_messages.is_empty());
}

#[test]
fn infinite_loop_is_cut_by_fuel() {
    let src = r#"
    (module
      (func (export "shero_plugin_init") (result i32)
        (loop $l (br $l))
        (i32.const 0)))
    "#;
    let config = SandboxConfig {
        memory_limit_bytes: 1 << 20,
        fuel_per_call: 1_000_000,
    };
    let (_, engine) = engine_with(config);
    let mut rt = engine.instantiate(&manifest("spinner", &[]), src).unwrap();
    let start = std::time::Instant::now();
    assert!(matches!(rt.call_init(0), Err(PluginError::OutOfFuel)));
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn fuel_is_refilled_per_call() {
    // Her çağrı kendi bütçesini alır: küçük bir iş birden fazla kez yapılabilir.
    let src = r#"
    (module
      (import "shero" "osd_show" (func $osd_show (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "t")
      (func (export "shero_on_timer") (param i32)
        (drop (call $osd_show (i32.const 0) (i32.const 1))))
      (func (export "shero_plugin_init") (result i32)
        (drop (call $timer (i64.const 100) (i32.const 1)))
        (call $osd_show (i32.const 0) (i32.const 1))))
    "#;
    let src = src.replace(
        "(import \"shero\" \"osd_show\"",
        "(import \"shero\" \"timer_every\" (func $timer (param i64 i32) (result i32)))\n      (import \"shero\" \"osd_show\"",
    );
    let config = SandboxConfig {
        memory_limit_bytes: 1 << 20,
        fuel_per_call: 50_000,
    };
    let (host, engine) = engine_with(config);
    let mut rt = engine.instantiate(&manifest("t", &["osd", "timer"]), &src).unwrap();
    rt.call_init(0).unwrap();
    // Her tick ayrı bir yakıt bütçesiyle bir zamanlayıcı geri çağrısı yapar.
    for i in 1..=5 {
        assert_eq!(rt.tick(i * 100).unwrap(), 1);
    }
    // 1 (init) + 5 (zamanlayıcı)
    assert_eq!(host.lock().unwrap().osd_messages.len(), 6);
}

#[test]
fn memory_growth_beyond_limit_fails() {
    // 1 sayfa = 64 KiB. Limit 16 MiB; 10 sayfa büyütme başarılı, 1000 sayfa başarısız.
    let ok_src = r#"
    (module
      (memory (export "memory") 1)
      (func (export "shero_plugin_init") (result i32)
        (memory.grow (i32.const 10))))
    "#;
    let fail_src = ok_src.replace("i32.const 10", "i32.const 1000");
    let (_, engine) = engine_with(SandboxConfig::default());

    let mut ok_rt = engine.instantiate(&manifest("grow-ok", &[]), ok_src).unwrap();
    // memory.grow eski boyutu (1) döndürür; init 0 olmadığı için InitFailed(1) bekleriz.
    assert!(matches!(ok_rt.call_init(0), Err(PluginError::InitFailed(1))));

    let mut fail_rt = engine.instantiate(&manifest("grow-fail", &[]), &fail_src).unwrap();
    assert!(matches!(fail_rt.call_init(0), Err(PluginError::InitFailed(-1))));
}

#[test]
fn wasi_imports_are_not_linked() {
    // Dosya sistemi/ağ erişimi yok: WASI import eden modül yüklenemez.
    let src = r#"
    (module
      (import "wasi_snapshot_preview1" "fd_write"
        (func (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "shero_plugin_init") (result i32) (i32.const 0)))
    "#;
    let (_, engine) = engine_with(SandboxConfig::default());
    let err = engine.instantiate(&manifest("wasi", &[]), src).err().expect("yüklenmemeli");
    assert!(matches!(err, PluginError::Wasm(_)), "{err}");
}

#[test]
fn playback_control_requires_permission_and_reaches_host() {
    let src = r#"
    (module
      (import "shero" "playback_seek_ms" (func $seek (param i64) (result i32)))
      (import "shero" "playback_play" (func $play (result i32)))
      (memory (export "memory") 1)
      (func (export "shero_plugin_init") (result i32)
        (drop (call $play))
        (call $seek (i64.const 12345))))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());

    let mut denied = engine.instantiate(&manifest("pc-denied", &[]), src).unwrap();
    assert!(matches!(denied.call_init(0), Err(PluginError::InitFailed(-1))));
    assert!(host.lock().unwrap().control_calls.is_empty());

    let mut allowed = engine
        .instantiate(&manifest("pc-ok", &["playback.control"]), src)
        .unwrap();
    allowed.call_init(0).unwrap();
    assert_eq!(
        host.lock().unwrap().control_calls,
        vec!["play".to_string(), "seek:12345".to_string()]
    );
}

#[test]
fn playback_read_returns_host_values() {
    let src = r#"
    (module
      (import "shero" "playback_position_ms" (func $pos (result i64)))
      (import "shero" "playback_state" (func $st (result i32)))
      (import "shero" "osd_show" (func $osd (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "x")
      (func (export "shero_plugin_init") (result i32)
        ;; pozisyon 42000 ise OSD "x" yaz; durum 2 (duraklatıldı) ise de başarı kodu döndür
        (if (i32.eq (i32.wrap_i64 (i64.div_s (call $pos) (i64.const 1000))) (i32.const 42))
          (then (drop (call $osd (i32.const 0) (i32.const 1)))))
        (call $st)))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());
    {
        let mut h = host.lock().unwrap();
        h.position_ms = 42_000;
        h.state = plugin_wasm::PlaybackState::Paused;
    }
    let mut rt = engine
        .instantiate(&manifest("pr", &["playback.read", "osd"]), src)
        .unwrap();
    assert!(matches!(rt.call_init(0), Err(PluginError::InitFailed(2))));
    assert_eq!(host.lock().unwrap().osd_messages, vec!["x".to_string()]);
}

#[test]
fn subtitle_text_is_copied_into_guest_memory() {
    let src = r#"
    (module
      (import "shero" "subtitle_text" (func $sub (param i32 i32) (result i32)))
      (import "shero" "osd_show" (func $osd (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "shero_plugin_init") (result i32)
        (local $n i32)
        (local.set $n (call $sub (i32.const 256) (i32.const 64)))
        (if (i32.le_s (local.get $n) (i32.const 0)) (then (return (local.get $n))))
        (drop (call $osd (i32.const 256) (local.get $n)))
        (i32.const 0)))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());
    host.lock().unwrap().subtitle = Some("Merhaba dünya".into());
    let mut rt = engine
        .instantiate(&manifest("subs", &["subtitles.read", "osd"]), src)
        .unwrap();
    rt.call_init(0).unwrap();
    assert_eq!(host.lock().unwrap().osd_messages, vec!["Merhaba dünya".to_string()]);
}

#[test]
fn subtitle_buffer_too_small_is_reported() {
    let src = r#"
    (module
      (import "shero" "subtitle_text" (func $sub (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "shero_plugin_init") (result i32)
        (call $sub (i32.const 0) (i32.const 2))))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());
    host.lock().unwrap().subtitle = Some("uzun altyazı".into());
    let mut rt = engine
        .instantiate(&manifest("subs-small", &["subtitles.read"]), src)
        .unwrap();
    assert!(matches!(rt.call_init(0), Err(PluginError::InitFailed(-4))));
}

#[test]
fn timers_fire_when_due_and_respect_minimum_interval() {
    let src = r#"
    (module
      (import "shero" "timer_every" (func $timer (param i64 i32) (result i32)))
      (import "shero" "osd_show" (func $osd (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "tick")
      (func (export "shero_plugin_init") (result i32)
        ;; 10 ms çok kısa: reddedilmeli (-3) ama init bunu yok sayıp 500 ms kaydeder
        (drop (call $timer (i64.const 10) (i32.const 9)))
        (call $timer (i64.const 500) (i32.const 7)))
      (func (export "shero_on_timer") (param $id i32)
        (if (i32.eq (local.get $id) (i32.const 7))
          (then (drop (call $osd (i32.const 0) (i32.const 4)))))))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());
    let mut rt = engine
        .instantiate(&manifest("timers", &["timer", "osd"]), src)
        .unwrap();
    rt.call_init(1_000).unwrap();
    assert_eq!(rt.timer_count(), 1, "10 ms zamanlayıcı kaydedilmemeli");

    assert_eq!(rt.tick(1_499).unwrap(), 0);
    assert!(host.lock().unwrap().osd_messages.is_empty());
    assert_eq!(rt.tick(1_500).unwrap(), 1);
    assert_eq!(rt.tick(1_600).unwrap(), 0);
    assert_eq!(rt.tick(2_000).unwrap(), 1);
    assert_eq!(host.lock().unwrap().osd_messages.len(), 2);
}

#[test]
fn shortcuts_dispatch_case_insensitively() {
    let src = r#"
    (module
      (import "shero" "shortcut_bind" (func $bind (param i32 i32 i32) (result i32)))
      (import "shero" "osd_show" (func $osd (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "F5")
      (data (i32.const 16) "pressed")
      (func (export "shero_plugin_init") (result i32)
        (call $bind (i32.const 0) (i32.const 2) (i32.const 3)))
      (func (export "shero_on_shortcut") (param $id i32)
        (if (i32.eq (local.get $id) (i32.const 3))
          (then (drop (call $osd (i32.const 16) (i32.const 7)))))))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());
    let mut rt = engine
        .instantiate(&manifest("keys", &["shortcut", "osd"]), src)
        .unwrap();
    rt.call_init(0).unwrap();
    assert_eq!(rt.dispatch_shortcut("f5", 10).unwrap(), 1);
    assert_eq!(rt.dispatch_shortcut("F6", 10).unwrap(), 0);
    assert_eq!(host.lock().unwrap().osd_messages, vec!["pressed".to_string()]);
}

#[test]
fn invalid_guest_pointer_is_rejected_not_trapped() {
    let src = r#"
    (module
      (import "shero" "osd_show" (func $osd (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "shero_plugin_init") (result i32)
        (call $osd (i32.const 0x7fffffff) (i32.const 10))))
    "#;
    let (host, engine) = engine_with(SandboxConfig::default());
    let mut rt = engine.instantiate(&manifest("badptr", &["osd"]), src).unwrap();
    assert!(matches!(rt.call_init(0), Err(PluginError::InitFailed(-2))));
    assert!(host.lock().unwrap().osd_messages.is_empty());
}
