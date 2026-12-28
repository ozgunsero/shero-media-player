# İkon listesi

Shero Media Player 0.3.0 arayüzündeki butonlar ve kategoriler. "Dosya adı" sütunu, çizilecek ikonun adıdır.

## Çizim kuralları

- **Biçim:** SVG. Çizim programı SVG veremiyorsa saydam zeminli 128×128 PNG.
- **Tuval:** 24×24 (`viewBox="0 0 24 24"`), kenarlarda 2 birim boşluk.
- **Renk:** Tek renk çizilirse uygulama ikonu temaya göre boyayabilir: normal, soluk (pasif) ve vurgu rengi (açık).
  Çok renkli çizilirse ikon hem koyu hem açık zeminde okunmalıdır.
- **Kalınlık:** Bütün sette aynı çizgi kalınlığı; öneri 2 birim. İkonlar ekranda yaklaşık 16–24 piksel görünür, ince ayrıntı kaybolur.
- **Yazı:** İkonun içinde Türkçe ya da İngilizce sözcük olmamalı; arayüz iki dilli. Rakam olabilir.
- **Zemin:** Yalnızca simge çizilir. Buton zemini ve üzerine gelme rengi uygulamadan gelir.

## 1. Alt kontrol çubuğu (13 ikon, en görünür olanlar)

| # | Dosya adı | Buton | İngilizcesi | Şu an |
|---|---|---|---|---|
| 1 | `previous` | Önceki | Previous | simge |
| 2 | `play` | Oynat | Play | simge |
| 3 | `pause` | Duraklat | Pause | simge |
| 4 | `stop` | Durdur | Stop | simge |
| 5 | `next` | Sonraki | Next | simge |
| 6 | `seek-back` | 5 saniye geri | Back 5 s | yazı: −5s |
| 7 | `seek-forward` | 5 saniye ileri | Forward 5 s | yazı: +5s |
| 8 | `volume-on` | Ses açık | Sound on | simge |
| 9 | `volume-off` | Sessiz | Muted | simge |
| 10 | `screenshot` | Ekran görüntüsü | Screenshot | simge |
| 11 | `playlist` | Oynatma listesini göster / gizle | Show / hide playlist | simge |
| 12 | `fullscreen` | Tam ekran | Full screen | simge |
| 13 | `fullscreen-exit` | Tam ekrandan çık | Exit full screen | simge |

`play` ile `pause`, `volume-on` ile `volume-off`, `fullscreen` ile `fullscreen-exit` aynı butonun iki hâlidir;
aynı boyda ve aynı ağırlıkta durmalıdır. `playlist` tek çizimdir, liste açıkken vurgu rengiyle boyanır.

Çubukta ikonsuz iki öğe daha var: hız seçimi ve ses kaydırıcısı.

## 2. Ayar kategorileri (9 ikon)

Ayarlar penceresinin sol sütunu. Şu an hepsi yalnızca yazı.

| # | Dosya adı | Kategori | İngilizcesi | İçindekiler |
|---|---|---|---|---|
| 1 | `cat-general` | Genel | General | dil, kaldığı yerden devam, ayarları aktarma |
| 2 | `cat-appearance` | Görünüm & Tema | Appearance & Theme | tema, vurgu rengi, ölçek |
| 3 | `cat-playback` | Oynatma & Video | Playback & Video | donanım hızlandırma, hız, tekrar, gölgelendirici |
| 4 | `cat-audio` | Ses & Ekolayzır | Audio & Equalizer | çıkış cihazı, 10 bant ekolayzır |
| 5 | `cat-subtitles` | Altyazı | Subtitles | yazı tipi, renk, çift altyazı |
| 6 | `cat-plugins` | Eklentiler | Plugins | eklenti yükleme, uyumluluk taraması |
| 7 | `cat-codecs` | Codecler | Codecs | codec yöneticisi |
| 8 | `cat-shortcuts` | Kısayollar | Shortcuts | klavye kısayolları |
| 9 | `cat-advanced` | Gelişmiş | Advanced | log, önbellek, libmpv parametreleri |

## 3. Menü kategorileri (4 yeni ikon)

Üst menü ve sağ tuş menüsünün dalları. Dördü ayar kategorileriyle aynı ikonu kullanabilir.

