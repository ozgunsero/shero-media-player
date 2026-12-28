;; Eklenti şablonu (WAT). Derlemek için (workspace kökünden):
;;   cargo run -p plugin-wasm --example build_wat -- plugins/_template/src/plugin.wat plugins/_template/my_plugin.wasm
;; Sonra dizin adını ve plugin.toml içindeki id'yi "my-plugin" ile eşleşecek şekilde
;; plugins/ altına kopyalayın.
;;
;; Kullanılabilir host API (modül: "shero"):
;;   osd_show(ptr i32, len i32) -> i32                 [osd]
;;   playback_state() -> i32                           [playback.read]  0=durdu 1=oynuyor 2=duraklatıldı
;;   playback_position_ms() -> i64                     [playback.read]
;;   playback_duration_ms() -> i64                     [playback.read]
;;   playback_play() / playback_pause() -> i32         [playback.control]
;;   playback_seek_ms(ms i64) -> i32                   [playback.control]
;;   subtitle_text(ptr i32, cap i32) -> i32            [subtitles.read] yazılan bayt, 0=altyazı yok
;;   timer_every(interval_ms i64, id i32) -> i32       [timer]  min 100 ms; shero_on_timer(id) ile geri çağrılır
;;   shortcut_bind(ptr i32, len i32, id i32) -> i32    [shortcut] shero_on_shortcut(id) ile geri çağrılır
;; Hata kodları: -1 izin yok, -2 bellek hatası, -3 geçersiz argüman, -4 tampon küçük.
(module
  (import "shero" "osd_show" (func $osd_show (param i32 i32) (result i32)))

  (memory (export "memory") 1)
  (data (i32.const 0) "Merhaba!")

  (func (export "shero_plugin_init") (result i32)
    (drop (call $osd_show (i32.const 0) (i32.const 8)))
    (i32.const 0)
  )
)
