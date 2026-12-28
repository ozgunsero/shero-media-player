# Shero Media Player

Rust + libmpv ile yazılmış, açık/koyu temalı Windows medya oynatıcısı.

## Kurulum

### Hazır paket

**Kurulumla:** Sürümler sayfasındaki `shero-media-player-<sürüm>-setup.exe` dosyasını çalıştırın. Kurulum bitince
uygulama, Codec Yöneticisi önde açılır ve eksik codec'leri hazırlar (Windows bir kez yönetici onayı ister).
Bu yalnızca ilk açılışta olur. Kurulum dosyası `tools/setup.ps1` ile, SetupBuilder kullanılarak üretilir.

**Kurulumsuz:** Sürümler sayfasındaki `shero-media-player-<sürüm>-windows-x64.zip` dosyasını bir klasöre açıp
`shero-media-player.exe` dosyasını çalıştırın. Paket `libmpv-2.dll` dosyasını içerir.

### libmpv'yi elle kurma

Kaynaktan derlediyseniz ya da farklı bir libmpv sürümü kullanmak istiyorsanız:

1. <https://github.com/zhongfly/mpv-winbuild/releases> sayfasından `mpv-dev-lgpl-x86_64-….7z` arşivini indirin.
2. İndirdiğiniz dosyanın SHA-256 değerini sayfadaki değerle karşılaştırın: `Get-FileHash dosya.7z`
3. Arşivdeki `libmpv-2.dll` dosyasını `shero-media-player.exe` ile aynı klasöre koyun
   (PATH üzerindeki bir klasör de olur; `mpv-2.dll` adı da tanınır).

DLL bulunamazsa uygulama yine açılır ve nedenini ekranda gösterir. Yüklenen sürüm **Hakkında** penceresinde görünür.

## Özellikler

- **Oynatma:** dosya, klasör ve internet adresi; sürükle-bırak; liste ve tekrar modları; kare kare ilerleme; A-B döngüsü;
  0,25–4x hız; ekran görüntüsü; kalınan yerden devam; donanım hızlandırma (D3D11VA, NVDEC, DXVA2); GLSL gölgelendiriciler.
- **Ses:** 10 bant ekolayzır, hazır ve kişisel presetler, gece modu, ses seviyesi dengeleme, çıkış cihazı, senkron ayarı.
- **Altyazı:** srt, ass, ssa, vtt, sub; aynı klasördeki dosyaları kendiliğinden bulma; iki altyazıyı birlikte gösterme;
  canlı gecikme ayarı; UTF-8 olmayan dosyalar için seçilebilir kodlama.
- **Dil:** Türkçe ve İngilizce; Ayarlar > Genel ya da sağ tuş > Görünüm altındaki "Dil / Language" ile yeniden başlatmadan değişir.
  İlk açılışta Windows bölge ayarına göre seçilir.
- **Arayüz:** iki temaya uyan 67 özel ikon, ses çubuğunda fare tekerleği, gizlenebilen oynatma listesi (alt çubuktaki düğme ya da P), dallı sağ tuş menüsü, açık/koyu/sistem teması, vurgu rengi, arayüz ölçeği, aranabilir ayarlar,
  çakışmaları gösteren kısayol düzenleyici, ayarları dosyaya aktarma ve geri alma.
- **Eklentiler:** wasmtime ile yalıtılmış WebAssembly eklentileri. Örnek: `hello-osd` (pakette `examples`, depoda `plugins` klasöründe), şablon: `plugins/_template`.

Kullanım: `shero-media-player.exe [--data-dir <klasör>] [dosya | klasör | adres]`

Ayarlar, kalınan yerler, presetler ve `logs\shero.log` dosyası `%APPDATA%\SheroMediaPlayer\` altındadır.

## Bilinen sınırlar

- **Codec yöneticisi:** LAV Filters, MPC Video Renderer ve xy-VSFilter'ı tarar ve kurar. Dosya uygulamanın yanındaki `codecs`
  klasöründeyse internetsiz kurar; yoksa ya da yenisi varsa projenin GitHub sayfasından indirir. Hepsi SHA-256 ile doğrulanır.
  Oynatma için ayrıca codec gerekmez, FFmpeg libmpv'nin içindedir.
- **Eski eklentiler (Winamp, VapourSynth, AviSynth, DirectShow):** yalnızca taranır ve uyumluluk raporu verilir, çalıştırılmaz.
- **Varsayılan oynatıcı:** Kurulum, uygulamayı Windows'un varsayılan uygulamalar listesine ekler; taşınabilir sürümde
  Ayarlar > Genel > *Windows'ta seç* aynı işi yapar. Seçimi Windows gereği kullanıcı yapar.
- **Sürüm güncelleme:** Ayarlar > Genel'den ya da açılışta (kapatılabilir) GitHub'daki son sürüme bakılır. Kurulumla
  yüklenen kopyada yeni kurulum dosyası indirilir, SHA-256 ile doğrulanır ve başlatılır; zip kopyasında indirme sayfası açılır.
  Denetim GitHub'a oturumsuz bağlanır, bu yüzden yalnızca depo herkese açıkken çalışır.
- Yalnızca Windows 11 x64 üzerinde denendi.

## Kaynaktan derleme

Gerekenler: Rust (stable, MSVC) ve Visual Studio C++ derleme araçları.

```powershell
cargo build --release -p player-ui
```

Eski eklenti taraması için `bridge-host.exe`, oynatıcının yanında durmalıdır. 32 bit eklentiler ayrı bir derleme ister;
bu derleme henüz denenmedi:

```powershell
cargo build --release -p plugin-legacy-bridge --bin bridge-host
```

```powershell
cargo build --release -p plugin-legacy-bridge --bin bridge-host --target i686-pc-windows-msvc
```

32 bit dosyayı `bridge-host-x86.exe` adıyla kopyalayın (`bridge-host*.exe` adları taranır).

### Testler

```powershell
cargo test --workspace
```

Gerçek libmpv testleri için `libmpv-2.dll` dosyasını `target\debug` klasörüne koyun ve şu ortam değişkenlerini verin.
Verilmeyen testler atlanır.

| Değişken | Video |
|---|---|
| `SHERO_TEST_MEDIA` | 15 dakikadan uzun |
| `SHERO_TEST_SHORT` | yanında aynı adlı altyazı bulunan |
| `SHERO_TEST_DUAL` | yanında Türkçe ve İngilizce altyazı bulunan |

Bağımlılık değişince lisans listesini yenileyin: `python tools/third_party.py`

## Kod düzeni

| Paket | Görevi |
|---|---|
| `i18n` | arayüz dili; metinler kodda iki dilde yan yana yazılır |
| `player-core` | libmpv bağlantısı ve çizim, ekolayzır, altyazı, liste, kalınan yer |
| `player-ui` | egui arayüzü, menüler (`menu.rs`), ayarlar, uygulama |
| `plugin-wasm` | WebAssembly eklenti motoru |
| `plugin-legacy-bridge` | eski eklenti taraması ve ayrı süreçteki köprü |
| `codec-manager` | codec taraması, SHA-256 doğrulamalı indirme ve kurulum |

## Lisans

Kaynak kod: MIT veya Apache-2.0. Bağımlılıklar: `THIRD_PARTY_LICENSES.txt`. Paketteki libmpv için: `third_party/libmpv/NOTICE.txt`.
