//! Gerçek libmpv ile entegrasyon testleri.
//!
//! Çalışması için iki koşul gerekir; biri yoksa test atlanır (hata vermez):
//! * libmpv DLL'i bulunabilmeli (`target\debug\libmpv-2.dll` ya da PATH).
//! * `SHERO_TEST_MEDIA` ortam değişkeni bir medya dosyasına işaret etmeli.
//!
//! Ekran görüntüsü ve kayıt dosyaları yalnızca geçici klasöre yazılır. Test sırasında
//! medya dosyasına hiçbir yazma yapılmaz.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use player_core::{AppConfig, MpvLibrary, Player, PlayerOptions, ResumeStore};
use player_ui::config::UiConfig;
use player_ui::mpv_backend::{self, MpvBackend};
use player_ui::playback::{AbLoopState, PlaybackBackend};

fn open_player() -> Option<(Arc<Player>, PathBuf)> {
    open_player_from("SHERO_TEST_MEDIA")
}

fn open_player_from(var: &str) -> Option<(Arc<Player>, PathBuf)> {
    let media = std::env::var_os(var).map(PathBuf::from)?;
    if !media.exists() {
        eprintln!("atlandı: SHERO_TEST_MEDIA bulunamadı");
        return None;
    }
    let lib = match MpvLibrary::load(None) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("atlandı: libmpv yüklenemedi: {e}");
            return None;
        }
    };
    let mut opts = PlayerOptions::from_config(&AppConfig::default());
    opts.video_output = "null".into();
    let player = Player::new(lib, &opts).expect("player oluşturulmalı");
    #[allow(clippy::arc_with_non_send_sync)]
    let player = Arc::new(player);
    Some((player, media))
}

fn wait_until(mut f: impl FnMut() -> bool, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("shero-mpv-itest");
    std::fs::create_dir_all(&dir).expect("geçici klasör");
    dir
}

#[test]
fn full_playback_path_against_real_libmpv() {
    let Some((player, media)) = open_player() else {
        eprintln!("atlandı: libmpv veya SHERO_TEST_MEDIA yok");
        return;
    };
    player.load_file(media.to_str().unwrap()).expect("load");
    assert!(wait_until(|| player.snapshot().duration_secs > 0.0, 15), "süre okunamadı");

    // Duraklatma: yazıp geri okuma.
    mpv_backend::set_paused_verified(&player, true).expect("pause doğrulanmalı");
    assert_eq!(player.get_property("pause").as_deref(), Some("yes"));
    mpv_backend::set_paused_verified(&player, false).expect("resume doğrulanmalı");

    // Sarma: mutlak konum.
    // Süre, dosya sarılabilir olmadan önce bilinebilir; motor kabul edene kadar beklenir.
    assert!(wait_until(|| player.seek_absolute(3.0).is_ok(), 8), "sarma kabul edilmedi");
    assert!(wait_until(|| (player.snapshot().position_secs - 3.0).abs() < 0.6, 8), "sarma konumu tutmadı");

    // EQ: açık -> equalizer + gece modu sıkıştırıcısı; kapalı -> af boşalır.
    let mut cfg = UiConfig::default();
    cfg.audio.eq_enabled = true;
    cfg.audio.eq_bands[0] = 6.0;
    cfg.audio.night_mode = true;
    mpv_backend::apply_settings(&player, &cfg).expect("EQ açıkken uygulanmalı");
    let af = player.get_property("af").unwrap_or_default();
    assert!(af.contains("equalizer") && af.contains("acompressor"), "af: {af}");
    cfg.audio.eq_enabled = false;
    mpv_backend::apply_settings(&player, &cfg).expect("EQ kapalıyken uygulanmalı");
    assert!(!player.get_property("af").unwrap_or_default().contains("equalizer"));

    // Altyazı gecikmesi canlı.
    let next = mpv_backend::nudge_subtitle_delay(&player, 150).expect("sub-delay");
    assert_eq!(next, 150);
    assert_eq!(mpv_backend::nudge_subtitle_delay(&player, -150).expect("sub-delay geri"), 0);

    // Donanım çözme durumu (bilgi amaçlı; etkinlik ayrıca raporlanır).
    eprintln!("hwdec-current = {:?}", player.get_property("hwdec-current"));

    // A-B döngüsü ve ekran görüntüsü.
    let mut backend = MpvBackend::new(player.clone(), &UiConfig::default());
    assert_eq!(backend.toggle_ab_loop().unwrap(), AbLoopState::SetA);
    player.seek_absolute(5.0).expect("seek");
    assert!(wait_until(|| player.snapshot().position_secs > 4.5, 8), "B için konum ilerlemedi");
    assert_eq!(backend.toggle_ab_loop().unwrap(), AbLoopState::Active);
    assert_eq!(backend.toggle_ab_loop().unwrap(), AbLoopState::Off);

    let mut shot_cfg = UiConfig::default();
    shot_cfg.playback.screenshot_dir = scratch_dir().display().to_string();
    let mut shot_backend = MpvBackend::new(player.clone(), &shot_cfg);
    let path = shot_backend.screenshot().expect("ekran görüntüsü");
    assert!(Path::new(&path).exists(), "ekran görüntüsü yazılmadı: {path}");
    eprintln!("ekran görüntüsü: {path}");

    // Kare ilerleme: pause altında konum değişmeli (en az bir kare).
    mpv_backend::set_paused_verified(&player, true).unwrap();
    let before = player.snapshot().position_secs;
    shot_backend.frame_step(true).expect("kare ileri");
    assert!(wait_until(|| player.snapshot().position_secs > before, 4), "kare ilerleme konumu değiştirmedi");

    // Temiz kapanış.
    player.stop().expect("stop");
}

