# UnrealHub: çalışma kuralları

Unreal Engine motor ve proje yöneticisi. Şu an Electron + React; Rust'a geçiş planlanıyor.
Plan: `docs/plans/2026-12-16-rust-redesign.md`. Durum: `docs/STATUS.md`.

## Araçlar

- Kabuk ve arama: yalnız `fastsh` (`run`, `run_batch`, `session`). Derleme ve testte `compact: true`.
- Harita: önce `graphify-out/wiki/index.md`, sonra `graphify query|explain|path`. `graphify-out/` git'e girmez; yoksa `graphify update .` ile kurulur.
- Her kod değişikliğinden sonra: `graphify update .`, `wiki/index.md` günlüğüne satır, `docs/STATUS.md` güncellemesi.
- Masaüstü uygulamasını açmadan önce `arkaplan-deneme` skill'i. `npm run dev` Electron penceresi açar.
- Tasarım: `/tasarla`; tasarım dosyası `design/unrealhub.figcraft`.

## Kontroller

- `npx tsc --noEmit`
- `node scripts/check-scanning.mjs`, `node scripts/check-versions.mjs`, `node scripts/check-tray.mjs`

- `npm run locale:check` (arayüz metni önce `src/locales/en.json` dosyasına eklenir, koda sabit metin yazılmaz)

## Bozulmaması gerekenler

- Flow Launcher eklentisi (ayrı repo, değiştirilmeyecek) `%APPDATA%\unreal-hub\` altından `config.json` (`enginePaths`, `projectPaths`, `projectOverrides`), `projects.json`, `favorites.json`, `project-tags.json` ve `excluded.json` okur. Klasör adı, dosya adları ve alanlar korunur.
- Aynı klasördeki not, kanban, etiket ve favori verisi kullanıcıya aittir; biçim değişirse önce yedek alınır.
- Yayın adresi her zaman `Sami-Uysal/UnrealHub`.
- Epic Launcher'ın `auth/` klasörü, `api.json` ve token dosyaları okunmaz; V2'den yalnız `cache/prod/engines-cache.json` ve `fab.jsonl` salt okunur kullanılır.
- `D:\Projects\Rust\MDM` GPL-3'tür; bu repo MIT olduğu için oradan kod kopyalanmaz.

## İlgili repo'lar

- Site: `Sami-Uysal/UnrealHub-Web` (Next.js), yerelde `D:\Projects\Web\UnrelHub`
- Eklenti: `Sami-Uysal/Flow.Launcher.Plugin.UnrealHub` (Python)
