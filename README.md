# WowRust

A lightweight, native Windows desktop World of Warcraft addon manager built in pure Rust with GPU-accelerated [Iced](https://iced.rs/) UI. Designed for sub-second startup, crisp 60fps scrolling, multi-provider fingerprint matching, and zero unnecessary background bloat.

**[Code signing policy](CODE_SIGNING_POLICY.md).** Pending SignPath Foundation application; current builds are unsigned.

See also [Changelog](CHANGELOG.md), [Contributing](CONTRIBUTING.md), and [Security](SECURITY.md).

---

## Highlights

- **Native Rust + Iced 0.14 GPU UI** (`wgpu` with automatic `tiny-skia` software fallback)
- **Warcraft III & Painted Stone/Wood UI** — textured dark weathered wood addon cards, forged stone framing, carved recessed-slot 9-slice Warcraft III buttons, crisp white typography, and high-contrast provider/status badges
- **Dynamic Per-Expansion Accents** — automatically adapts trim highlights, active selection markers, and bundled full-bleed backdrop art to the active client (`Midnight`, `WoW: Forever`, `Classic` / `Classic Era` / `PTR`)
- **Live Blizzard Client Icon Extraction** — reads native icons directly from `Wow.exe` / `WowT.exe` / `WowClassic.exe` with bundled offline PNG fallbacks
- **Windows Tray & Taskbar Integration** — optional minimize/close-to-tray behavior plus live update-count badges on both the system tray icon and Windows taskbar button (`ITaskbarList3`)

---

## Screenshots

### Midnight Edition — Dark Weathered Wood Card Grid
![WowRust Midnight Edition Cards View](docs/screenshots/midnight-cards.jpg)

### WoW: Forever Edition — Emerald Expansion Theme
![WowRust Forever Edition Cards View](docs/screenshots/forever-cards.jpg)

### Compact Rows Layout Toggle
![WowRust Compact Rows View](docs/screenshots/midnight-rows.jpg)

---

## Features

- **Automatic Update Checks on Launch** with updatable addons automatically prioritized at the top of your list
- **Cards & Rows Layouts** — switch between a 2-column weathered wood card grid and a compact row list with instant search & status filters (`All`, `Updates`, `Up to Date`, `Unmatched`, `Ignored`)
- **Warcraft III Blue Update Actions & Slotted Buttons** — consistent Warcraft III Blue primary actions (`UPDATE ALL`, `Update`, `Download`) alongside role-coded metallic buttons seated in carved slots
- **Inline Download Progress** directly on each addon card, row, or search result (`Queued` → `Downloading` → `Installing`)
- **On-Demand Manual Download Watcher** — when a CurseForge addon blocks third-party API distribution, clicking `Download` opens its direct file page and automatically watches your Downloads folder to extract and install the zip as soon as your browser finishes saving it
- **Addon Details View** with full Description, Changelog, and CurseForge/Wago Screenshot Previews
- **Per-Addon Controls** — switch release channels (`Release`, `Beta`, `Alpha`), ignore/unignore addons, or uninstall cleanly
- **Safe Extraction** — Zip-Slip path validation and clean in-place folder replacement (without cluttering disk with redundant addon backups, preserving your WoW `WTF` settings)
- **Built-in App Auto-Updater** — checks GitHub Releases automatically on launch, downloads verified installers in the background with a one-click restart badge, auto-applies staged updates on the next launch, and cleans up temporary update files without touching your configuration (`wowrust.db`)
- **Automatic Client Detection** — auto-detects Retail, Classic, Classic Era, PTR, Beta, and WoW Forever installations via `.build.info`

---

## Supported Providers

| Provider | Key Required? | Matching & Capabilities |
| :--- | :--- | :--- |
| **CurseForge** | Free user API key ([console.curseforge.com](https://console.curseforge.com)) | BYOK only: no WowRust-hosted proxy. MurmurHash2 fingerprint matching, search, screenshots, changelogs, release channels, manual-download detection |
| **Wago Addons** | Access Key required | Multi-provider fingerprint matching, search, popular addons, gallery previews |
| **WoWInterface** | None | `## X-WoWI-ID` TOC matching, browse/search, file details, direct downloads |
| **GitHub Releases** | Optional (higher rate limit) | Repo URL install (`https://github.com/owner/repo`), smart asset selection, release updates |

API keys and tokens are stored locally on your machine in `%LOCALAPPDATA%\WowRust\wowrust.db`, or loaded from environment variables (`CURSEFORGE_API_KEY`, `WAGO_API_KEY`, `GITHUB_TOKEN`). Never commit secrets or API keys to version control.

---

## Installation (Windows)

Each [GitHub Release](../../releases) ships a ready-to-run Windows installer (`WowRust-Setup-<version>.exe`) and `SHA256SUMS.txt` built automatically from clean source in GitHub Actions with **no bundled API keys or personal configuration**.

1. Download the latest `WowRust-Setup-<version>.exe` from [GitHub Releases](../../releases).
2. Run the installer. It is per-user and does not show a UAC prompt. The default directory is `%LOCALAPPDATA%\Programs\WowRust` (customizable during setup).
3. Open **Settings** in WowRust to add your CurseForge API key and/or Wago Access Key if desired, then click **Scan Now** or **Check for Updates**. GitHub Releases and WoWInterface work with no key.

Uninstall from the Start Menu shortcut **Uninstall WowRust**, or from Windows **Settings > Apps**. That removes the program under `%LOCALAPPDATA%\Programs\WowRust`. Your library and API keys stay in `%LOCALAPPDATA%\WowRust`.

---

## Building from Source

### Prerequisites

- Windows 10/11 (x64)
- [Rust](https://rustup.rs/) `1.99+` (MSVC or LLVM-MinGW UCRT toolchain)
- *(Optional)* [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) for building the Windows installer

### Commands

CI quality gates (required on pull requests):

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Build the optimized release binary (`target\release\WowRust.exe`):

```powershell
cargo build --release
```

Compile the Windows installer (`packaging\dist\WowRust-Setup-<version>.exe`):

```powershell
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" .\packaging\wowrust.iss
```

---

## Creating a Release

The [Release workflow](.github/workflows/release.yml) runs on GitHub-hosted `windows-latest` runners. On a `v*` tag it tests, compiles `WowRust.exe`, builds the per-user Inno Setup installer (`WowRust-Setup-<version>.exe`), and attaches the installer, `WowRust.exe`, and `SHA256SUMS.txt` to the GitHub Release. Checksums are taken from those published files.

Code signing is a [SignPath Foundation](https://signpath.org/) scaffold. It runs only when the repository variable `SIGNPATH_ORGANIZATION_ID` and the repository secret `SIGNPATH_API_TOKEN` are both set. Otherwise the workflow logs that signing was skipped and publishes the unsigned build. No organization id or token is stored in the repo. Setup, the unsigned fallback, and the approver rules are in the [Code signing policy](CODE_SIGNING_POLICY.md).

Before tagging a release:

1. Update the version string consistently in:
   - `Cargo.toml` (`version`)
   - `build.rs` (`ProductVersion`, `FileVersion`)
   - `packaging/wowrust.iss` (`AppVersion`, `AppVerName`, `OutputBaseFilename`)
   - Provider User-Agents (`src/providers/curseforge.rs`, `github.rs`, `wago.rs`, `wowinterface.rs`)
2. Commit your changes, then create and push the tag:

```powershell
git tag v0.7.0
git push origin main --tags
```

---

## Disclaimer

WowRust is an independent open-source project and is not affiliated with, endorsed by, or associated with Blizzard Entertainment, CurseForge, Wago Addons, or WoWInterface.

## License

Licensed under the [MIT License](LICENSE).