| Menü | İngilizcesi | Dosya adı |
|---|---|---|
| Dosya (sağ tuşta: Aç) | File / Open | `menu-file` (yeni) |
| Oynatma | Playback | `cat-playback` |
| Video | Video | `menu-video` (yeni) |
| Ses | Audio | `cat-audio` |
| Ekolayzır | Equalizer | `menu-equalizer` (yeni) |
| Altyazı | Subtitles | `cat-subtitles` |
| Görünüm | View | `cat-appearance` |
| Araçlar | Tools | `menu-tools` (yeni) |

## 4. Menü öğeleri (isteğe bağlı, 27 ikon)

| Menü | Dosya adı | Öğe | İngilizcesi |
|---|---|---|---|
| Dosya | `open-file` | Dosya… | File… |
| Dosya | `open-folder` | Klasör… | Folder… |
| Dosya | `open-url` | İnternet adresi… | Web address… |
| Dosya | `exit` | Çıkış | Exit |
| Oynatma | `speed` | Hız | Speed |
| Oynatma | `repeat-off` | Tekrar: Kapalı | Repeat: Off |
| Oynatma | `repeat-one` | Tekrar: Tek dosya | Repeat: One file |
| Oynatma | `repeat-all` | Tekrar: Tüm liste | Repeat: Whole list |
| Oynatma | `ab-loop` | A-B döngüsü | A-B loop |
| Oynatma | `frame-next` | Kare ileri | Next frame |
| Oynatma | `frame-previous` | Kare geri | Previous frame |
| Video | `hardware` | Donanım hızlandırma | Hardware decoding |
| Video | `aspect-ratio` | En-boy oranı | Aspect ratio |
| Ses | `audio-track` | Ses izi | Audio track |
| Ses | `audio-device` | Çıkış cihazı | Output device |
| Altyazı | `subtitle-primary` | Birincil altyazı (altta) | Primary subtitle (bottom) |
| Altyazı | `subtitle-secondary` | İkincil altyazı (üstte) | Secondary subtitle (top) |
| Altyazı | `subtitle-add` | Dosyadan ekle… | Add from file… |
| Altyazı | `encoding` | Karakter kodlaması | Character encoding |
| Görünüm | `language` | Dil / Language | Dil / Language |
| Görünüm | `theme-dark` | Koyu tema | Dark theme |
| Görünüm | `theme-light` | Açık tema | Light theme |
| Görünüm | `theme-system` | Sistem teması | System theme |
| Görünüm | `always-on-top` | Her zaman üstte | Always on top |
| Araçlar | `settings` | Ayarlar… | Settings… |
| Araçlar | `about` | Hakkında | About |
| Ekolayzır | `presets` | Hazır presetler / Kendi presetlerim | Built-in / My presets |

Eklentiler `cat-plugins`, Codec Yöneticisi `cat-codecs`, oynatma, ekran görüntüsü, tam ekran, sessiz ve
oynatma listesi öğeleri de 1. bölümdeki ikonları kullanabilir. Tema ikonları üst çubuğun sağındaki
Koyu / Açık / Sistem butonlarında da kullanılabilir.

## 5. Oynatma listesi ve pencere butonları (isteğe bağlı, 14 ikon)

| Dosya adı | Kullanıldığı butonlar | İngilizcesi |
|---|---|---|
| `add` | Listeye ekle, gölgelendirici ekle, + | Add |
| `clear` | Listeyi temizle | Clear |
| `remove` | × listeden kaldır, eklenti ve gölgelendirici kaldır | Remove |
| `minus` | − (gecikme ve boyut azaltma) | Decrease |
| `show-in-folder` | Klasörde göster, log ve yapılandırma klasörünü aç | Show in folder |
| `save` | Preset kaydet, raporu JSON olarak kaydet | Save |
| `delete` | Preset sil | Delete |
| `reset` | Sıfırla, varsayılana döndür | Reset |
| `import` | İçe aktar, manifest yükle | Import |
| `export` | Dışa aktar | Export |
| `move-up` | Gölgelendiriciyi yukarı taşı | Up |
| `scan` | Sistemi tara, klasör seç ve tara | Scan |
| `install` | Eklenti yükle, seçilenleri kur | Install |
| `copy` | Sistem bilgisini kopyala | Copy |

Onay pencerelerindeki Aç, Kur, İptal ve Vazgeç butonlarının yazı olarak kalması önerilir.

## Öncelik

Uygulamanın görünüşünü en çok 1, 2 ve 3. bölümler değiştirir: 13 + 9 + 4 = **26 ikon**.
4 ve 5. bölümler (27 + 14 = 41 ikon) sonradan eklenebilir.
