# Durum

Son güncelleme: 2026-12-16

## Şu an

- Karar: masaüstü uygulaması saf Rust, egui ile yazılacak. Plan: `docs/plans/2026-12-16-rust-redesign.md`.
- Çalışma dalı `rust-2.0` (yerel, gönderilmedi). Electron uygulaması `legacy/` içine taşındı ve donduruldu; Rust uygulaması kökte (`Cargo.toml`, `src/`, `locales/`). "Faz 0" ve "Bilinen sorunlar" bölümleri Electron sürümünü anlatır, oradaki yollar `legacy/` altındadır.
- `release.yml` `v*` etiketinde hâlâ `legacy/` içindeki Electron'u yayınlar; Rust paketi hazır olunca değişmeli.
- Faz 0 (Electron 1.6.2) kodu `rust-2.0` dalında commit edildi; yayın yapılmadı. `tsc`, tarama/sürüm/tepsi betikleri ve `vite build` geçiyor. Uygulama açılarak denenmedi, kurulum paketi üretilmedi.
- Faz 1: Seçenek 3 (kartlar ve ayrıntı paneli) seçildi, yedi ekran çizildi.
- Faz 2, birinci bölüm bitti: kökte `unreal-hub` 2.0.0-alpha.1 crate'i; `store` (veri dosyaları), `detect` (motor ve proje algılama), `i18n`. Sırada proje işlemleri, git, ini ve yedek. Arayüz yok.
- Yerelleştirme: tr, en, zh-CN tam. Yeni dil = `locales/<kod>.json`. Rehber `docs/TRANSLATING.md`, kontrol `cargo test locale`. CI (`check.yml`) şimdilik yalnız `legacy/` dosyalarını denetler.

## Rust çekirdeği

- Kontrol: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (20 test).
- Penceresiz deneme, yalnız okur: `unreal-hub scan engines|projects [--data-dir KLASÖR]`.
- Bu makinede release derlemesiyle süre (10 tekrar, dosya önbelleği sıcak): motorlar 3-7 ms (3 motor), projeler 9-17 ms (6 proje). İlk çalıştırmada 29 ms ve 70 ms.
- İlk yazmadan önce JSON dosyaları `backup-before-2.0/` klasörüne bir kez kopyalanır. `epic_token.json` düz metin token içerdiği için kopyalanmaz.
- Bozuk dosyaya yazılmaz, `store-corrupt` kodu döner; `set_aside_corrupt` dosyayı yeniden adlandırıp yolu açar.
- Gizlenen projeler iki dosyaya da yazılır. Eski gizlenenlerin `excluded.json` dosyasına geçmesi için açılışta `sync_hidden`, bulunan motorların eklentiye görünmesi için tarama sonrası `remember_engines` çağrılmalı (arayüz adımında).
- Denenmedi: gerçek `LauncherInstalled.dat` ve `.item` dosyaları (bu makinede yok), GUID ile kayıtlı kaynak derleme, Linux ve macOS.

## Faz 0 ile düzelenler

- `publish.owner` iki dosyada da `Sami-Uysal`; sürüm `1.6.2`; `v*` etiketi yine yayın başlatıyor.
- `electron/services/launcher.ts`: motorlar V2 `engines-cache.json`, HKCU ve HKLM kayıtları ve `LauncherInstalled.dat` üzerinden de bulunuyor. Ayarsız denemede bu makinedeki 3 motor bulundu.
- `launch-project` argümanla açarken doğru sürümün motorunu seçiyor.
- Pazar sayfası `fab.jsonl` içindeki, diskte duran indirmeleri listeliyor. Bu makinede diskte indirme olmadığından gerçek veriyle görülmedi.
- `README.md` yeniden Türkçe.

## Bilinen sorunlar

1. Epic token'ı `epic_token.json` içinde düz metin duruyor (Rust sürümünde DPAPI).
2. Eklenti `excluded.json` okuyor, uygulama `excluded-projects.json` yazıyor; gizlenen projeler eklentide görünüyor.
3. Eklenti motorları `config.json` `enginePaths` alanından okuyor; V2'den bulunanlar oraya yazılmıyor.
4. Projeler yalnız eklenen klasörlerde aranıyor; `EditorSettings.ini` son açılanları Rust sürümünde okunacak.
5. Site kapalı: alan adının kaydı dolmuş.
6. Mağazadan indirme bugünkü haliyle eksik: Fab kütüphanesi çekilmiyor, ikili manifest okunmuyor, indirilen paket projeye kurulmuyor. Nedenleri ve çözüm planda, "Epic ve Fab" bölümünde (Faz 2b). Asset Manager Studio 1.2.2 statik incelendi; girişli deneme yapılmadı.
7. `epic-auth.ts` indirme günlüğünü masaüstüne yazıyor ve Asset Manager Studio'nun User-Agent'ını kullanıyor.

## Design file

`design/unrealhub.figcraft`: seçilen tasarım "Seçenek 3" (Projeler) ve "Ekran - ..." kareleri. Değişkenler `UnrealHub` koleksiyonunda; katmanlara henüz bağlı değil. Elenen Seçenek 1, 2 ve Concept A, B, C aynı sayfada. Yazı tipi Inter.
