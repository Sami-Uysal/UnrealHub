# UnrealHub 2.0: Rust geçişi ve yeni tasarım

Durum: saf Rust ve egui seçildi (2026-12-16, öncelik hız). Faz 0 kodu hazır, yayınlanmadı. Faz 1 bitti, Seçenek 3 seçildi.

## Amaç

- Masaüstü uygulaması Electron'dan Rust'a geçer.
- Uygulama ve site, aynı görsel dili paylaşan yeni ve ayırt edilebilir bir tasarım alır.
- Motor ve proje algılama Epic Games Launcher V2 ile çalışır.

Kapsam dışı: Flow Launcher eklentisi hiç değişmez. Site Rust'a geçmez, Next.js kalır.

## Yaklaşımlar

| | Saf Rust, egui/eframe (öneri) | Saf Rust, Slint | Tauri 2 + React |
|---|---|---|---|
| Rust oranı | Tamamı | Arayüz `.slint` dilinde | Yalnız arka uç |
| Arayüz | Baştan yazılır | Baştan yazılır | React kodu taşınır, yeniden giydirilir |
| WebView | Yok | Yok | Var |
| Lisans | MIT/Apache | GPL, ücretsiz-atıflı veya ticari | MIT/Apache |
| Bedel | Metin ve yerleşim işçiliği fazla | Serbest çizim daha zor | "Tamamen Rust" olmaz |

Karar egui: istenen şey tam Rust, kablo ve git grafiği serbest çizim istiyor, lisans MIT repo ile uyumlu.

