# Değişiklik günlüğü

## 2.0.3 — 2026-12-19

Linux AppImage içine `libxkbcommon-x11` kütüphaneleri eklendi ve `.deb` bağımlılıkları güncellendi.

## 2.0.2 — 2026-12-19

Linux paketleri daha geniş dağıtım uyumluluğu için Ubuntu 22.04 üzerinde derleniyor.

## 2.0.1 — 2026-12-18

Linux ve macOS desteği ile çoklu platform Release paketlemesi eklendi.

## 2.0.0 — 2026-12-18

Uygulama Rust ile baştan yazıldı; Electron kalktı.

Yeni:

- Projenin yanında motorunu, görevlerini, notunu ve bakım işlemlerini gösteren ayrıntı paneli.
- Projenin motorunu değiştirme. `.uproject` dosyasının yedeği önce alınır.
- Git deposu oluşturma, değişen dosyaların listesi, dala göre süzme.
- Fab kütüphanesi: indirme, duraklatma, sıraya koyma, projeye kurma, çakışan dosyalar için soru ve yedek. Gerçek hesapla henüz denenmedi.
- Güncelleme günde bir kez aranır ve yalnız onayla indirilir. Dosyanın boyutu ve SHA-256 özeti kurulumdan önce denetlenir.
- Gizlenen projeyi geri getirme ve bozuk veri dosyasını kenara alma.
- Kurulum yapmadan çalışan tek dosyalık sürüm.

Değişen:

- Kurulum programı yönetici izni istemez, 1.6.x sürümünü kaldırıp aynı klasöre kurar. Notlar, etiketler, görevler ve ayarlar kalır; ilk yazmadan önce `backup-before-2.0` klasörüne kopyalanır.
- Epic oturumu düz metin yerine Windows'un şifrelemesiyle saklanır.
- Silinen proje yalnız geri dönüşüm kutusuna gider.
- Gizlenen projeler ve bulunan motorlar Flow Launcher eklentisine de yansır.

Kalkan:

- Linux ve macOS paketleri. Bu sistemlerde son sürüm 1.6.1.
- Sıkışık görünüm ve arka plan efekti ayarları.
- Mağazada tarihe göre sıralama.

## 1.6.2 (yayınlanmadı)

- Epic Games Launcher V2 ile kurulan motorlar, klasör eklemeden bulunur. Kaynaklar: launcher'ın motor listesi, Windows kayıt defteri ve eski `LauncherInstalled.dat`.
- Argümanla başlatılan proje, kendi sürümündeki motorla açılır. Önceden motor klasörü doğrudan eklenmişse sürüme bakılmıyordu.
- Launcher V2'nin Fab indirmeleri, dosyaları diskte duruyorsa pazar sayfasında listelenir.
- Yeni dil eklemek için `src/locales/` içine tek dosya koymak yeterli; uygulama dosyayı kendisi bulur. Rehber: `docs/TRANSLATING.md`.
- Dil seçimi Ayarlar'da açılır listeye taşındı. Sistem dili desteklenmiyorsa uygulama Türkçe yerine İngilizce açılır.
- Git geçmişindeki tarihler ve Git yedeği uyarıları seçili dilde gösterilir.
- GoldenDragons'ın `1.6.2-zh.1` ve `1.6.2-zh.2` değişiklikleri dahildir: alt klasör taraması, sürüm grupları, sistem tepsisi ve Çince dil desteği.

Aşağıdaki `-zh` sürümleri GoldenDragons fork'unda yayınlandı.

## 1.6.2-zh.2 — 2026-11-05

- 关闭主窗口时隐藏到系统托盘，后台扫描与其它任务继续运行。
- 点击/双击托盘图标或选择“显示窗口”恢复界面，最小化的窗口也会恢复。
- 托盘增加“退出 UnrealHub”，可真正退出并移除托盘图标；系统结束会话和更新退出路径不会被关闭到托盘拦截。
- 单实例运行：再次打开同一配置下的 exe 会显示原窗口，避免多个后台实例和托盘图标。
- 托盘菜单跟随界面语言（中/英/土），关闭按钮增加“关闭到托盘”提示。
- 托盘初始化失败时保持普通关闭行为，避免程序隐藏后无法恢复。
- 新增托盘生命周期回归脚本；实际 exe 验证关闭后进程保留、再次打开恢复同一窗口、显式退出后进程结束。更新/系统退出路径仅做模拟事件测试，未执行真实更新安装或重启。

## 1.6.2-zh.1 — 2026-11-05

本次公开发布合并此前 `1.6.1-zh.2`、`1.6.1-zh.3`、`1.6.1-zh.4` 的本地迭代。

### 新增

