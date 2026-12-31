# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Planned — v1.0.0 (Public Launch)

- Public 1.0 launch of the Windows desktop app on the per-user installer path (`%LOCALAPPDATA%\Programs\WowRust`, `PrivilegesRequired=lowest`, UAC-free silent auto-updates).
- Clean-machine Windows 10/11 soak-test verification pass (zero dev tools installed, SmartScreen/UAC check, fresh zero-key user journey, `Wow.exe` running warning, rolling log file inspection).

### Out of scope

The following are **not** planned for v1.0.0 and should not land in this tree:

- macOS or Linux ports
- WeakAuras / Plater companion syncing
- Cloud sync or user accounts
- Custom user-authored themes

## [0.9.1] - 2026-12-31

### Fixed

- **Battle.net unplayable-install from NTFS ACLs:** Addon zip extraction now stages inside `Interface\AddOns` (`.wowrust_stage_*`) instead of `%TEMP%`, so extracted folders and files inherit AddOns' `BUILTIN\Users` DACL. Same-volume rename no longer preserves `%TEMP%`'s restrictive ACL, and Battle.net no longer marks WoW unplayable after an install or update. Previously affected addon folders can be repaired with one Battle.net **Scan & Repair**, or by reinstalling those addons in WowRust.
- **Crash leftover recovery:** Dead-PID `.wowrust_stage_*` directories are pruned; dead-PID `.wowrust_txn_*` backups restore missing addon folders before the txn dir is removed, and are left in place if restore fails.
- **Scanner coverage:** Addon scanning ignores `.wowrust_stage_*` and `.wowrust_txn_*` even when they contain `.toc` files.

## [0.9.0] - 2026-12-19

A major release bringing WowRust to 1.0 release-candidate quality with free zero-key providers, first-run onboarding, manual provider matching, tray background updates, addon profiles, rolling diagnostics logs, and Windows in-game safety.

### New Providers, Matching & URL Installs

- **Free TukUI / ElvUI provider:** Browse, install, and update ElvUI, TukUI, and TukUI catalog addons via `https://api.tukui.org/v1/` across Retail, Classic, Classic Era, Forever, Anniversary, and Titan Reforged — no API key required.
- **Match / Link Provider:** Manually link any unmatched local addon folder to CurseForge, GitHub Releases, WoWInterface, or TukUI/ElvUI directly from its card or details page.
- **Switch Provider:** Re-link an already matched addon to another source in a few clicks (for example, switching a CurseForge "Manual Download" addon over to its GitHub Releases repository for automatic updates).
- **Install from URL modal:** Paste a GitHub repository, WoWInterface, CurseForge, or TukUI/ElvUI link with live provider detection to install any addon directly.
- **Required dependency resolution:** Automatically detects `.toc` `RequiredDeps` and CurseForge required relations during installs/updates, resolving missing CurseForge dependencies safely (with cycle and depth guards) or listing unresolved requirements clearly.
- **HTTP 429 rate-limit handling:** Shared `Retry-After` parsing and bounded backoff across all five providers (`CurseForge`, `Wago`, `WoWInterface`, `GitHub`, `TukUI`) with clear wait-time errors instead of silent skips.

### Day-1 Experience, Tray & Offline Support

- **Guided First-Run Onboarding (BYOK-first):** Walks new users through auto-detected WoW clients, highlights everything that works free out of the box (**GitHub Releases**, **WoWInterface**, and **TukUI / ElvUI**), and explains how to optionally add a free CurseForge API key (`console.curseforge.com`) or Wago Access Key without making keys feel mandatory.
- **Periodic background update checks & Windows notifications:** Configure automatic update checks while running in the system tray (`Off`, `1h`, `4h`, `12h`) with optional Windows toast notifications when new updates arrive.
- **Start with Windows:** Clean per-user toggle in Settings (`HKCU\...\Run`, no administrator privileges required).
- **Export / Import Addon Profiles (JSON):** Export your active WoW installation's tracked addons to a portable JSON profile and import it on another PC or fresh setup.
- **Graceful Offline Mode:** Detects unreachable network errors (separate from API key or rate-limit errors), displays an **Offline Mode** banner with a **Retry Connection** button in the sidebar, and auto-recovers when connectivity returns.