Hız hedefleri (henüz ölçülmedi, Faz 3'te her derlemede ölçülür):

- İlk kare 300 ms içinde, önbellekteki proje listesiyle birlikte çizilir. Tarama arkada sürer.
- Boşta yeniden çizim yok: egui yalnız olay geldiğinde kare üretir.
- Arayüz iş parçacığında dosya, registry veya git çağrısı yapılmaz.
- Boşta bellek 100 MB altında.

## Epic Launcher V2 algılama

Kaynaklar sırayla okunur, yol bazında tekilleştirilir, her aday `Engine/Build/Build.version` ile diskte doğrulanır:

1. `%LOCALAPPDATA%\com.epicgames.eglv2\cache\prod\engines-cache.json`: `appId.appName`, `installLocation`, `hasInstalledBuild`, `incomplete`, `needsRepair`. `installed` tek başına kullanılmaz; güncellemesi yarım kalan motorda `false` oluyor.
2. `HKCU\Software\Epic Games\Unreal Engine\Builds`: hem GUID hem `5.8` biçimli anahtarlar.
3. `HKLM\SOFTWARE\EpicGames\Unreal Engine\<sürüm>\InstalledDirectory`: bayat kayıt içerebilir, diskte doğrulama şart.
4. Eski launcher: `LauncherInstalled.dat` ve `.item` dosyaları.
5. Kullanıcının `enginePaths` klasörleri.

V2 klasör kökü `HKCU\Software\Epic Games\EpicGamesLauncher\AppDataPath` değerinden okunur, yoksa varsayılan yol.

Projeler: `projectPaths` taraması ve `EditorSettings.ini` içindeki `CreatedProjectPaths` ile `RecentlyOpenedProjectFiles`. Diskte olmayan kayıt gösterilmez.

İndirilen Fab varlıkları: `fab.jsonl` içindeki `downloads[].path`, diskte varsa.

Bu dosyalar Epic'in belgelenmemiş iç biçimidir. Her kaynak bağımsız ve hataya dayanıklı okunur; biri bozulursa diğerleri çalışır, kaynak durumu Ayarlar'da görünür. macOS'taki V2 yolları henüz doğrulanmadı.

Bulunan motor yolları `config.json` içindeki `enginePaths` alanına da yazılır; eklenti değişmeden V2 motorlarını görür. Gizlenen projeler ayrıca `excluded.json` olarak yazılır.

## Epic ve Fab: kütüphane, indirme, projeye kurma

Kaynak: Asset Manager Studio 1.2.2 (AMS, Electron) paketinin statik incelemesi, 2026-12-16. Program çalıştırılmadı, hesapla giriş denenmedi. Lisansı kapalı: yalnız akış ve uç noktalar alındı, kod kopyalanmaz.

### Bizimki neden çalışmıyor

| Konu | Bugün (`epic-auth.ts`) | Olması gereken |
|---|---|---|
| Kütüphane | Yalnız `library-service`, `ue` ad alanı | Fab kütüphanesi: `fab.com/e/accounts/<hesap>/ue/library` |
| İndirme bilgisi | Yalnız eski launcher ucu | Fab ucu: `fab.com/e/artifacts/<artifactId>/manifest` |
| Manifest | İkili biçimde hata veriyor | İkili ve JSON. Bu makinedeki 17 motor ve Epic manifestinin hepsi ikili (sürüm 16 ve 21) |
| Parça adresi | Sabit `/Builds/Access/asset/ue/ChunksV3` | Taban adres manifest adresinden, klasör manifest sürümünden (15 ve üstü `ChunksV4`) |
| JSON sayıları | Düz onluk sayı sanılıyor | Her üç hane bir bayt, düşük bayt önce |
| Doğrulama | Yok; özeti bulunmayan parça sessizce atlanıyor | Manifest, parça ve dosya için SHA-1 |
| Sürüm seçimi | Listedeki ilk sürüm | Projenin motor sürümüne uyan paket |
| Projeye kurma | Yok. Pencerede hedef seçiliyor ama kullanılmıyor, dosyalar kasada kalıyor | Aşağıdaki kurulum kuralları |
| Günlük | Masaüstüne `unrealhub-download.log` yazıyor, AMS'nin User-Agent'ını kullanıyor | Uygulama klasörüne günlük, kendi adımız |

### Akış

1. **Giriş.** Sistem tarayıcısında Epic girişi, dönen kod yapıştırılır. `oauth/token` ucundan erişim ve yenileme token'ı alınır, süre dolunca yenilenir. AMS ek olarak Fab web oturumu (çerez) kurar; bu yalnız Unreal dışı biçimler (FBX, glTF, Blender) ve sahiplik sorgusu için gerekiyor. İlk sürümde çerez oturumu yok.
2. **Kütüphane.** `GET fab.com/e/accounts/<hesap>/ue/library?count=100`, bearer token, `cursors.next` bitene kadar. Kullanılan alanlar: `assetId`, `assetNamespace`, `title`, `images`, `distributionMethod`, `projectVersions[].artifactId`, `projectVersions[].engineVersions`. Sonuç önbelleğe yazılır, en sık saatte bir yenilenir. Eski mağaza kayıtları `library-service` ile tamamlanır, `legacyItemId` ile tekilleştirilir.
3. **Ayrıntı.** `GET fab.com/i/listings/<uid>` ve `/asset-formats/unreal-engine`. Girişsiz 200 döndü. Yalnız varlık açılınca çekilir.
4. **Manifest adresi.** `POST fab.com/e/artifacts/<artifactId>/manifest`, form alanları `item_id`, `namespace`, `platform`. Yanıttaki `downloadInfo[0]` içinde `manifestHash` ve `distributionPoints[].manifestUrl` var. Adresler sırayla denenir, SHA-1 tutmayan atlanır.
5. **Manifest.** Başlık 41 bayt, sihirli sayı `0x44BEC00C`; gövde gerekiyorsa zlib ile açılır, SHA-1 denetlenir. Sonra sırayla bilgi, parça listesi, dosya listesi ve özel alanlar okunur. Bu başlık düzeni yerel 17 manifestte doğrulandı.
6. **Parçalar.** `<taban>/<ChunksVn>/<grup>/<özet>_<guid>.chunk`. Her parça bir kez indirilir, başlığı (`0xB1FE3AA2`) ve SHA-1'i denetlenir, zlib ile açılır. 16 eşzamanlı istek, bekleyerek yeniden deneme, duraklatma ve iptal. Aynı dosya daha önce tam indiyse atlanır.
7. **Kasa.** `<kasa>/<artifactId>/data/...`, yanında `manifest`. Epic'in `VaultCache` düzeniyle aynı, mevcut indirmeler de görünür. İndirme sürerken `asset.downloading` işareti durur; bitmemiş klasör kurulmaz. Başlamadan önce paket boyunun iki katı boş alan aranır.

### Projeye kurma kuralları

| `distributionMethod` | Kaynak | Hedef |
|---|---|---|
| `ASSET_PACK` | `data/Content/` | `<Proje>/Content/` |
| `CODE_PLUGIN` | `data/Engine/Plugins/` | `<Proje>/Plugins/`, istenirse `<Motor>/Engine/Plugins/` |
| `COMPLETE_PROJECT` | `data/` | Yeni proje klasörü, `.uproject` yeni ada çevrilir. Var olan projeye kurulmaz |
| `ENGINE` | | Kapsam dışı, motor kurulumu Epic Launcher'da kalır |

AMS'den bilerek ayrıldığımız yerler:

- AMS uyan sürüm yoksa haber vermeden en yenisini kurar. Biz sorarız. GUID'li `EngineAssociation` önce gerçek sürüme çevrilir.
- AMS her çakışan dosyada ayrı soru açar. Biz kopyalamadan önce tek listede gösteririz: üzerine yaz, atla, vazgeç. Üzerine yazılan dosyalar yedeklenir, yarıda kalan kurulum geri alınır.
- AMS paketi `Content` dışında özel bir alt klasöre koyabiliyor. Unreal varlık yolları `/Game/...` üzerinden çözüldüğü için bunu sunmayız.
- AMS token ve çerezleri kendi veritabanına düz JSON yazıyor. Biz token'ı DPAPI ile saklarız.
- Manifestteki dosya adı güvenilmez girdidir: mutlak yol, `..` ve hedef dışına çıkan adlar reddedilir.

Eklenti projenin motoruna uymuyorsa AMS `RunUAT BuildPlugin` ile derliyor. Bu ilk sürümde yok, istenirse sonra eklenir.

AMS'deki diğer kaynaklar: Leartes Cosmos kütüphanesi, Quixel listesi, Fab'daki ücretsiz ürün takibi, Humble Bundle karşılaştırması, klasörden elle eklenen eklentiler. Bunlardan yalnız ücretsiz ürün takibi ikinci sürüm için aday; kalanlar kapsam dışı.

### Ne kadarı doğrulandı

- Girişsiz denemede Fab kütüphanesi, Fab manifesti, `library-service`, katalog ve launcher uçları 401 döndü: adresler yaşıyor ve giriş istiyor. İçerikleri görülmedi.
- Yanıt alanları AMS kodundan okundu, gerçek yanıtla karşılaştırılmadı.
- AMS parça isteklerine manifest adresindeki imzayı eklemiyor. Rust kodu da önce imzasız ister, 401 veya 403 gelirse bir kez imzayla dener. Hangisinin gerektiği ilk gerçek indirmede anlaşılacak.
- 2026-12-17: Rust çekirdeği yazıldı (`src/epic/`). Okuyucu bu makinedeki 17 gerçek manifesti açtı; `ManifestCache` içindeki dosya adlarının ham dosyanın SHA-1'i olduğu görüldü. Giriş, kütüphane, manifest ve parça yanıtları yalnız sahte sunucuyla denendi. Girişli deneme adımları: `docs/EPIC-TEST.md`.
- İndirme sunucuları izin listesi varsayımdır: `epicgames.com`, `fab.com`, `epicgamescdn.com`, `unrealengine.com` ve alt alanları, ayrıca `epicgames-download1.akamaized.net` ile `egdownload.fastly-edge.com`. Listede olmayan sunucu `HostRefused` hatasında adıyla görünür.
- AMS'nin eski mağaza indirme yolu koda göre boş bilgiyle ilerliyor, muhtemelen çalışmıyor. Bu yüzden ana yol Fab olacak.

## Mimari

Tek crate, repo kökünde (`Cargo.toml`, `src/`, `locales/`). Eski Electron uygulaması `legacy/` içinde, dondurulmuş davranış referansı. Modüller: `detect`, `projects`, `store`, `git`, `epic`, `plugins`, `ini`, `backup`, `update`, `ui`.

- Veri: `%APPDATA%\unreal-hub\` ve mevcut JSON biçimi aynen kalır. İlk açılışta yedek, yazma geçici dosya + yeniden adlandırma ile.
- Git: bugünkü gibi kurulu `git` çağrılır.
- Epic girişi: sistem tarayıcısı + kod yapıştırma. Token Windows DPAPI ile saklanır; eski düz metin dosya taşınıp silinir.
- Güncelleme: GitHub Releases, SHA-256 denetimi; imza henüz yok (`docs/RELEASE.md`, "İmza"). 1.6.1 kullanıcıları için sürüme `latest.yml` ve sessiz kurulumu destekleyen NSIS paketi eklenir; eski uygulama 2.0'ı normal güncelleme olarak alır. Bu geçiş yayından önce gerçek 1.6.1 kurulumunda denenir.
- Diller: tr, en, zh-CN. `legacy/src/locales/*.json` dosyaları kökteki `locales/` klasörüne alınır ve derlemede gömülür; dosya adı dil kodu, `language` alanı görünen addır, eksik anahtar İngilizce gösterilir. Çekirdek hata metni değil hata kodu döndürür. Inter'de olmayan harfler için sistem yazı tipi yüklenir (Çince için Microsoft YaHei). Sağdan sola yazılan diller egui'de desteklenmediği için kapsam dışı.
- Korunan davranışlar: tepsi, tek örnek, artımlı tarama ve PR #1 ile gelen sürüm grupları.

## Tasarım yönü

Bugünkü görünüm: lacivert-siyah zemin, mavi vurgu, yuvarlak kartlar. Sitede ek olarak bulanık renk lekeleri, gradyan başlık ve aynı boy özellik kartları var. Benzerlik buradan geliyor.

**Güncel karar (2026-12-16):** uygulama bugünkü tasarıma benzer kalır, daha düzenli ve gelişmiş olur. Korunanlar: lacivert zemin, sol menü, U rozeti, mavi vurgu, görselli kartlar, Inter. **Seçenek 3, Kartlar ve ayrıntı paneli** seçildi: üç sütun kart, sağda seçili projenin motoru, görevleri, notu ve bakım işlemleri. Pencere daralınca panel gizlenir ve karta tıklayınca üstte açılır.

`design/unrealhub.figcraft` içinde bu dilde çizilen ekranlar: Projeler, Motorlar, Mağaza, Ayarlar, Git geçmişi, Yapılandırma, Görev panosu. Renk ve ölçüler `UnrealHub` değişken koleksiyonunda; `variable.export` ile Rust temasına aktarılır. Metin kutuları çeviriye göre genişler; sabit genişlik kullanılmaz.

Seçenek 1 ve 2 ile aşağıdaki A, B ve C konseptleri bu kararla elendi; kayıt için duruyor.

- **A. Bağlantı masası (öneri).** Solda motorlar, sağda projeler, aralarında kablolar. Zemin orta gri; renk süs değil, motor sürümünün kimliği. Projenin kablosunu başka motora sürüklemek sürümü değiştirir (onay ve `.uproject` yedeği ile). Kalabalık listede yalnız seçili motorun kabloları çizilir.
- **B. Kontak baskı.** Proje ekran görüntüleri boşluksuz film şeridi gibi; arayüz geri çekilir. Görüntüsü olmayan projede zayıf kalır.
- **C. Yapım çizelgesi.** Açık zeminli, yoğun satırlar; son açılış, boyut ve git durumu tek bakışta. En hızlı okunan, en az akılda kalan.

```
Motorlar            Projeler                               Ara
+--------------+
| 5.8.4      o-+-----------o Harbor          main    12 GB  Aç
+--------------+
| 5.7.4      o-+-----------o Tideline        main    21 GB  Aç
+--------------+      +----o Nightbus        lighting 8 GB  Aç
| 5.6.1      o-+------+----o Orchard         main     4 GB  Aç
+--------------+
```

Konseptler FigCraft'ta çizilir, biri seçilmeden arayüz kodu yazılmaz. Erişilebilirlik: kablo bilgisi metinle de verilir, tüm işlemler klavyeyle yapılır, hareket azaltma ayarına uyulur.

### Site

- İlk ekran, uygulamanın çalışan küçük bir kopyası: ziyaretçi bir projeyi motora bağlar ve açar.
- Yedi ayrı animasyonlu kart yerine gerçek ekranlarla anlatılan üç iş: bul, aç, bakımını yap.
- "15 saniye / 1 saniyeden az" ve "Kazanan" karşılaştırması kalkar; Launcher V2 ile dayanağı kalmadı. Yerine 2.0'da ölçülen değerler gelir.
- Flow Launcher sayfasının adresi ve içeriği korunur, yalnız görünümü yenilenir.

## Fazlar

| Faz | İş | Bitti sayılması için |
|---|---|---|
| 0 | Electron 1.6.2 düzeltmesi: `publish.owner`, sürüm, V2 motor kaynakları, README dili | Taze ayarla bu makinede 3 motor bulunur |
| 1 | FigCraft'ta 3 konsept, seçim, tüm ekranlar ve değişkenler | Tasarım onayı |
| 2 | Rust çekirdeği: algılama, veri, projeler, git, ini, yedek | Kaydedilmiş örnek dosyalarla testler geçer; eski veri kayıpsız okunur |
| 2b | Epic ve Fab çekirdeği: giriş, kütüphane, manifest, indirme, projeye kurma. Önce küçük bir ücretsiz Fab paketiyle uçtan uca deneme (girişi kullanıcı yapar) | İkili manifest okuyucu yerel örneklerle test edilir; bir varlık paketi ve bir eklenti boş projeye kurulur, Unreal'da açılır; iptal ve yeniden başlatma bozuk dosya bırakmaz |
| 3 | Rust arayüzü: Projeler, Motorlar, Ayarlar, sonra Kanban, Git, INI, Pazar | Aşağıdaki liste tamamlanır |
| 4 | Kurulum, güncelleme, CI; 1.6.1'den geçiş denemesi; Electron kodunun silinmesi | 2.0.0-beta kurulur ve güncellenir |
| 5 | Site | Yeni ekranlarla yayında |

Faz 4 durumu (2026-12-17): paket, güncelleyici, CI ve belgeler hazır. Kalan: gerçek 1.6.1 kurulumundan geçiş, beta yayını ve beta üzerinden güncelleme (`docs/RELEASE.md`); kararlı sürümden sonra `legacy/` silinir.

Windows ilk yayın şartıdır. Linux ve macOS için 2.0 paketi hazırlanmaz: kod bu sistemlerde hiç derlenmedi. Önceki karar bu paketlerin CI'da korunmasıydı; 1.6.1 bu sistemlerdeki son sürüm olarak kalır.

## Eşdeğerlik listesi

Proje tarama, elle ekleme ve sürükle-bırak; açma ve açılış profilleri; arama, sıralama, sürüm grupları, etiket, favori; notlar, kanban, istatistik, boyut; kopyalama, önbellek temizleme, akıllı yedek, git yedeği; listeden kaldırma ve çöp kutusuna silme; git geçmişi; INI ve eklenti düzenleme; Epic kütüphanesi ve indirme; tepsi, güncelleme, üç dil.

## Riskler

- Epic V2 iç dosyalarının biçimi değişebilir: kaynaklar bağımsız, son çare klasör taraması.
- Epic ve Fab uçları resmi değil, launcher'ın istemci kimliğini kullanıyor; Epic değiştirebilir veya kapatabilir. Girişli yanıtlar henüz görülmedi, Faz 2b bununla başlar. Uçlar kapanırsa mağaza sayfası yalnız yerel indirmeleri gösterir, uygulamanın kalanı etkilenmez.
- Otomatik geçiş çalışmazsa 1.6.1 kullanıcıları elle kurar; bu yüzden Faz 4'te denenmeden yayın yapılmaz.
