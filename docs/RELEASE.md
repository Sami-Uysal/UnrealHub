# 2.0 sürümünü yayınlama

Sıra: elle deneme, beta, beta üzerinden güncelleme denemesi, kararlı sürüm. Buradaki adımların hiçbiri henüz yapılmadı.

## Kim, nasıl güncellenir

| Kurulu sürüm | 2.0'ı görür mü |
| --- | --- |
| 1.6.0 ve 1.6.1, Windows | Evet. Yayınlanmış 1.6.1 paketinin içindeki `app-update.yml` doğru depoyu gösteriyor (`Sami-Uysal/UnrealHub`). "En son" sayılan kararlı sürümün `latest.yml` dosyasını okur; beta ve taslakları görmez. |
| 1.6.x-zh (GoldenDragons) | Hayır. Güncellemeyi GoldenDragons deposunda arar. Elle kurulur. |
| 1.5.2 ve öncesi | Doğrulanmadı. O sürümlerde `latest.yml` yok, elle kurulum beklenir. |
| 1.6.1, Linux ve macOS | 2.0 paketi yok. Güncelleme denetimi hata verir, uygulama 1.6.1'de çalışmaya devam eder. |
| 2.0 beta | Yeni betaları ve kararlı sürümü uygulamanın içinden alır. |

