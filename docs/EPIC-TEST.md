# Epic ve Fab: girişli ilk deneme

Amaç: Epic hesabıyla giriş yapmak, kütüphaneyi görmek, küçük ve ücretsiz bir Fab paketini indirip boş bir deneme projesine kurmak. Kod bugüne kadar yalnız sahte sunucuyla denendi; bu belgedeki adımlar gerçek yanıtları ilk kez görecek.

Deneme kendi klasöründe yapılır: `D:\UnrealHubTest`. Uygulamanın gerçek verisine (`%APPDATA%\unreal-hub`) ve Epic'in `VaultCache` klasörüne yazılmaz. Bütün komutlar PowerShell içindir ve aynı pencerede sırayla çalıştırılır.

## Hazırlık

1. [fab.com](https://www.fab.com) üzerinde aynı Epic hesabıyla giriş yap. Küçük (200 MB altı), ücretsiz, Unreal Engine biçimi olan bir **varlık paketi** seç ve kütüphanene ekle. Adını not et.
2. Unreal Editor'da boş bir Blueprint projesi oluştur: `D:\UnrealHubTest\Deneme\Deneme.uproject`. Projenin motor sürümü, paketin desteklediği sürümlerden biri olsun. Sonra editörü kapat.
3. Programı derle ve kısayolları tanımla:

```powershell
cd D:\Projects\React\UnrealHub
```

```powershell
cargo build --release
```

```powershell
$hub = "D:\Projects\React\UnrealHub\target\release\unreal-hub.exe"; $data = "D:\UnrealHubTest\data"; $project = "D:\UnrealHubTest\Deneme\Deneme.uproject"; [Console]::OutputEncoding = [Text.Encoding]::UTF8
```

## 1. Giriş

Adresi tarayıcıda aç:

```powershell
Start-Process (& $hub epic login-url --data-dir $data | ConvertFrom-Json).url
```

Epic hesabınla giriş yap. Sonunda kısa bir JSON metni görünür; içinde `authorizationCode` vardır. Bu kod tek kullanımlıktır ve birkaç dakika geçerlidir.

```powershell
& $hub epic login --data-dir $data
```

Komut yazı bekler. Sayfadaki metnin tamamını ya da yalnız kodu yapıştır, Enter'a bas. Kodu komutun yanına yazma; yazarsan PowerShell geçmişinde kalır.

Beklenen: `"signedIn": true` ve `"storage": "encrypted"`.

```powershell
& $hub epic status --data-dir $data
```

Beklenen: `"signedIn": true`, `"check": null`.

## 2. Kütüphane

```powershell
$library = & $hub epic library --data-dir $data | ConvertFrom-Json
```

```powershell
$library.count; $library.library.errors
```

```powershell
$library.library.assets | ForEach-Object { $asset = $_; $asset.versions | ForEach-Object { [pscustomobject]@{ Title = $asset.title; Shop = $asset.shop; Kind = $asset.kind; Engines = $_.engines -join ' '; ArtifactId = $_.artifactId } } } | Format-Table -AutoSize -Wrap
```

Beklenen: eklediğin paket listede, `Kind` değeri `asset-pack`, `Engines` dolu. Kütüphane bir saat önbellekte kalır; paketi sonradan eklediysen ilk komutu `--refresh` ekleyerek tekrarla.

Projenin motor sürümünü içeren satırın `ArtifactId` değerini al:

```powershell
$id = "BURAYA_ARTIFACT_ID"
```

## 3. İndirme

```powershell
& $hub epic vault D:\UnrealHubTest\vault --data-dir $data
```

```powershell
& $hub epic download $id --data-dir $data
```

Yüzde ilerler, sonunda `"complete": true` yazar.

Devam etmeyi de dene: indirme sürerken Ctrl+C ile kes, aynı komutu yeniden çalıştır. Yüzde kaldığı yere yakın bir değerden başlamalı. İndirme bittikten sonra aynı komut yalnız dosyaları doğrular.

## 4. Projeye kurma

Editör kapalıyken:

```powershell
& $hub epic install $id $project --data-dir $data
```

Beklenen: `"installed"` altında dosya sayısı. Projede aynı adlı dosya varsa hiçbir şey yazılmaz, `"installed": false` ve `conflicts` listesi döner. O zaman komutun sonuna `--overwrite` (eskiler `Saved\UnrealHub` altına yedeklenir) ya da `--skip` ekle.

Aynı komutu bir kez daha çalıştır: bu kez çakışma listesi görünmeli. `--overwrite` ile tekrarla, `backup` yolu dönmeli.

Projeyi Unreal'da aç. Paketin klasörü Content Browser'da görünmeli ve bir varlığı hatasız açılmalı.

İstersen aynı adımları küçük, ücretsiz bir **kod eklentisiyle** de yap; dosyalar projenin `Plugins` klasörüne gider.

## 5. Çıkış ve temizlik

```powershell
& $hub epic logout --data-dir $data
```

Beklenen: `"signedIn": false`, `"endedOnServer": true`. Bundan sonra `D:\UnrealHubTest` klasörünü silebilirsin.

## Aynı deneme uygulamanın içinden

Komutlar yerine pencereyle denemek için "Hazırlık" bölümünü yap, sonra uygulamayı deneme klasörüyle aç:

```powershell
& $hub --data-dir $data
```

Uygulama zaten açıksa önce tepsiden kapat; ikinci açılış yalnız ilk pencereyi öne getirir.

1. Ayarlar > Arama klasörleri: `D:\UnrealHubTest\Deneme` klasörünü ekle.
2. Mağaza: `Epic Games ile oturum aç` düğmesine bas, açılan pencerede giriş yap. Pencere kendiliğinden kapanmalı, ardından kütüphane gelmeli. Pencere çalışmazsa `Epic giriş sayfasını aç` ile tarayıcıda giriş yap, görünen metnin tamamını `Giriş kodu` alanına yapıştır, `Oturum aç` düğmesine bas.
3. Sağdaki kişi simgesi > `Vault klasörünü seç`: `D:\UnrealHubTest\vault`.
4. Paketi seç, `İndir` ile projenin motor sürümünü indir. İndirme sürerken `Duraklat`, sonra `Sürdür` dene.
5. `Projeye kur`: `Deneme` projesini seç, `Kur` düğmesine bas. Aynı kurulumda değişmiş dosya varsa `Bazı dosyalar zaten var` sorusu çıkar; `Üzerine yaz` seçilince yedeğin yeri bildirimde görünmeli.
6. Kişi simgesi > `Oturumu kapat`.

Hata çıkarsa ekrandaki cümleyi ve altındaki ayrıntıyı gönder. Giriş kodu alanının ekran görüntüsünü gönderme.

## Bir adım başarısız olursa

Şunları gönder:

- Adımın numarası ve çalıştırdığın komut.
- Komutun ekrana yazdığı hata satırı. Biçimi `Kod yer: ayrıntı` şeklindedir, örneğin `EpicRefused www.fab.com: library: HTTP 403 ...`. Token, kod ya da tam adres içermez.
- 2. adımda sorun varsa: paketin adı, `$library.count` ve `$library.library.errors` çıktısı.
- 3. adımda sorun varsa: `ArtifactId` ve `Get-ChildItem D:\UnrealHubTest\vault\$id` çıktısı.
- 4. adımda sorun varsa: projenin motor sürümü ve Unreal'ın gösterdiği hata.

Bunları **gönderme**: giriş sayfasındaki kod, tarayıcının adres çubuğundaki metin, `D:\UnrealHubTest\data` içindeki `epic_token.dat`.

| Hata | Anlamı | Yapılacak |
| --- | --- | --- |
| `EpicLoginFailed` | Kod geçersiz, süresi dolmuş ya da kullanılmış | Tarayıcı adresini yeniden aç, yeni kodu al |
| `EpicSignedOut` | Oturum yok ya da yenilenemedi | 1. adımı tekrarla |
| `EpicRefused` | Epic ya da Fab isteği reddetti | Hata satırını gönder |
| `HostRefused` | İndirme adresi izin listesinde yok | Hata satırındaki sunucu adını gönder; listeye eklenecek |
| `DownloadCorrupt`, `ManifestCorrupt` | İndirilen veri beklenen özetle uyuşmuyor | Komutu bir kez tekrarla, sürerse hata satırını gönder |
| `NetworkFailed` | Bağlantı kurulamadı | Komutu tekrarla, indirme kaldığı yerden sürer |
| `this version does not fit the project engine` | Sürüm projenin motoruna uymuyor | Yazan `versions` listesinden uygun `artifactId` değerini indir |
