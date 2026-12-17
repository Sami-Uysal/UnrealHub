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

Requires 64-bit Windows 10 or 11. The [Releases](https://github.com/Sami-Uysal/UnrealHub/releases) page has two files:

- `UnrealHub-Setup-<version>.exe` installs for your account only, needs no administrator rights and receives updates from inside the app.
- `UnrealHub-Portable-<version>.exe` is a single file that runs without installation. It tells you about a new version, and you replace the file yourself.

The programs are not signed, so Windows may warn about an unknown publisher. You can compare your download with `SHA256SUMS.txt`.

You can install over 1.6.x: the old program is removed, while your projects, notes and settings stay. There is no Linux or macOS package of 2.0; the last version for those systems is 1.6.1.

Your data lives in `%APPDATA%\unreal-hub` and is not deleted when you uninstall.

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

The old Electron version stays in `legacy/` for comparison only.

## Translations

A new language needs no code, just one file in `locales/`. See [docs/TRANSLATING.md](docs/TRANSLATING.md). The Chinese translation is by GoldenDragons.

## License

[MIT](LICENSE). Every release includes `THIRD-PARTY-LICENSES.txt` with the licenses of the libraries, font and icons it uses.
