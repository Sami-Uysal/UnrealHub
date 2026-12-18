# UnrealHub

**TR** | [EN](README_EN.md) | [中文](README_ZH.md)

Unreal Engine projelerinizi ve motor sürümlerinizi tek pencereden yöneten, açık kaynaklı masaüstü uygulaması. Epic Games Launcher'ı açmadan projeyi bulur, doğru motorla başlatır ve bakımını yapar.

![Projeler ekranı](docs/screens/projects-tr.png)

2.0 sürümü Rust ile baştan yazıldı; Electron ve tarayıcı motoru kalktı. Geliştirme bilgisayarında, 300 örnek projeyle ilk kare 219-266 ms'de hazır oldu ve bellek kullanımı 100 MB dolayında kaldı. Uygulama kullanım verisi toplamaz.

## Neler yapar

**Projeler.** Seçtiğiniz klasörleri tarar, projeleri kart ya da liste olarak gösterir. Motor sürümüne, etikete ve favorilere göre süzer. Projeyi kopyalar, önbelleğini temizler, zip yedeğini alır, motorunu değiştirir ya da geri dönüşüm kutusuna gönderir.

**Motorlar.** Epic ile kurulan ve kaynaktan derlenen Unreal sürümlerini bulur.

<img src="docs/screens/engines-tr.png" width="700" alt="Motorlar ekranı">

**Notlar ve görev panosu.** Her projenin kendi notu ve sürükle-bırak görev panosu vardır.

<img src="docs/screens/board-tr.png" width="700" alt="Görev panosu">

**Git.** Commit geçmişini, dalları ve değişen dosyaları gösterir; tek düğmeyle commit alır ya da Unreal için hazır bir `.gitignore` ile depo oluşturur. Bilgisayarda Git kurulu olmalıdır.

<img src="docs/screens/git-tr.png" width="700" alt="Git geçmişi">

**Yapılandırma ve eklentiler.** `DefaultEngine.ini` gibi dosyaları ve projenin eklentilerini editörü açmadan düzenler.

<img src="docs/screens/config-tr.png" width="700" alt="Yapılandırma ekranı">

**Mağaza.** Epic hesabınızdaki Fab kütüphanesini listeler, paketi indirir ve projeye kurar. Bu bölüm henüz gerçek bir hesapla denenmedi ve Epic'in resmi olmayan uçlarını kullanır; Epic bunları değiştirirse çalışmayabilir.

## Kurulum

Windows 10/11 (64 bit), Linux (x86_64) ve macOS (Apple Silicon) desteklenir. [Releases](https://github.com/Sami-Uysal/UnrealHub/releases) sayfasındaki dosyalar:

- **Windows:** `UnrealHub-Setup-<sürüm>.exe` (yalnız sizin hesabınıza kurar, yönetici izni istemez ve uygulama içi güncelleme alır) veya `UnrealHub-Portable-<sürüm>.exe` (kurulumsuz tek dosya).
- **Linux:** `unreal-hub_<sürüm>_amd64.deb` veya `UnrealHub-<sürüm>.AppImage`.
- **macOS:** `UnrealHub-<sürüm>-arm64.dmg` veya `UnrealHub-<sürüm>-arm64-mac.zip`.

Programlar imzalı değildir; işletim sisteminiz ilk açılışta onay isteyebilir. İndirdiğiniz dosyaları `SHA256SUMS.txt` ile doğrulayabilirsiniz.

Windows'ta 1.6.x sürümünün üzerine kurulabilir: eski program kaldırılır, projeleriniz, notlarınız ve ayarlarınız kalır. Verileriniz Windows'ta `%APPDATA%\unreal-hub`, Linux'ta `~/.config/unreal-hub`, macOS'ta `~/Library/Application Support/unreal-hub` klasöründe durur.

## Flow Launcher

Projeleri klavyeden aramak ve açmak için [Flow Launcher eklentisi](https://github.com/Sami-Uysal/Flow.Launcher.Plugin.UnrealHub) kullanılabilir.

## Geliştirme

Rust 1.100 ve Visual Studio C++ derleme araçları gerekir.

```powershell
cargo run
cargo test
```

Kurulum programını ve taşınabilir dosyayı `target/dist` içine üretmek için (PowerShell 7):

```powershell
pwsh packaging/build.ps1
```

## Çeviri

Yeni dil için kod yazmak gerekmez, `locales/` içine tek dosya yeter: [docs/TRANSLATING.md](docs/TRANSLATING.md) (İngilizce). Çince çeviri GoldenDragons'a ait.

## Lisans

[MIT](LICENSE). Kullanılan kütüphane, yazı tipi ve simgelerin lisansları her sürümde `THIRD-PARTY-LICENSES.txt` dosyasındadır.
