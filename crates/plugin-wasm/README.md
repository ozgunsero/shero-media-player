# plugin-wasm

wasmtime (52.x) tabanlı, sandbox'lı WebAssembly eklenti motoru. Core WebAssembly modülü kullanır (Component Model değil).

## Modüller

| Modül | İçerik |
|---|---|
| `manifest` | `plugin.toml` ayrıştırma ve doğrulama (`PluginManifest::parse`) |
| `registry` | `plugins/` keşfi, kalıcı etkin/devre dışı JSON durumu, dizin kopyalama |
| `host` | `PlayerHost` trait'i, `Permission` izin modeli, `MockHost` (test) |
| `runtime` | `WasmEngine` / `PluginRuntime`: derleme, host fonksiyonları, yakıt ve bellek limitleri |
| `manager` | `PluginManager`: yükle, kaldır, etkinleştir, devre dışı bırak, zamanlayıcı/kısayol dağıtımı |

Bir eklentinin hatası (bozuk manifest, eksik `.wasm`, derleme/init/çalışma hatası) yalnızca o eklentiyi etkiler; diğerleri ve uygulama çalışmaya devam eder.

## plugin.toml

```toml
[plugin]
id = "hello-osd"                  # 1-64 karakter: a-z, 0-9, '-', '_'
name = "Hello OSD"
version = "0.1.0"                 # MAJOR.MINOR.PATCH
author = "..."                    # isteğe bağlı
description = "..."               # isteğe bağlı
entry = "hello_osd.wasm"          # eklenti dizinine göre göreli, .wasm
permissions = ["osd"]             # isteğe bağlı
```

Bilinmeyen alan veya izin adı manifest hatasıdır. İzinler: `osd`, `playback.read`, `playback.control`, `subtitles.read`, `timer`, `shortcut`.
`_` veya `.` ile başlayan dizinler (ör. `plugins/_template`) keşfe dahil edilmez.

## Host API (`shero` modülü)

| Fonksiyon | İzin | Açıklama |
|---|---|---|
| `osd_show(ptr i32, len i32) -> i32` | `osd` | Ekranda OSD bildirimi |
| `playback_state() -> i32` | `playback.read` | 0 durdu, 1 oynuyor, 2 duraklatıldı |
| `playback_position_ms() -> i64` | `playback.read` | Konum (ms) |
| `playback_duration_ms() -> i64` | `playback.read` | Süre (ms) |
| `playback_play() -> i32` / `playback_pause() -> i32` | `playback.control` | Oynat / duraklat |
| `playback_seek_ms(ms i64) -> i32` | `playback.control` | Konuma atla (≥ 0) |
| `subtitle_text(ptr i32, cap i32) -> i32` | `subtitles.read` | Altyazı UTF-8 metnini eklenti belleğine yazar; yazılan bayt, 0 = altyazı yok |
| `timer_every(interval_ms i64, id i32) -> i32` | `timer` | Periyodik zamanlayıcı (≥ 100 ms); `shero_on_timer(id)` ile geri çağrılır |
| `shortcut_bind(ptr i32, len i32, id i32) -> i32` | `shortcut` | Kısayol (ör. `"F5"`, büyük/küçük harf duyarsız); `shero_on_shortcut(id)` ile geri çağrılır |

Dönüş kodları: `-1` izin yok, `-2` bellek hatası (geçersiz işaretçi), `-3` geçersiz argüman, `-4` tampon küçük.
String'ler UTF-8 olarak eklenti doğrusal belleğinden okunur (en fazla 4096 bayt).

Eklentinin dışa aktardığı fonksiyonlar (hepsi isteğe bağlı, `memory` dışında): `memory`, `shero_plugin_init() -> i32` (0 = başarılı), `shero_on_timer(id i32)`, `shero_on_shortcut(id i32)`.

Eklenti `shero` dışında import ediyorsa (ör. WASI `fd_write`) yüklenmez: dosya sistemi ve ağ erişimi yoktur.

## Sandbox

- **Yakıt (fuel):** her dışa aktarılmış fonksiyon çağrısına `SandboxConfig::fuel_per_call` bütçesi verilir; biterse çağrı `PluginError::OutOfFuel` ile sonlanır (sonsuz döngü koruması).
- **Bellek:** `SandboxConfig::memory_limit_bytes` (varsayılan 16 MiB) doğrusal bellek üst sınırıdır.
- **İzinler:** her host fonksiyonu önce izni kontrol eder; izin yoksa `-1` döner ve oynatıcıya dokunulmaz.
- Epoch tabanlı kesme bu sürümde yoktur; yakıt yeterli koruma sağlar.

## Host'u bağlamak

`PlayerHost` trait'ini `player-core` (veya test için `MockHost`) uygular ve `Arc<Mutex<dyn PlayerHost>>` olarak `PluginManager::new`'e verilir. Zamanlayıcılar ve kısayollar için UI döngüsü `PluginManager::tick(now_ms)` ve `PluginManager::dispatch_shortcut(key, now_ms)` çağırmalıdır.

## Örnek eklenti ve derleme

`plugins/hello-osd/` eklentisi yüklenince "Hello from Shero plugin!" OSD bildirimi gösterir.

- Kaynak: `plugins/hello-osd/src/hello_osd.wat` (WAT metni)
- Derlenmiş ikili (commit'li): `plugins/hello-osd/hello_osd.wasm`

WAT'tan yeniden derleme (workspace kökünden; `wat` crate'i ile):

```powershell
cargo run -p plugin-wasm --example build_wat -- plugins/hello-osd/src/hello_osd.wat plugins/hello-osd/hello_osd.wasm
```

`tests/example_plugin.rs` commit'li `.wasm` dosyasının kaynakla eşleştiğini doğrular.

Şablon: `plugins/_template/` (`plugin.toml`, `src/plugin.wat`, `README.md`).

## Testler

```powershell
cargo test -p plugin-wasm
```

Kapsam: manifest doğrulama, keşif (bozuk/yinelenen/şablon), durum kalıcılığı, izin reddi, yakıt ile sonsuz döngü kesme, bellek limiti, WASI import reddi, OSD/oynatma/altyazı (bellek I/O)/zamanlayıcı/kısayol host çağrıları, kurulum-kaldırma, etkin/devre dışı kalıcılığı, çalışma hatasında yalnızca hatalı eklentinin kaldırılması.