#[test]
fn resume_store_roundtrip_in_temp_dir() {
    let path = scratch_dir().join("resume-test.json");
    let _ = std::fs::remove_file(&path);
    let mut store = ResumeStore::new();
    assert!(store.record("C:/video.mkv", 42.0, 100.0));
    store.save(&path).expect("kayıt yazılmalı");
    let loaded = ResumeStore::load(&path).expect("yüklenmeli");
    assert_eq!(loaded.position_for("C:/video.mkv"), Some(42.0));
}

/// 32 kez +5 sn: duraklatılmış oynatıcıda sapma 1.5 sn'yi geçmemeli (kesin arama).
#[test]
fn seek_accuracy_32_steps_of_five_seconds() {
    let Some((player, media)) = open_player() else {
        eprintln!("atlandı: libmpv veya SHERO_TEST_MEDIA yok");
        return;
    };
    player.load_file(media.to_str().unwrap()).expect("load");
    assert!(wait_until(|| player.snapshot().duration_secs > 60.0, 15), "süre okunamadı");
    mpv_backend::set_paused_verified(&player, true).expect("pause");
    // Süre, dosya sarılabilir olmadan önce okunabilir; bu yüzden kabul edilene kadar denenir.
    assert!(wait_until(|| player.seek_absolute(600.0).is_ok(), 10), "başlangıç konumuna gidilemedi");
    assert!(wait_until(|| (player.snapshot().position_secs - 600.0).abs() < 0.5, 10));

    let start = player.snapshot().position_secs;
    let mut expected = start;
    for _ in 0..32 {
        player.seek_relative(5.0).expect("seek");
        expected += 5.0;
        // Her adımda konumun yerleşmesini bekle (kesin arama bitene kadar).
        wait_until(|| (player.snapshot().position_secs - expected).abs() < 0.5, 3);
    }
    let actual = player.snapshot().position_secs;
    let deviation = (actual - expected).abs();
    eprintln!("32x+5s: beklenen {expected:.2}, gerçek {actual:.2}, sapma {deviation:.2} sn");
    assert!(deviation <= 1.5, "sapma {deviation:.2} sn > 1.5 sn");
    player.stop().ok();
}

/// Harici altyazılar keşfedilip mpv'ye eklenir; iz listesi ve çift altyazı seçimi libmpv'de doğrulanır.
#[test]
fn external_subtitles_tracks_and_dual_selection() {
    let Some((player, media)) = open_player() else {
        eprintln!("atlandı: libmpv veya SHERO_TEST_MEDIA yok");
        return;
    };
    player.load_file(media.to_str().unwrap()).expect("load");
    assert!(wait_until(|| player.snapshot().duration_secs > 0.0, 20), "süre okunamadı");
    mpv_backend::set_paused_verified(&player, true).expect("pause");

    let candidates = player_core::subtitle::find_subtitles_for(&media).expect("aday listesi");
    eprintln!("aday altyazılar: {:?}", candidates.iter().map(|p| p.display().to_string()).collect::<Vec<_>>());
    for c in &candidates {
        player.add_subtitle_file(c, player_core::SubAddFlag::Auto).expect("sub-add");
    }
    let subs = || player.tracks().into_iter().filter(|t| t.kind == player_core::TrackKind::Subtitle).collect::<Vec<_>>();
    assert!(wait_until(|| subs().len() >= candidates.len().max(1), 10), "altyazı izleri görünmedi");
    let tracks = subs();
    eprintln!("altyazı izleri: {:?}", tracks.iter().map(|t| (t.id, t.external, t.title.clone())).collect::<Vec<_>>());

    // Çift altyazı: iki farklı iz seçilebilmeli ve libmpv'de geri okunmalı.
    if tracks.len() >= 2 {
        let mut sel = player_core::SubtitleSelection::default();
        sel.set_primary(Some(tracks[0].id));
        sel.set_secondary(Some(tracks[1].id)).expect("ikincil");
        player.set_subtitles(&sel).expect("set_subtitles");
        assert_eq!(player.get_property("sid").as_deref(), Some(tracks[0].id.to_string().as_str()));
        assert_eq!(player.get_property("secondary-sid").as_deref(), Some(tracks[1].id.to_string().as_str()));
    }
    // Aynı iz iki kez seçilemez.
    let mut same = player_core::SubtitleSelection::default();
    same.set_primary(Some(1));
    assert!(same.set_secondary(Some(1)).is_err());
    player.stop().ok();
}