### Windows Safety, Custom Folders & Diagnostics

- **Per-user installer (no UAC prompts):** Installer now defaults to `%LOCALAPPDATA%\Programs\WowRust` with `PrivilegesRequired=lowest` so silent auto-updates never trigger a UAC prompt.
- **Custom WoW Folder Management:** Add, browse, and remove custom WoW installation paths in Settings — supporting custom drives, symlinks, portable installs, and private/custom clients alongside `.build.info` auto-detection.
- **In-Game Safety (`/reload` banner & locked-file rollback):** Detects running `Wow.exe` / `WowClassic.exe` processes to show a non-blocking `/reload` reminder, and uses transactional rename-swap extraction with short retries and automatic rollback so locked Windows files never leave half-written or corrupt addon folders.
- **Rolling diagnostic logs & crash capture:** Writes daily/size-rotated logs to `%LOCALAPPDATA%\WowRust\logs\` with a global panic hook that flushes crash backtraces before exit, plus an **Open Logs Folder** button in Settings.

### Under the Hood

- Single source of truth for app versioning (`CARGO_PKG_VERSION`) across Windows binary metadata and all provider User-Agent headers.
- Modularized workflow (`src/ops/*`) and UI view (`src/ui/views/*`) architecture with zero compiler/clippy warnings and 97 passing unit tests.
- Enforced `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in CI, plus added `CONTRIBUTING.md`, `SECURITY.md`, `CODE_SIGNING_POLICY.md`, and GitHub Issue Forms.

## [0.7.0] - 2026-12-15

### Visual Overhaul & Polish

- **Warcraft III & Painted Stone/Wood UI overhaul:** Textured dark weathered wood addon cards, forged stone framing, and carved recessed-slot 9-slice Warcraft III buttons.
- **High-contrast badges:** Upgraded provider and status badges to meet crisp WCAG AAA readability against dark surfaces.
- **Updated screenshots:** Refreshed README gallery showcasing Midnight cards, WoW: Forever emerald theme, and compact rows layout.

## [0.6.1] - 2026-12-14

### Added

- **On-demand browser download watcher for CurseForge manual updates:** When a CurseForge addon blocks third-party API distribution, clicking **Download** opens its direct file page and watches your Windows Downloads folder to extract and install the zip automatically as soon as your browser finishes saving it.

## [0.6.0] - 2026-12-14

### Added

- **Built-in GitHub Releases auto-updater:** Automatically checks GitHub Releases on launch, downloads verified installers in the background with SHA-256 verification against `SHA256SUMS.txt`, shows a one-click restart badge, and stages updates cleanly on next launch.
- **Post-update cleanup:** Automatically cleans up temporary installer files without touching your local library or API keys (`%LOCALAPPDATA%\WowRust\wowrust.db`).

## [0.5.2] - 2026-12-14

### Added

- **Initial public release:** Lightweight native Windows desktop World of Warcraft addon manager built in pure Rust + GPU-accelerated Iced UI.
- **Multi-provider support:** CurseForge MurmurHash2 fingerprint matching, Wago Addons, WoWInterface, and GitHub Releases.
- **Core features:** Automatic WoW client detection via `.build.info`, Zip-Slip-safe addon extraction, Cards & Rows layouts, live Blizzard client icon extraction, and Windows tray + taskbar update badges.

[Unreleased]: https://github.com/PauloFranco/wowrust/compare/v0.9.1...HEAD
[0.9.1]: https://github.com/PauloFranco/wowrust/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.9.0
[0.7.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.7.0
[0.6.1]: https://github.com/PauloFranco/wowrust/releases/tag/v0.6.1
[0.6.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.6.0
[0.5.2]: https://github.com/PauloFranco/wowrust/releases/tag/v0.5.2