Eski sürümler yeni kurulum programını `--updated /S --force-run` ile sessizce çalıştırır. Kurulum, eski programı kaldırır, aynı klasöre kurar ve uygulamayı açar. `%APPDATA%\unreal-hub\` klasörüne dokunmaz.

Görev çubuğuna sabitlenmiş eski simge çalışmazsa kaldırılıp yeniden sabitlenir.

## 1. Paketi bilgisayarda üret

PowerShell 7 gerekir. NSIS ilk çalıştırmada `target/tools` içine indirilir ve özeti denetlenir; bilgisayara bir şey kurulmaz.

```powershell
cd D:\Projects\React\UnrealHub
```

```powershell
pwsh packaging/build.ps1
```

Dosyalar `target/dist` içindedir: kurulum programı, taşınabilir exe, `SHA256SUMS.txt`, `latest.yml`, `THIRD-PARTY-LICENSES.txt`.

## 2. Yayından önce elle dene

Kurulum testleri yalnız kayıt defterine yazmayan bir deneme paketiyle ve sahte bir 1.6.1 kaldırıcısıyla yapıldı. Aşağıdakiler gerçek kurulum ister. Sanal makinede ya da yedeği alınmış bir bilgisayarda yap; önce `%APPDATA%\unreal-hub` klasörünü kopyala.

**Temiz Windows (Visual Studio kurulu olmayan)**

1. Taşınabilir exe'yi çalıştır. Pencere eksik DLL hatası olmadan açılmalı.
2. Kurulum programını çift tıkla. Yönetici izni istememeli. Windows "bilinmeyen yayıncı" uyarısı verebilir.
3. Başlat menüsü, istenirse masaüstü kısayolu ve Windows'un "Yüklü uygulamalar" listesi doğru görünmeli.
4. Kaldır. Kısayollar ve liste kaydı gitmeli, `%APPDATA%\unreal-hub` kalmalı.

**1.6.1'den geçiş**

1. [1.6.1 kurulumunu](https://github.com/Sami-Uysal/UnrealHub/releases/tag/v1.6.1) varsayılan olmayan bir klasöre kur. Proje, not, etiket, favori ve görev ekle.
2. 1.6.1'i kapat, eski güncelleyicinin kullandığı komutla yeni paketi çalıştır:

```powershell
Start-Process target\dist\UnrealHub-Setup-2.0.0-beta.1.exe -ArgumentList '--updated','/S','--force-run'
```

3. Yeni sürüm kendiliğinden açılmalı, aynı klasörde olmalı ve bütün veriler görünmeli. "Yüklü uygulamalar" listesinde tek UnrealHub kalmalı.
4. Aynı denemeyi 1.6.1 açıkken kurulum programını çift tıklayarak yap. Uygulamayı kapatmanı istemeli, kapatınca sürmeli.
5. 1.6.1'i "tüm kullanıcılar" için kurup yeniden dene. Eski kopyayı kaldırmak için bir kez yönetici izni sorulmalı.

**Uygulama**

1. Bir projeyi ve bir motoru aç, klasörde göster, yedek al.
2. Pencereyi kapat: tepside kalmalı. Tepsiden çık.
3. Pencereyi sürükle, kenarından boyutlandır, projeyi pencereye sürükleyip bırak.
4. Flow Launcher eklentisi projeleri listelemeli.
5. Epic girişi, indirme ve kurma: [EPIC-TEST.md](EPIC-TEST.md). Bu bölüm denenmeden kararlı sürüm çıkarma.

## 3. Beta yayınla

Beta için `main` dalına birleştirme gerekmez. İş akışı etiketin gösterdiği commit'ten çalışır.

```powershell
git push origin rust-2.0
```

```powershell
git tag v2.0.0-beta.1
```

```powershell
git push origin v2.0.0-beta.1
```

1. GitHub'da **Actions > Release** bitene kadar bekle. Etiket `Cargo.toml` sürümüyle aynı değilse iş durur.
2. **Releases** sayfasında taslak oluşur. Beş dosyanın orada olduğunu gör, sürüm notunu yaz. Uygulama bu notun ilk 10 satırını gösterir.
3. **Set as a pre-release** işaretli kalsın. İşaret kalkarsa 1.6.1 kullanıcıları betaya geçer.
4. Taslaktaki kurulum programını indirip bir kez dene, sonra **Publish release**.

İş akışı yarıda kalırsa veya yeniden çalışacaksa önce aynı sürümün taslağını sil; var olan sürümün üzerine yazmaz.

## 4. Uygulama içi güncellemeyi dene

1. Beta 1'i kur.
2. `Cargo.toml` içinde sürümü `2.0.0-beta.2` yap, `cargo check` ile `Cargo.lock` dosyasını yenile, commit et ve 3. bölümü yeni etiketle tekrarla.
3. Beta 1'de **Ayarlar > Hakkında > Güncelleme ara**. Sürüm ve not görünmeli; **İndir** demeden hiçbir şey inmemeli.
4. **Yeniden başlat ve kur**: uygulama kapanmalı, beta 2 açılmalı.
5. Taşınabilir exe'de aynı düğme yalnız indirme sayfasını açmalı.

## 5. Kararlı sürüm

1. `Cargo.toml` sürümünü `2.0.0` yap, `cargo check` çalıştır. `CHANGELOG.md` içindeki "(yayınlanmadı)" yazısını tarihle değiştir. Commit et.
2. `rust-2.0` dalını `main` ile birleştir. **Actions > Check** yeşil olmalı.
3. `main` üzerinde etiketle:

```powershell
git tag v2.0.0
```

```powershell
git push origin v2.0.0
```

4. Taslağı denetle: `latest.yml` mutlaka bulunmalı, yoksa 1.6.1 kopyaları güncellenemez. **Set as the latest release** işaretli olsun.
5. **Publish release**. Bu andan sonra Windows'taki bütün 1.6.0 ve 1.6.1 kopyalarına 2.0 önerilir.
6. Kendi 1.6.1 kurulumundan güncellemeyi bir kez gerçekten yap. Bu yolun tamamı yalnız yayınlanmış kararlı sürümle denenebilir.

**Sorun çıkarsa:** sürümü düzenleyip yeniden pre-release işaretle ve 1.6.1'i "latest" yap. Eski kopyalar 2.0'ı görmez olur. Güncellemiş olanlar için düzeltmeyi `2.0.1` olarak yayınla; aynı etiketin dosyalarını değiştirme.

## İmza

Uygulama indirdiği dosyanın boyutunu ve SHA-256 özetini GitHub'ın verdiği değerle karşılaştırır. **Bu yalnız bozuk indirmeye karşı korur.** Dosya ve özet aynı yerden geldiği için GitHub hesabını ele geçiren biri ikisini birlikte değiştirebilir. 1.6.1 de imza denetlemez. GitHub hesabında iki adımlı doğrulama açık olmalı.

Gerçek koruma için iki yol var. İkisi de kurulmadı, anahtar oluşturulmadı:

| Yol | Senin yapacağın | Kazanç |
| --- | --- | --- |
| Windows kod imzası | Bir sertifika kuruluşundan ya da bulut imza hizmetinden (Azure Artifact Signing, açık kaynak için SignPath Foundation) kimlik doğrulamasıyla sertifika almak; imza adımını `release.yml` içine eklemek | Windows yayıncı adını gösterir, "bilinmeyen yayıncı" uyarısı kalkar. Uygulamanın da imzayı denetlemesi için kod eklenmeli. |
| Ayrı güncelleme imzası (ör. minisign) | Kendi bilgisayarında anahtar çifti üretmek, gizli anahtarı GitHub dışında saklamak, kurulum dosyasını yayından önce elle imzalamak | Uygulama içine gömülen açık anahtarla sahte güncelleme reddedilir. Windows uyarısı kalır. Uygulamaya denetim kodu eklenmeli. |

Gizli anahtar kaybolursa kurulu kopyalar yeni güncellemeyi kabul etmez; anahtarın yedeği olmalı.

## Desteklenen sistemler

Yalnız Windows x64 derlenir ve test edilir. Kodda Linux ve macOS için ayrılmış bölümler var ama bu sistemlerde hiç derlenmedi; CI'da da yer almazlar.
