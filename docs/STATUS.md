# Durum

Son güncelleme: 2026-12-17

## Şu an

- Karar: masaüstü uygulaması saf Rust, egui ile yazılacak. Plan: `docs/plans/2026-12-16-rust-redesign.md`.
- Çalışma dalı `rust-2.0` (yerel, gönderilmedi). Electron uygulaması `legacy/` içine taşındı ve donduruldu; Rust uygulaması kökte (`Cargo.toml`, `src/`, `locales/`). "Faz 0" ve "Bilinen sorunlar" bölümleri Electron sürümünü anlatır, oradaki yollar `legacy/` altındadır.
- Faz 4 hazırlandı: kurulum programı, taşınabilir exe, uygulama içi güncelleme, CI, belgeler. Hiçbir şey yayınlanmadı. Sıradaki adım kullanıcıda: `docs/RELEASE.md` (elle deneme, beta, kararlı sürüm) ve `docs/EPIC-TEST.md`.
- Faz 0 (Electron 1.6.2) kodu `rust-2.0` dalında commit edildi; yayın yapılmadı. `tsc`, tarama/sürüm/tepsi betikleri ve `vite build` geçiyor. Uygulama açılarak denenmedi, kurulum paketi üretilmedi.
- Faz 1: Seçenek 3 (kartlar ve ayrıntı paneli) seçildi, yedi ekran çizildi.
- Faz 2, birinci bölüm bitti: kökte `unreal-hub` 2.0.0-alpha.1 crate'i; `store` (veri dosyaları), `detect` (motor ve proje algılama), `i18n`.
- Faz 2, ikinci bölüm bitti: proje işlemleri, git, INI, eklentiler, not ve kanban, yedek. Arayüz yok.
- Faz 2b çekirdeği yazıldı: Epic girişi, Fab kütüphanesi, manifest, indirme, projeye kurma. Yalnız sahte sunucuyla denendi; girişli deneme kullanıcıda, adımlar `docs/EPIC-TEST.md` içinde.
- Faz 3 yazıldı: pencere, Projeler, Motorlar, Ayarlar, tepsi, görev panosu, git geçmişi, yapılandırma (INI ve eklentiler), mağaza. Mağaza yalnız sahte sunucuyla denendi.
- Yerelleştirme: tr, en, zh-CN tam. Yeni dil = `locales/<kod>.json`. Rehber `docs/TRANSLATING.md`, kontrol `cargo test locale`. Dil dosyalarında eski uygulamadan kalan ve kullanılmayan yaklaşık 50 anahtar duruyor.

## Rust çekirdeği

- Kontrol: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (110 test). `-- --ignored` ile ayrıca çalışan 11 test: giriş penceresini açan `reads_the_result_page_of_epic`, GitHub'a girişsiz bağlanan `public_releases_answer`, ekranları PNG'ye çizen beş `render_screens...`, geri dönüşüm kutusunu deneyen ikisi, bu makinedeki manifestleri okuyan `reads_local_manifests`, girişsiz Epic ve Fab adreslerine bağlanan `public_addresses_answer`.
- Penceresiz deneme, yalnız okur: `unreal-hub scan engines|projects [--data-dir KLASÖR]`, `unreal-hub engine plugins KLASÖR`, `unreal-hub project size|stats|plugins|configs|git|log DOSYA.uproject`.
- Bu makinede release derlemesiyle süre (10 tekrar, dosya önbelleği sıcak): motorlar 3-7 ms (3 motor), projeler 9-17 ms (6 proje). İlk çalıştırmada 29 ms ve 70 ms.
- İlk yazmadan önce JSON dosyaları `backup-before-2.0/` klasörüne bir kez kopyalanır. `epic_token.json` düz metin token içerdiği için kopyalanmaz.
- Bozuk dosyaya yazılmaz, `store-corrupt` kodu döner. Arayüz hata bildiriminde "Dosyayı kenara al" düğmesini gösterir; dosya aynı klasörde başka adla saklanır, yeni adı bildirimde yazar.
- Gizlenen projeler iki dosyaya da yazılır. Eski gizlenenlerin `excluded.json` dosyasına geçmesi için arayüz açılışta `sync_hidden`, bulunan motorların eklentiye görünmesi için tarama sonrası `remember_engines` çağırır.
- Denenmedi: gerçek `LauncherInstalled.dat` ve `.item` dosyaları (bu makinede yok), GUID ile kayıtlı kaynak derleme, Linux ve macOS.

### Arayüz

`unreal-hub [--data-dir KLASÖR]` argümansız çalışınca pencereyi açar. Kod `src/ui/` içinde:

