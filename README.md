# UnrealHub

**EN** | [TR](README_TR.md) | [中文](README_ZH.md)

An open-source desktop app for managing Unreal Engine projects and engine versions in one window. It finds your projects, opens them with the matching engine, and handles common maintenance tasks without opening the Epic Games Launcher.

![Projects screen](docs/screens/projects-en.png)

Version 2.0 is rewritten in Rust with no Electron or bundled browser. On the development PC with 300 sample projects, the first frame rendered in 219-266 ms and memory usage stayed around 100 MB. The app collects no usage data.

## Features

**Projects.** Scans the folders you choose and shows projects as cards or a list. Filter by engine version, tag, and favorites. Copy a project, clear its cache, create a zip backup, switch its engine, or move it to the recycle bin.

**Engines.** Finds Unreal Engine versions installed through Epic and builds compiled from source.

<img src="docs/screens/engines-en.png" width="700" alt="Engines screen">

**Notes and task board.** Each project has its own note and a drag-and-drop task board.

<img src="docs/screens/board-en.png" width="700" alt="Task board">

**Git.** Shows commit history, branches, and changed files. Create a commit with one click, or initialize a repository with a `.gitignore` for Unreal. Requires Git to be installed.

<img src="docs/screens/git-en.png" width="700" alt="Git history">

**Configuration and plugins.** Edit files such as `DefaultEngine.ini` and manage project plugins without opening the editor.

<img src="docs/screens/config-en.png" width="700" alt="Configuration screen">

**Store.** Lists your Epic account's Fab library, downloads packages, and installs them into a project. This feature has not been tested with a real account yet. It uses unofficial Epic endpoints and may break if Epic changes them.

## Installation

Supports 64-bit Windows 10/11, Linux (x86_64), and macOS (Apple Silicon). Available downloads on the [Releases](https://github.com/Sami-Uysal/UnrealHub/releases) page:

- **Windows:** `UnrealHub-Setup-<version>.exe` (per-user install, no administrator rights required, supports in-app updates) or `UnrealHub-Portable-<version>.exe` (single-file portable build).
- **Linux:** `unreal-hub_<version>_amd64.deb` or `UnrealHub-<version>.AppImage`.
- **macOS:** `UnrealHub-<version>-arm64.dmg` or `UnrealHub-<version>-arm64-mac.zip`.

Downloads are not code-signed, so your OS may show a warning on first launch. You can verify files against `SHA256SUMS.txt`.

On Windows, you can install directly over 1.6.x: the old version is removed while your projects, notes, and settings are kept. Data is stored in `%APPDATA%\unreal-hub` (Windows), `~/.config/unreal-hub` (Linux), or `~/Library/Application Support/unreal-hub` (macOS).

## Flow Launcher

Use the [Flow Launcher plugin](https://github.com/Sami-Uysal/Flow.Launcher.Plugin.UnrealHub) to search and open projects from the keyboard.

## Development

Requires Rust 1.100. On Windows, you also need Visual Studio C++ build tools.

```powershell
cargo run
cargo test
```

Packaging scripts output to `target/dist`:

- Windows (PowerShell 7): `pwsh packaging/build.ps1`
- Linux: `bash packaging/build-linux.sh`
- macOS: `bash packaging/build-macos.sh`

See [CHANGELOG.md](CHANGELOG.md) for release notes.

## Translations

Adding a language requires no code changes, just one file in `locales/`. See [docs/TRANSLATING.md](docs/TRANSLATING.md). The Chinese translation is by GoldenDragons.

## License

[MIT](LICENSE). Every release includes `THIRD-PARTY-LICENSES.txt` covering the libraries, font, and icons used.
