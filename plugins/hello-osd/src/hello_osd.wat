;; hello-osd: yüklenince OSD bildirimi gösterir.
;; "Hello from Shero plugin!" metni 24 bayt.
(module
  ;; Host API: 0 = başarılı, negatif = hata kodu.
  (import "shero" "osd_show" (func $osd_show (param i32 i32) (result i32)))

  (memory (export "memory") 1)
  (data (i32.const 0) "Hello from Shero plugin!")

  (func (export "shero_plugin_init") (result i32)
    (drop (call $osd_show (i32.const 0) (i32.const 24)))
    (i32.const 0)
  )
)