| Dosya | İçerik |
| --- | --- |
| `mod.rs` | `App`, sol menü, sağ panel, kısayollar, süren işler ve bildirimler, pencere düğmeleri |
| `projects.rs`, `detail.rs`, `dialogs.rs` | Proje listesi ve süzgeçler; ayrıntı paneli ve sağ tık menüsü; onay ve düzenleme kutuları |
| `engines.rs`, `settings.rs` | Motorlar, Ayarlar |
| `board.rs`, `history.rs`, `config.rs` | Projeye bağlı ekranlar: görev panosu, git geçmişi ve depo oluşturma, INI ve eklentiler |
| `market.rs` | Mağaza: giriş, kütüphane, vault, indirme kuyruğu, kurulum kutusu |
| `state.rs`, `thumbs.rs` | Dosya okuma ve yazma iş parçacığı, tarama önbelleği, ayarlar; kapakları arka planda açan sınırlı önbellek |
| `desktop.rs` | Pencereyi açma, dosya seçme, tek kopya, tepsi |
| `theme.rs`, `widgets.rs`, `format.rs` | Renk ve yazı tipleri, ortak öğeler, tarih ve boyut yazımı |
| `tests.rs` | `egui_kittest` testleri ve `render_screens...`; mağaza testi `tests/mock/mod.rs` içindeki sahte sunucuyu kullanır |

- Yeni ekran: `Screen` içine seçenek, `Screen::MENU` içine satır, `show` ve `count` içine kol, yeni dosya. Projeye bağlı işlem: `detail::MENU` içine satır.
- PNG çizimi, pencere açmadan: `cargo test --lib -- --ignored render_screens`. Klasör `UNREAL_HUB_SCREENS` ile değişir, varsayılan `docs/screens`. Bütün durumlar yaklaşık 240 dosyadır; repoda yalnız başlıcaları durur.
- Mağazadan çıkınca kütüphane listesi ve kapak dokuları bırakılır, süren indirme devam eder. Kapaklar veri klasöründeki `store-images/` içinde saklanır, oturum kapatılınca silinir.
- Yapılandırma dosyaları yalnız "Kaydet" ile yazılır. Başka program dosyayı değiştirdiyse yazılmaz, yeniden yükleme önerilir.
- Yazı tipi dokusu 4096 piksel genişlikle sınırlıdır (`ATLAS_WIDTH`); sınırsız halde ekran kartının izin verdiği 16384 piksel kullanılıyor ve bellek 100 MB'ı geçiyordu.
- Veri klasörüne eklenen dosyalar: `scan-cache.json` (son tarama), `ui-settings.json` (görünüm, sıralama, sağ tık menüsü), `ui-window.ron` (pencere yeri), `store-images/`. Eski uygulama ve eklenti bunları okumaz.
- Simgeler Phosphor (MIT), yazı tipi Inter (OFL, lisansı `assets/` içinde). Çince için sistem yazı tipi kullanılır.
- Pencere kapatılınca uygulama tepside kalır. Tepsiden çıkış süren işleri iptal eder ve bitmelerini bekler.

Release ölçümü (2026-12-17, gizli masaüstü, 300 uydurma proje): önbellekle 10 açılışta ilk kare 219-266 ms, bir önceki derlemede önbelleksiz 245 ms; exe 16,75 MB. Bellek açılışta 84 MB (özel 72 MB); Motorlar, Projeler ve girişsiz Mağaza gezildikten sonra 98 MB (özel 92 MB), yeniden gezince artmıyor. Boşta 20 saniyede işlemci 0-31 ms; bu, birkaç iş parçacığında tek zamanlayıcı adımıdır (15,6 ms), sürekli çizim yoktur. Hedefler 300 ms, boşta çizim yok, 100 MB. Dolu kütüphaneyle bellek ölçülmedi. İlk kare süresi, süreç başlangıcından ilk karenin hazırlanmasına kadardır. Ölçüm için `UNREAL_HUB_TIMING=<dosya>`.

Paketlenmiş 2.0.0-beta.1 (2026-12-17): kurulum programı 5,9 MB (5.931.628 bayt), taşınabilir exe 17,9 MB (17.930.240 bayt). Gizli masaüstünde gerçek projelerle bellek 91-102 MB. Bir ilk açılışta 173 MB görüldü, boş veri klasörüyle yinelenen ölçümde tekrarlanmadı; nedeni bilinmiyor.

Gerçek pencerede doğrulananlar: erişilebilirlik ağacı, tepsiye kapanma, ikinci açılışın ilk pencereyi göstermesi, tepsiden çıkış, pencere yerinin yazılması, Mağaza'nın girişsiz açılması.

