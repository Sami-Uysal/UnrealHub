# UnrealHub

[EN](README.md) | [TR](README_TR.md) | **中文**

在一个窗口中管理虚幻引擎项目和引擎版本的开源桌面应用。无需打开 Epic Games Launcher，即可找到项目、用正确的引擎启动并进行维护。

![项目界面](docs/screens/projects-zh-CN.png)

2.0 版使用 Rust 完全重写，不再包含 Electron 和内置浏览器。在开发用电脑上，使用 300 个示例项目时，首帧在 219-266 毫秒内就绪，内存占用约 100 MB。应用不收集使用数据。

## 功能

- **项目**：扫描您选择的文件夹（包括子文件夹），以卡片或列表显示项目，可按引擎版本、标签和收藏筛选。可以复制项目、清理缓存、创建 zip 备份、更换引擎或移到回收站。
- **引擎**：查找通过 Epic 安装的版本和源码编译的版本。
- **笔记和任务板**：每个项目都有自己的笔记和可拖放的任务板。
- **Git**：显示提交历史、分支和已更改的文件，可一键提交，或使用适合虚幻引擎的 `.gitignore` 创建仓库。需要先安装 Git。
- **配置和插件**：无需启动编辑器即可编辑 `DefaultEngine.ini` 等文件和项目插件。
- **商城**：列出 Epic 账户的 Fab 资源库，下载资源包并安装到项目。此部分尚未用真实账户测试，并且使用 Epic 的非官方接口，Epic 更改后可能失效。

<img src="docs/screens/engines-zh-CN.png" width="700" alt="引擎界面">

关闭窗口后，应用会留在系统托盘中。要完全退出，请使用托盘图标的菜单。

## 安装

支持 64 位 Windows 10/11、Linux (x86_64) 和 macOS (Apple Silicon)。[Releases](https://github.com/Sami-Uysal/UnrealHub/releases) 页面提供以下安装包：

- **Windows：** `UnrealHub-Setup-<版本>.exe`（仅为当前用户安装，无需管理员权限，支持应用内更新）或 `UnrealHub-Portable-<版本>.exe`（免安装便携版）。
- **Linux：** `unreal-hub_<版本>_amd64.deb` 或 `UnrealHub-<版本>.AppImage`。
- **macOS：** `UnrealHub-<版本>-arm64.dmg` 或 `UnrealHub-<版本>-arm64-mac.zip`。

程序未进行代码签名，首次打开时系统可能会提示确认。您可以使用 `SHA256SUMS.txt` 核对下载文件的哈希。

在 Windows 上可以直接安装在 1.6.x 之上：旧程序会被移除，项目、笔记和设置会保留（GoldenDragons 分支的 `-zh` 版本需手动下载安装）。数据分别保存在 `%APPDATA%\unreal-hub`（Windows）、`~/.config/unreal-hub`（Linux）或 `~/Library/Application Support/unreal-hub`（macOS）。

## 开发

需要 Rust 1.100。Windows 上还需要 Visual Studio C++ 生成工具。

```powershell
cargo run
cargo test
```

打包脚本会将产物输出到 `target/dist`：

- Windows (PowerShell 7)：`pwsh packaging/build.ps1`
- Linux：`bash packaging/build-linux.sh`
- macOS：`bash packaging/build-macos.sh`

各版本变更见 [改动日志](CHANGELOG.md)。

## 翻译

简体中文翻译由 GoldenDragons 贡献。添加其他语言只需在 `locales/` 中放一个文件，见 [翻译说明（英文）](docs/TRANSLATING.md)。

## 许可证

[MIT](LICENSE)。每个版本都附带 `THIRD-PARTY-LICENSES.txt`，其中包含所用库、字体和图标的许可证。