- 引擎和项目搜索支持根目录及任意层普通子目录，重叠根路径去重。
- 引擎页面增加“源码版 / 安装版”分类及各组数量；组内按实际数字版本从新到旧排序，同版本按路径稳定排序。
- 引擎版本读取 `Engine/Build/Build.version`；安装版根据 `InstalledBuild.txt` 标记识别，不再仅凭 `UE_` 文件夹名推断。
- 项目页面以并排按钮显示全部已发现的 UE 主次版本，支持全部、指定版本及未知版本筛选。
- “全部版本”按版本分区，每组显示标题、数量及所属项目；补丁版合并到相同主次版本，未知版本排在最后。
- 项目 GUID 引擎关联尝试通过 Windows HKCU 引擎注册信息解析；引擎树内项目也可根据祖先引擎解析版本，保留原始关联用于启动。
- 新增扫描进度条目：已检查目录数、已发现数量、当前目录、异常提示和重新扫描按钮。
- 新增扫描/版本回归脚本和实际程序最大化截图脚本。

### 修复

- 修复只扫描下一层目录导致深层项目、直接选中的项目根目录被遗漏的问题。
- 修复大目录下引擎页面一直转圈、项目页面暂时空白且没有搜索状态的问题：发现结果后立即发布到界面，无需等全量扫描结束。
- 修复版本号按字符串排序的问题，确保 5.10 大于 5.9。
- 项目无结果时区分正在搜索、已完成和异常状态，提示检查搜索路径与目录权限。
- 页面离开、重新扫描时取消旧前端轮询，忽略过期请求，避免旧结果覆盖当前页面状态。

### 性能与行为

- 改为每批最多 12 个目录的广度优先扫描，避免深层大分支阻塞其它根路径。
- 增加共享扫描协调器：并行请求共用进行中的任务、轮询返回即时快照，完成结果缓存，搜索配置变化后重启。
- 重新扫描时保留已知结果，本轮结束后替换为本轮最终集合；无法访问的分支不会阻断其它分支。
- 跳过链接循环、常见版本管理/生成缓存；识别到项目后跳过其 Content/Source/Plugins/Build/Config，识别到引擎后跳过 Engine/FeaturePacks/Templates。显式普通搜索根仍单独扫描。
- 缓存本轮引擎版本解析结果，减少重复读取祖先目录。
- 项目体积统计延后到扫描结束，并限制为两路并发，避免同时启动大量磁盘统计任务。
- 搜索、标签、收藏优先、网格/列表和卡片大小继续在版本分组内工作。

### 文档与配图

- 更新包版本、锁文件及下载文件名为 1.6.2-zh.1。
- 重写中文主页、中文操作说明、英文及土耳其语说明，链接本日志。
- 移除源仓库旧版配图，改为实际新版 exe 的六张最大化窗口截图（1920×1032）：项目全部分组、单版本、列表、引擎分类、设置和商城。
- 截图仅使用独立演示数据；未公开私人项目或 Epic 账号信息。

### 验证与已知限制

- TypeScript、Windows 生产构建通过。
- 合成目录测试覆盖递归根/深层发现、重叠去重、链接循环、生成树剪枝、GUID 解析、手动项目/排除/覆盖信息、渐进快照、任务合并、缓存及配置变化。
- 数字版本排序、实际 exe 的按钮切换、全部/指定/未知分组、分组数量、搜索、网格/列表和引擎分类验证通过。
- 实际 exe 完成三轮商城/设置切换，无未捕获异常；六张最大化截图生成检查通过。
- 真实搜索路径的阶段测试约 2.1 秒可见 7 个引擎、约 2.4 秒可见 35 个项目，扫描尚在继续；这是当次观测，不是总数或性能保证。
- 现存 71 个 lint 错误、5 个警告未在本版清理。
- 安装流程、Epic 登录及下载未验收；此前审计指出的登录令牌存储等安全问题未包含在本版加固范围。

### 本地迭代记录（未单独发布）

- `1.6.1-zh.2`：递归发现、引擎分类/排序、项目版本筛选和源码关联解析。
- `1.6.1-zh.3`：大目录扫描响应修复、渐进结果、进度/异常/重新扫描、任务合并和体积计算限流。
- `1.6.1-zh.4`：版本下拉框改为并排按钮，全部版本改为按版本分组。

## 1.6.1-zh.1 — 2026-11-05

首次公开中文修改版，基于上游 1.6.1（`7467409323055cbaff62383be0704e0d5b03534f`）。

- 新增 285 条简体中文翻译，覆盖项目、引擎、设置、商城、Git、任务看板和配置编辑等界面，保留英文和土耳其语。
- 支持设置中切换语言、重启记忆及中文语言标识匹配，增加中文字体回退。
- 补齐原先写死的加载/确认/商城文案，修复小窗口标题换行。
- 移除启动入口中调用未暴露 `window.ipcRenderer` 的模板日志监听，修复进入资源商城时懒加载失败、整个界面灰屏。
- 提供 Windows x64 安装版和免安装版，支持中文安装界面，更新源指向本 Fork。
- 明确使用 electron-builder.json5；发布工作流改为手动触发。
- 保留上游历史、原作者署名和 MIT 许可证。