Yalnız test ve PNG ile doğrulananlar: görev panosu, git geçmişi, yapılandırma, mağazanın girişli hali, indirme, kurulum, bozuk dosyayı kenara alma.

Denenmedi: pencerenin ekrandaki görüntüsü (gizli masaüstü OpenGL içeriğini yakalayamıyor; görünüş yalnız PNG ile denetlendi), tepsi simgesinin görünüşü, dosya seçme pencereleri, sürükleyip bırakma, kenardan boyutlandırma, ekran okuyucu, Windows dışı sistemler.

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

Arayüz kodu için notlar:

- `git::status` ve `git::history` çağıranı bekletir; arayüz bunları `Job` içinde çağırmalı.
- Boyut önbelleği `.uproject` değişmedikçe geçerli sayılır (eski davranış); yenilemek için `measure_size`.

Denenmedi: Unreal'i gerçekten açmak, klasörü Gezgin'de göstermek, kutuya sığmayan projede Windows'un sorusu, LFS'in `init` sonrası, Windows dışı sistemler.

### Epic ve Fab

Modül `src/epic/`, giriş noktası `Epic::new(Arc<Store>, Endpoints::default())`. Komutlar: `unreal-hub epic login-url|login|status|logout|library|vault|download|install`. Ağ ve dosya işleri çağıranı bekletir; arayüz `Job` içinde çağırmalı.

Seçilen davranışlar:

- Token `epic_token.dat` içinde DPAPI ile saklanır. Eski `epic_token.json` ancak şifreli kopya geri okunup aynı çıkınca silinir. Windows dışında token yalnız bellekte kalır (`TokenStorage::MemoryOnly`).
- Hata, günlük ve `Debug` çıktısında token ve tam adres yoktur; yalnız sunucu adı, işlem adı, HTTP durumu ve Epic hata kodu görünür.
- Kütüphane `fab-library.json` içinde, bir saat geçerli. Eski mağaza kaynağı hata verirse Fab sonucu yine gelir, hata `Library.errors` içinde döner.
- Varsayılan kasa Epic'in `VaultCache` klasörüdür; `set_vault_dir` ile değişir.
- Duraklatma ayrı bir işlem değil: iş iptal edilir, `download` yeniden çağrılınca kaldığı parçadan sürer. Vazgeçmek için iptalden sonra `discard_download`.
- Adres imzasının süresi indirme ortasında dolarsa hata döner; yeniden `download` yeni adres alıp sürdürür.
- Uyan motor sürümü yoksa `VersionChoice::NoMatch` döner, uygulama kendiliğinden başka sürüm seçmez.
- Kurulum önce `<Proje>/Saved/UnrealHub/install-<zaman>` içine hazırlanır, sonra yeniden adlandırılır. Yarıda kalan kurulum sonraki `plan_install` veya `install` sırasında geri alınır. Üzerine yazılan dosyalar aynı klasörde `backup` altında kalır, kendiliğinden silinmez.
- `Content`, `Plugins` veya `Saved` klasörü bağlantı (junction, symlink) ise kurulum reddedilir.
- TLS: `ureq` + `rustls`, `aws-lc-rs` sağlayıcısı. `ring` sağlayıcısı rustls 0.23.48 ile kullanımdan kaldırıldı.

Gerçek sunucuda görülenler: girişsiz `listings` ve `asset-formats` yanıtları, oturum uçlarının hata biçimi. İlk gerçek giriş denemesi (2026-12-17) okunamadı: Epic yenileme süresini `refresh_expires` alanında veriyor, kod `refresh_expires_in` bekliyordu. Düzeltildi; Electron'un `refresh_expires_at: null` yazdığı eski token dosyası da okunuyor. Düzeltilmiş sürümle giriş henüz denenmedi. Windows'ta giriş artık ayrı süreçteki bir WebView2 penceresinde yapılıyor (`src/epic/window.rs`, gizli oturum); tarayıcı ve kod yapıştırma yedek yol olarak duruyor. Gizli masaüstünde Epic'in gerçek giriş sayfası açıldı ve girişsiz sonuç sayfası okundu. Gerçek dosyada görülenler: 17 ikili manifest (sürüm 16 ve 21).

Denenmedi: gerçek giriş ve token yenileme, Fab kütüphanesinin ve manifest ucunun gerçek yanıtı, gerçek parça indirme, indirme sunucularının izin listesine uyması, eski mağaza yolu, kurulan paketin Unreal'da açılması, Windows dışı sistemler (orada boş alan denetimi de yok).

### Paket, güncelleme ve CI