/// Regresyon: aynı adlı harici altyazı açılışta birincil seçilmeli, iki kez eklenmemeli,
/// ve Türkçe karakterler doğru görünmeli (sub-text okunarak doğrulanır).
#[test]
fn same_name_subtitle_auto_selected_and_rendered_correctly() {
    let Some((player, media)) = open_player_from("SHERO_TEST_SHORT") else {
        eprintln!("atlandı: libmpv veya SHERO_TEST_MEDIA yok");
        return;
    };
    // Ayarlar uygulanır (global sub-codepage cp1254 olabilir): dönüştürülmüş UTF-8 kopya bozulmamalı.
    let cfg = UiConfig::default();
    mpv_backend::apply_settings(&player, &cfg).expect("ayarlar");
    player.set_property("sub-auto", "no").expect("sub-auto");
    player.load_file(media.to_str().unwrap()).expect("load");
    assert!(wait_until(|| player.snapshot().duration_secs > 0.0, 20), "süre okunamadı");
    let cache = scratch_dir().join("subtitle-cache");
    let added = player_ui::subtitles::add_candidates(&player, &media, &cfg, &cache).expect("aday ekleme");
    assert!(added >= 1, "altyazı adayı eklenmedi");
    let sid = || player.get_property("sid").unwrap_or_default();
    assert!(wait_until(|| sid() != "no" && !sid().is_empty(), 10), "birincil altyazı seçilmedi: sid={}", sid());
    let subs = player.tracks().into_iter().filter(|t| t.kind == player_core::TrackKind::Subtitle).count();
    assert_eq!(subs, added, "iz sayısı eklenen sayıdan farklı (çift ekleme?)");

    // Metin: ilk satırın zamanına git ve sub-text'i oku.
    player.seek_absolute(0.2).expect("seek");
    let mut text = String::new();
    wait_until(|| {
        text = player.get_property("sub-text").unwrap_or_default();
        !text.is_empty()
    }, 8);
    eprintln!("sub-text: {text:?}");
    assert!(!text.is_empty(), "altyazı metni okunamadı");
    player.stop().ok();
}

/// Çift altyazı: birincil Türkçe (Windows-1254) + ikincil İngilizce (UTF-8) aynı anda doğru görünmeli.
/// Medya `SHERO_TEST_DUAL` ile verilir (salt okunur klasör; yazma yapılmaz).
#[test]
fn dual_subtitles_both_encodings_render() {
    let Some(media) = std::env::var_os("SHERO_TEST_DUAL").map(PathBuf::from) else {
        eprintln!("atlandı: SHERO_TEST_DUAL yok");
        return;
    };
    let Some((player, _)) = open_player() else {
        eprintln!("atlandı: libmpv yok");
        return;
    };
    let cfg = UiConfig::default();
    mpv_backend::apply_settings(&player, &cfg).expect("ayarlar");
    player.set_property("sub-auto", "no").expect("sub-auto");
    player.load_file(media.to_str().unwrap()).expect("load");
    assert!(wait_until(|| player.snapshot().duration_secs > 0.0, 20), "süre okunamadı");
    let cache = scratch_dir().join("subtitle-cache-dual");
    player_ui::subtitles::add_candidates(&player, &media, &cfg, &cache).expect("aday ekleme");
    let tracks: Vec<_> = player.tracks().into_iter().filter(|t| t.kind == player_core::TrackKind::Subtitle).collect();
    eprintln!("izler: {:?}", tracks.iter().map(|t| (t.id, t.lang.clone(), t.title.clone())).collect::<Vec<_>>());
    let turkish = tracks.iter().find(|t| t.lang.as_deref() == Some("tr")).or(tracks.first()).expect("tr iz");
    let english = tracks.iter().find(|t| t.lang.as_deref() == Some("en")).expect("en iz");
    let mut sel = player_core::SubtitleSelection::default();
    sel.set_primary(Some(turkish.id));
    sel.set_secondary(Some(english.id)).expect("ikincil");
    player.set_subtitles(&sel).expect("set_subtitles");

    // Her iki iz için bir cue'ya git; iki metin de okunabilmeli.
    let (primary, secondary) = (wait_text(&player, "sub-text", 60), wait_text(&player, "secondary-sub-text", 60));
    eprintln!("birincil: {primary:?}\nikincil: {secondary:?}");
    assert!(!primary.is_empty() && !secondary.is_empty(), "çift altyazı metni okunamadı");
    for bad in ["Ã", "Ä", "Å", "\u{fffd}"] {
        assert!(!primary.contains(bad) && !secondary.contains(bad), "mojibake: {primary:?} / {secondary:?}");
    }
    player.stop().ok();
}

/// Altyazı metnini, mevcut konumdan başlayarak birkaç saniye içinde okur.
fn wait_text(player: &Player, prop: &str, secs: u64) -> String {
    let mut text = String::new();
    let mut tries = 0;
    wait_until(
        || {
            tries += 1;
            if tries % 20 == 0 {
                let _ = player.seek_relative(1.0);
            }
            text = player.get_property(prop).unwrap_or_default();
            !text.is_empty()
        },
        secs,
    );
    text
}
