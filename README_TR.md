# UnrealHub

[EN](README.md) | **TR** | [中文](README_ZH.md)

Unreal Engine projelerini ve motor sürümlerini tek pencerede yöneten açık kaynaklı masaüstü uygulaması. Epic Games Launcher'ı açmadan projeleri bulur, doğru motorla başlatır ve temel bakım işlerini yapar.

![Projeler ekranı](docs/screens/projects-tr.png)

2.0 sürümü Electron ve gömülü tarayıcı olmadan Rust ile baştan yazıldı. Geliştirme bilgisayarında 300 örnek projeyle ilk kare 219-266 ms içinde hazır oldu, bellek kullanımı da yaklaşık 100 MB civarında kaldı. Uygulama kullanım verisi toplamaz.

## Özellikler

**Projeler.** Seçtiğiniz klasörleri tarar, projeleri kart ya da liste olarak gösterir. Motor sürümüne, etikete ve favorilere göre filtreleyebilirsiniz. Proje kopyalama, önbellek temizleme, zip yedeği alma, motor değiştirme ve geri dönüşüm kutusuna taşıma desteklenir.

**Motorlar.** Epic ile kurulan ve kaynaktan derlenen Unreal Engine sürümlerini bulur.

<img src="docs/screens/engines-tr.png" width="700" alt="Motorlar ekranı">

**Notlar ve görev panosu.** Her projenin kendi notu ve sürükle-bırak görev panosu vardır.

<img src="docs/screens/board-tr.png" width="700" alt="Görev panosu">

**Git.** Commit geçmişini, dalları ve değişen dosyaları gösterir. Tek tıkla commit oluşturabilir ya da Unreal için hazır `.gitignore` ile yeni bir depo açabilirsiniz. Bilgisayarda Git kurulu olmalıdır.

<img src="docs/screens/git-tr.png" width="700" alt="Git geçmişi">

**Yapılandırma ve eklentiler.** `DefaultEngine.ini` gibi dosyaları ve proje eklentilerini editörü açmadan düzenlemenizi sağlar.

<img src="docs/screens/config-tr.png" width="700" alt="Yapılandırma ekranı">

**Mağaza.** Epic hesabınızdaki Fab kütüphanesini listeler, paketleri indirip projeye kurar. Bu bölüm henüz gerçek bir hesapla denenmedi. Resmi olmayan Epic API uçlarını kullandığı için Epic tarafındaki değişikliklerde çalışmayabilir.

## Kurulum

64 bit Windows 10/11, Linux (x86_64) ve macOS (Apple Silicon) desteklenir. [Releases](https://github.com/Sami-Uysal/UnrealHub/releases) sayfasındaki dosyalar:

- **Windows:** `UnrealHub-Setup-<sürüm>.exe` (yalnızca sizin kullanıcınıza kurulur, yönetici izni istemez ve uygulama içi güncelleme alır) veya `UnrealHub-Portable-<sürüm>.exe` (kurulumsuz tek dosya).
- **Linux:** `unreal-hub_<sürüm>_amd64.deb` veya `UnrealHub-<sürüm>.AppImage`.
- **macOS:** `UnrealHub-<sürüm>-arm64.dmg` veya `UnrealHub-<sürüm>-arm64-mac.zip`.

Dosyalar dijital imzalı değildir; işletim sisteminiz ilk açılışta uyarı gösterebilir. İndirdiğiniz dosyaları `SHA256SUMS.txt` ile doğrulayabilirsiniz.

Windows'ta doğrudan 1.6.x sürümünün üzerine kurabilirsiniz: eski sürüm kaldırılır, projeleriniz, notlarınız ve ayarlarınız korunur. Veriler Windows'ta `%APPDATA%\unreal-hub`, Linux'ta `~/.config/unreal-hub`, macOS'ta `~/Library/Application Support/unreal-hub` klasöründe tutulur.

## Flow Launcher

Projeleri klavyeden arayıp açmak için [Flow Launcher eklentisi](https://github.com/Sami-Uysal/Flow.Launcher.Plugin.UnrealHub) kullanılabilir.

## Geliştirme

Rust 1.100 gerekir. Windows'ta ayrıca Visual Studio C++ derleme araçları gereklidir.

```powershell
cargo run
cargo test
```

Paketleme betikleri çıktıyı `target/dist` klasörüne üretir:

- Windows (PowerShell 7): `pwsh packaging/build.ps1`
- Linux: `bash packaging/build-linux.sh`
- macOS: `bash packaging/build-macos.sh`

Sürüm notları için [CHANGELOG.md](CHANGELOG.md) dosyasına bakabilirsiniz.

## Çeviri

Yeni dil eklemek için kod değiştirmek gerekmez, `locales/` klasörüne tek bir dosya koymak yeterlidir: [docs/TRANSLATING.md](docs/TRANSLATING.md) (İngilizce). Çince çeviri GoldenDragons'a aittir.

## Lisans

[MIT](LICENSE). Kullanılan kütüphane, yazı tipi ve simgelerin lisansları her sürümde `THIRD-PARTY-LICENSES.txt` dosyasında yer alır.