- `packaging/build.ps1`: release derlemesi, üçüncü taraf lisansları, NSIS paketi, taşınabilir exe, `SHA256SUMS.txt`, `latest.yml`; hepsi `target/dist` içinde. NSIS 3.13 `target/tools` içine iner, özeti denetlenir. `-SkipBuild` derlemeyi atlar.
- `-Test`, `target/test-installer` içine deneme paketi üretir. Bu paket kayıt defteri, kısayol ve uygulama açma yerine `UNREALHUB_TEST` klasörüne yazar; değişken yoksa 3 koduyla çıkar. `target/dist` klasörünü boşalttığı için ardından normal paketi yeniden üretmek gerekir.
- `.cargo/config.toml` C çalışma kitaplığını exe içine bağlar. Yoksa uygulama `VCRUNTIME140.dll` ister ve temiz Windows'ta açılmaz; `build.ps1` bunu denetler.
- Kurulum, 1.6.x ile aynı kayıt kimliğini kullanır, eski klasörü ve masaüstü kısayolu tercihini korur, eski kaldırıcıyı çalıştırır. Eski sürümde Windows açılışında çalışma kaydı yoktu, temizlenecek bir şey yok. Taşınabilir 1.6.x kopyalarına dokunulmaz.
- `src/update.rs`: GitHub sürüm listesi, sayısal sürüm karşılaştırması, boyut ve SHA-256 denetimi, yalnız GitHub sunucuları. Beta çalışmıyorsa ön sürümler görünmez. Ekranı `src/ui/updates.rs`.
- Açılışta günde bir kez aranır; hata olursa sessiz kalır ve sonraki açılışta yeniden denenir. Yanında `Uninstall UnrealHub.exe` olmayan exe taşınabilir sayılır ve yalnız indirme sayfasını açar. Kurulum, süren işler iptal edilip bittikten sonra başlar.
- Denenenler (deneme paketi, geçici klasör): temiz kurulum, kaldırma, sahte 1.6.1 üzerine yükseltme, klasör değiştirme, yeniden kurma, kilitli exe. `latest.yml`, `electron-updater` 6.8.3'ün kendi okuyucusuyla doğrulandı. Denenmeyenler: gerçek kurulum, gerçek 1.6.1'den geçiş, uygulamanın kendini güncellemesi, GitHub'da iş akışları (yalnız `actionlint`).
- İmza yok: özet yalnız bozuk indirmeye karşı korur. Seçenekler `docs/RELEASE.md` içinde.
- `check.yml`: Windows'ta fmt, clippy, test (dil dosyaları testlerin içinde). `release.yml`: `v2*` etiketi veya elle; taslak sürüm oluşturur. Electron artık yayınlanmaz ve denetlenmez.
- `deny.toml`: `cargo deny check` için lisans ve güvenlik kuralları; CI'da çalışmaz. 2026-12-17'de açık bulunmadı. `chrono` bakımsız ilan edildi (RUSTSEC-2026-0543), bilinen açığı yok; `jiff` kitaplığına geçilmeli.

### Eski IPC kanallarının karşılığı

`legacy/electron/preload.ts` içindeki bütün kanallar:

| Durum | Kanallar |
| --- | --- |
| Karşılandı: liste ve ayar | `get-projects`, `get-project-scan`, `save-project`, `remove-project`, `get-engines`, `get-engine-scan`, `get-config-paths`, `remove-path`, `update-project-details`, `add-dropped-project`, `get-project-tags`, `get-favorites`, `toggle-favorite`, `get-project-notes`, `get-project-kanban`, `save-project-kanban` |
| Karşılandı: proje işlemleri | `launch-project`, `launch-engine`, `show-in-explorer`, `open-project-log`, `clean-project-cache`, `get-project-stats`, `get-project-size`, `clone-project`, `delete-project` |
| Karşılandı: git | `check-git-repo`, `get-git-history`, `get-git-status`, `git-auto-backup` |
| Karşılandı: INI ve eklenti | `read-ini-file`, `write-ini-file`, `read-raw-ini-file`, `write-raw-ini-file`, `get-project-configs`, `read-uproject-plugins`, `write-uproject-plugins`, `get-engine-plugins`, `scan-engine-plugins`, `scan-project-plugins`, `show-plugin-in-explorer` |
| Mantığı hazır, dosya seçme penceresi arayüzde | `add-engine-path`, `add-project-path`, `add-project-file`, `select-image`, `smart-backup` |
| Karşılandı: Epic ve Fab (klasör seçme penceresi arayüzde) | `get-vault-assets`, `get-installed-manifests`, `epic-auth-status`, `epic-auth-login`, `epic-auth-logout`, `epic-get-library`, `epic-get-library-cached`, `epic-get-catalog-info`, `epic-get-asset-manifest`, `epic-select-vault-dir`, `epic-cancel-download`, `epic-download-asset`, `download-asset-progress` |
| Karşılandı: güncelleyici | `get-app-version`, `check-for-updates`, `download-update`, `quit-and-install`, `update-available`, `update-not-available`, `download-progress`, `update-downloaded`, `update-error` |
| Arayüz | `window-minimize`, `window-maximize`, `window-close`, `window-quit`, `tray-set-labels` |
| Bilerek bırakıldı | `select-project-file` (eski arayüzde kullanılmıyor); `save-project-tags` ve `save-project-notes` (bütün dosyayı ezmek yerine `set_tags` ve `set_note` tek projeyi yazar) |

