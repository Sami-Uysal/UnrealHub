# Durum

Son güncelleme: 2026-12-17

## Şu an

- Karar: masaüstü uygulaması saf Rust, egui ile yazılacak. Plan: `docs/plans/2026-12-16-rust-redesign.md`.
- Çalışma dalı `rust-2.0` (yerel, gönderilmedi). Electron uygulaması `legacy/` içine taşındı ve donduruldu; Rust uygulaması kökte (`Cargo.toml`, `src/`, `locales/`). "Faz 0" ve "Bilinen sorunlar" bölümleri Electron sürümünü anlatır, oradaki yollar `legacy/` altındadır.
- `release.yml` `v*` etiketinde hâlâ `legacy/` içindeki Electron'u yayınlar; Rust paketi hazır olunca değişmeli.
- Faz 0 (Electron 1.6.2) kodu `rust-2.0` dalında commit edildi; yayın yapılmadı. `tsc`, tarama/sürüm/tepsi betikleri ve `vite build` geçiyor. Uygulama açılarak denenmedi, kurulum paketi üretilmedi.
- Faz 1: Seçenek 3 (kartlar ve ayrıntı paneli) seçildi, yedi ekran çizildi.
- Faz 2, birinci bölüm bitti: kökte `unreal-hub` 2.0.0-alpha.1 crate'i; `store` (veri dosyaları), `detect` (motor ve proje algılama), `i18n`.
- Faz 2, ikinci bölüm bitti: proje işlemleri, git, INI, eklentiler, not ve kanban, yedek. Arayüz yok. Sırada Epic ve Fab (Faz 2b).
- Yerelleştirme: tr, en, zh-CN tam. Yeni dil = `locales/<kod>.json`. Rehber `docs/TRANSLATING.md`, kontrol `cargo test locale`. CI (`check.yml`) şimdilik yalnız `legacy/` dosyalarını denetler.

## Rust çekirdeği

- Kontrol: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (45 test; geri dönüşüm kutusunu deneyen 2 test `-- --ignored` ile ayrıca çalışır).
- Penceresiz deneme, yalnız okur: `unreal-hub scan engines|projects [--data-dir KLASÖR]`, `unreal-hub engine plugins KLASÖR`, `unreal-hub project size|stats|plugins|configs|git|log DOSYA.uproject`.
- Bu makinede release derlemesiyle süre (10 tekrar, dosya önbelleği sıcak): motorlar 3-7 ms (3 motor), projeler 9-17 ms (6 proje). İlk çalıştırmada 29 ms ve 70 ms.
- İlk yazmadan önce JSON dosyaları `backup-before-2.0/` klasörüne bir kez kopyalanır. `epic_token.json` düz metin token içerdiği için kopyalanmaz.
- Bozuk dosyaya yazılmaz, `store-corrupt` kodu döner; `set_aside_corrupt` dosyayı yeniden adlandırıp yolu açar.
- Gizlenen projeler iki dosyaya da yazılır. Eski gizlenenlerin `excluded.json` dosyasına geçmesi için açılışta `sync_hidden`, bulunan motorların eklentiye görünmesi için tarama sonrası `remember_engines` çağrılmalı (arayüz adımında).
- Denenmedi: gerçek `LauncherInstalled.dat` ve `.item` dosyaları (bu makinede yok), GUID ile kayıtlı kaynak derleme, Linux ve macOS.

### Proje işlemleri

| Modül | İçerik |
| --- | --- |
| `jobs` | `Job<T>`: uzun işi ayrı iş parçacığında çalıştırır; `poll`, `progress`, `cancel`. İş bırakılınca (`drop`) iptal edilir. |
| `projects` | Önbellek temizleme, kopyalama, geri dönüşüm kutusuna silme, motor değiştirme, boyut, istatistik |
| `launch` | Projeyi veya motoru argüman listesiyle açma, klasörde gösterme, günlük klasörü |
| `library` | `Store` üzerinde klasör ve proje ekleme, ad/kapak/argüman düzenleme, etiket, not, kanban |
| `git` | `status`, `history`, `init`, `commit_all`; kurulu `git` ile, konsol penceresi açmadan |
| `ini` | Satır tabanlı INI düzenleme; dokunulmayan satırlar bayt bayt aynı kalır |
| `plugins` | Motor ve proje eklentileri; `.uproject` içinde açma ve kapama. Tarama `Scanner` ile çalışır. |
| `backup` | Önbelleksiz zip; geçici adla yazılır, bitince yeniden adlandırılır |

Seçilen davranışlar:

