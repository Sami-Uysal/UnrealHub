# UnrealHub

[TR](README.md) | **EN** | [中文](README_ZH.md)

An open-source desktop app that manages your Unreal Engine projects and engine versions in one window. It finds a project, starts it with the right engine and handles its upkeep without opening the Epic Games Launcher.

![Projects screen](docs/screens/projects-en.png)

Version 2.0 is a full rewrite in Rust, without Electron or a bundled browser. On the development PC, with 300 sample projects, the first frame was ready in 219-266 ms and memory use stayed around 100 MB. The app collects no usage data.

## What it does

**Projects.** Scans the folders you choose and shows projects as cards or a list. Filters by engine version, tag and favorites. Copies a project, clears its cache, makes a zip backup, switches its engine or moves it to the recycle bin.

**Engines.** Finds Unreal versions installed through Epic and those built from source.

<img src="docs/screens/engines-en.png" width="700" alt="Engines screen">

**Notes and task board.** Each project has its own note and a drag-and-drop task board.

<img src="docs/screens/board-en.png" width="700" alt="Task board">

**Git.** Shows commit history, branches and changed files. Commits with one button, or creates a repository with a `.gitignore` made for Unreal. Git must be installed.

<img src="docs/screens/git-en.png" width="700" alt="Git history">

**Configuration and plugins.** Edits files such as `DefaultEngine.ini` and the project's plugins without starting the editor.

<img src="docs/screens/config-en.png" width="700" alt="Configuration screen">

**Store.** Lists the Fab library of your Epic account, downloads a package and installs it into a project. This part has not been tried with a real account yet. It relies on unofficial Epic endpoints and may stop working if Epic changes them.

## Installation

Supports 64-bit Windows 10/11, Linux (x86_64), and macOS (Apple Silicon). The [Releases](https://github.com/Sami-Uysal/UnrealHub/releases) page provides:

- **Windows:** `UnrealHub-Setup-<version>.exe` (installs for your account without administrator rights and receives in-app updates) or `UnrealHub-Portable-<version>.exe` (single-file portable build).
- **Linux:** `unreal-hub_<version>_amd64.deb` or `UnrealHub-<version>.AppImage`.
- **macOS:** `UnrealHub-<version>-arm64.dmg` or `UnrealHub-<version>-arm64-mac.zip`.

The programs are not code-signed, so your OS may prompt on first launch. You can verify downloads against `SHA256SUMS.txt`.

On Windows, you can install directly over 1.6.x: the old program is removed while your projects, notes, and settings stay. Data lives in `%APPDATA%\unreal-hub` (Windows), `~/.config/unreal-hub` (Linux), or `~/Library/Application Support/unreal-hub` (macOS).

## Flow Launcher

The [Flow Launcher plugin](https://github.com/Sami-Uysal/Flow.Launcher.Plugin.UnrealHub) searches and opens projects from the keyboard.

## Development

Requires Rust 1.100 and the Visual Studio C++ build tools.

```powershell
cargo run
cargo test
```

To build the installer and the portable file into `target/dist` (PowerShell 7):

```powershell
pwsh packaging/build.ps1
```

## Translations

A new language needs no code, just one file in `locales/`. See [docs/TRANSLATING.md](docs/TRANSLATING.md). The Chinese translation is by GoldenDragons.

## License

[MIT](LICENSE). Every release includes `THIRD-PARTY-LICENSES.txt` with the licenses of the libraries, font and icons it uses.