### Yeni uygulamada henüz olmayan eski özellikler

`legacy/electron/preload.ts` ve eski ekranlarla karşılaştırma (2026-12-17):

| Eski özellik | Durum |
| --- | --- |
| Sıkışık görünüm ve arka plan efekti (geçişli, düz, cam) | Yok; tasarımda tek zemin var |
| Mağazada "en yeni" sıralaması ve çıkış tarihi | Yok; Fab kütüphane yanıtı tarih vermiyor |
| Mağaza ayrıntısında teknik sekme (App Name, Catalog Item ID, Namespace) | Yok |
| Mağaza ayrıntısında görsel sekmesi | Yok; eski sürüm de yalnız kapağı gösteriyordu |
| Vault için liste görünümü, kartta yapı sürümü | Yok; kart görünümü ve diskteki boyut var |
| Git geçmişinde "3 saat önce" biçiminde tarih | Yerine "Bugün 16:47", "Dün" ve tarih yazılıyor |
| INI düzenleyicide var olan bölüm ve anahtarın adını yerinde değiştirme | Yalnız ham metin görünümünde |

Eski ekranların geri kalan işlemlerinin karşılığı var. Yeni gelenler: depo oluşturma, değişen dosyalar listesi, dala göre süzme, motor değiştirme, gizlenen projeyi geri getirme, indirmeyi duraklatma ve sıraya koyma, kurulumda çakışma sorusu ve yedek, bozuk veri dosyasını kenara alma.

## Faz 0 ile düzelenler

- `publish.owner` iki dosyada da `Sami-Uysal`; sürüm `1.6.2`; `v*` etiketi yine yayın başlatıyor.
- `electron/services/launcher.ts`: motorlar V2 `engines-cache.json`, HKCU ve HKLM kayıtları ve `LauncherInstalled.dat` üzerinden de bulunuyor. Ayarsız denemede bu makinedeki 3 motor bulundu.
- `launch-project` argümanla açarken doğru sürümün motorunu seçiyor.
- Pazar sayfası `fab.jsonl` içindeki, diskte duran indirmeleri listeliyor. Bu makinede diskte indirme olmadığından gerçek veriyle görülmedi.
- `README.md` yeniden Türkçe.

## Bilinen sorunlar

1. Epic token'ı `epic_token.json` içinde düz metin duruyor. Rust sürümü ilk açılışta DPAPI ile şifreli dosyaya taşır.
2. Eklenti `excluded.json` okuyor, uygulama `excluded-projects.json` yazıyor; gizlenen projeler eklentide görünüyor.
3. Eklenti motorları `config.json` `enginePaths` alanından okuyor; V2'den bulunanlar oraya yazılmıyor.
4. Projeler yalnız eklenen klasörlerde aranıyor; `EditorSettings.ini` son açılanları Rust sürümünde okunacak.
5. Site kapalı: alan adının kaydı dolmuş.
6. Electron sürümünde mağazadan indirme eksik: Fab kütüphanesi çekilmiyor, ikili manifest okunmuyor, indirilen paket projeye kurulmuyor. Rust çekirdeğinde yazıldı, girişli deneme bekliyor (`docs/EPIC-TEST.md`).
7. `epic-auth.ts` indirme günlüğünü masaüstüne yazıyor ve Asset Manager Studio'nun User-Agent'ını kullanıyor. Rust sürümü kendi adını kullanır, masaüstüne yazmaz.

## Design file

`design/unrealhub.figcraft`: seçilen tasarım "Seçenek 3" (Projeler) ve "Ekran - ..." kareleri. Değişkenler `UnrealHub` koleksiyonunda; katmanlara henüz bağlı değil. Elenen Seçenek 1, 2 ve Concept A, B, C aynı sayfada. Yazı tipi Inter.