- Değiştiren ve silen her işlem yolu `ProjectDir` ile doğrular: klasörde `.uproject` yoksa veya yol bağlantı (junction, symlink) üzerinden dışarı çıkıyorsa reddeder.
- Önbellek temizliği eski sürüm gibi yalnız `Intermediate` ve `DerivedDataCache` klasörlerini siler; `Saved` ve `Binaries` kalır.
- Silme yalnız geri dönüşüm kutusuna gider. Kutusu olmayan sürücüde hata verir ve dosyalara dokunmaz. İçinde başka proje veya motor bulunan klasör silinmez.
- Listeden kaldırmak projeyi gizler, eski sürümün aksine ad ve kapak ayarlarını silmez.
- Motor değiştirmeden önce `.uproject` yedeklenir (`<ad>.<zaman>.bak`). Eklenti açıp kapatma yedek almaz.
- Motoru bulunamayan proje argümansızsa Windows ilişkisiyle açılır; argüman varsa `engine-missing` döner.
- Git yedeği yalnız proje klasörünü commit eder, birleştirme veya rebase sürerken reddeder, genel git ayarına dokunmaz.
- `git init`, Unreal `.gitignore` ve isteğe bağlı LFS eski sürümde yoktu, eklendi. Proje dosyası (`.sln`) üretimi eski sürümde olmadığı için yok.
- Yedek ve kopya bağlantıları izlemez, atladıklarını `Copied.skipped` içinde bildirir.

Gerçek projelerde yalnız okuyan ölçüm (release): 12 GB projenin boyutu 0,13 sn, 1,8 GB projeninki 0,25 sn, istatistik 25 ms. UE 5.8'in 894 eklentisi ilk taramada 8,4 sn, dosya önbelleği sıcakken 0,13 sn; sonuçlar tarama sürerken gelir. Git geçmişi 65 ms; git durumu bir projede 0,13 sn, büyük olanda 3,6 sn (sürenin tamamı `git status`).

Arayüz adımına notlar:

- Uygulama kapanmadan önce süren işler iptal edilip `wait` ile beklenmeli; yoksa yarım geçici dosya kalabilir.
- `dialogs.deleteProjectMessage` ve `dialogs.deleteProjectConfirm` metinleri kalıcı silme diyor; işlem geri dönüşüm kutusuna taşıyor, metin düzeltilmeli.
- `git::status` ve `git::history` çağıranı bekletir; arayüz bunları `Job` içinde çağırmalı.
- Boyut önbelleği `.uproject` değişmedikçe geçerli sayılır (eski davranış); yenilemek için `measure_size`.

Denenmedi: Unreal'i gerçekten açmak, klasörü Gezgin'de göstermek, kutuya sığmayan projede Windows'un sorusu, LFS'in `init` sonrası, Windows dışı sistemler.

### Eski IPC kanallarının karşılığı

`legacy/electron/preload.ts` içindeki bütün kanallar:

| Durum | Kanallar |
| --- | --- |
| Karşılandı: liste ve ayar | `get-projects`, `get-project-scan`, `save-project`, `remove-project`, `get-engines`, `get-engine-scan`, `get-config-paths`, `remove-path`, `update-project-details`, `add-dropped-project`, `get-project-tags`, `get-favorites`, `toggle-favorite`, `get-project-notes`, `get-project-kanban`, `save-project-kanban` |
| Karşılandı: proje işlemleri | `launch-project`, `launch-engine`, `show-in-explorer`, `open-project-log`, `clean-project-cache`, `get-project-stats`, `get-project-size`, `clone-project`, `delete-project` |
| Karşılandı: git | `check-git-repo`, `get-git-history`, `get-git-status`, `git-auto-backup` |
| Karşılandı: INI ve eklenti | `read-ini-file`, `write-ini-file`, `read-raw-ini-file`, `write-raw-ini-file`, `get-project-configs`, `read-uproject-plugins`, `write-uproject-plugins`, `get-engine-plugins`, `scan-engine-plugins`, `scan-project-plugins`, `show-plugin-in-explorer` |
| Mantığı hazır, dosya seçme penceresi arayüzde | `add-engine-path`, `add-project-path`, `add-project-file`, `select-image`, `smart-backup` |
| Epic ve Fab adımı | `get-vault-assets`, `get-installed-manifests`, `epic-auth-status`, `epic-auth-login`, `epic-auth-logout`, `epic-get-library`, `epic-get-library-cached`, `epic-get-catalog-info`, `epic-get-asset-manifest`, `epic-select-vault-dir`, `epic-cancel-download`, `epic-download-asset`, `download-asset-progress` |
| Güncelleyici | `get-app-version`, `check-for-updates`, `download-update`, `quit-and-install`, `update-available`, `update-not-available`, `download-progress`, `update-downloaded`, `update-error` |
| Arayüz | `window-minimize`, `window-maximize`, `window-close`, `window-quit`, `tray-set-labels` |
| Bilerek bırakıldı | `select-project-file` (eski arayüzde kullanılmıyor); `save-project-tags` ve `save-project-notes` (bütün dosyayı ezmek yerine `set_tags` ve `set_note` tek projeyi yazar) |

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
