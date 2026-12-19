# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Planned — v1.0.0 (Public Launch)

- Public launch of the Windows desktop app on the per-user installer path (`%LOCALAPPDATA%\Programs\WowRust`, `PrivilegesRequired=lowest`, UAC-free silent auto-updates).
- SignPath Foundation Authenticode signing of `WowRust-Setup-<version>.exe` and `WowRust.exe` once the OSS application is approved (`SIGNPATH_ORGANIZATION_ID` + `SIGNPATH_API_TOKEN` configured).
- Clean-machine Windows 10/11 soak-test verification pass (zero dev tools installed, SmartScreen/UAC check, fresh zero-key user journey, `Wow.exe` running warning, rolling log file inspection).

### Out of scope

The following are **not** planned for v1.0.0 and should not land in this tree:

- macOS or Linux ports
- WeakAuras / Plater companion syncing
- Cloud sync or user accounts
- Custom user-authored themes

## [0.9.0] - 2026-12-19

Includes all **v0.8.0** (Foundation, Providers, Diagnostics & Windows Safety) and **v0.9.0** (Day-1 UX, Manual Matching & Tray Value) 1.0-readiness milestones.

### Added — Foundation & Repo Hygiene (Wave 1)

- Per-user Inno Setup installer (`%LOCALAPPDATA%\Programs\WowRust`, `PrivilegesRequired=lowest`, no admin override flag) for silent, UAC-free auto-updates.
- CI quality gates enforcing `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` on GitHub-hosted `windows-latest` runners.
- Guarded [SignPath Foundation](https://signpath.org) code-signing scaffold in [`.github/workflows/release.yml`](.github/workflows/release.yml) (`actions/upload-artifact@v4` + `SignPath/github-action-submit-signing-request@v3.3`), cleanly skipping when `SIGNPATH_ORGANIZATION_ID` or `SIGNPATH_API_TOKEN` is unset.
- Repository hygiene docs and forms: [Code signing policy](CODE_SIGNING_POLICY.md), [Contributing guide](CONTRIBUTING.md), [Security policy](SECURITY.md), Changelog, and GitHub Issue Forms.

### Added — Providers, Diagnostics & Windows Safety (v0.8.0 / Wave 2)

- **TukUI / ElvUI first-class free provider** (`https://api.tukui.org/v1/`) covering Retail, Classic, Classic Era, Forever, Anniversary, and Titan Reforged with zero API keys required.
- **HTTP 429 / `Retry-After` rate-limit handling** across all five providers (`CurseForge`, `Wago`, `WoWInterface`, `GitHub`, `TukUI`) with bounded backoff for short delays and clear rate-limit error surfacing.
- **Required dependency resolution** parsing `.toc` `RequiredDeps` / `Dependencies` and CurseForge required relations (`relationType == 3`) with cycle and max-depth guards.
- **Rolling file logging & panic hook** writing daily/size-rotated diagnostic logs to `%LOCALAPPDATA%\WowRust\logs\` with automatic retention pruning, full panic/backtrace capture before exit, and an **Open Logs Folder** button in Settings.
- **Custom WoW Folder Management** in Settings (Add / Browse / Remove custom paths for custom drives, symlinks, portable installs, and private/custom clients alongside `.build.info` auto-detection).
- **Windows In-Game & Locked-File Safety**: native Win32 `Wow.exe` / `WowClassic.exe` process detection with a non-blocking `/reload` warning banner, plus transactional rename-swap extraction with retry and rollback so locked files never leave corrupt addon folders.

### Added — Day-1 UX, Manual Matching & Tray Value (v0.9.0 / Wave 3)

- **Match / Link Provider** modal on unmatched addon cards and details (link local folders to CurseForge, GitHub Releases, WoWInterface, or TukUI/ElvUI).
- **Switch Provider** modal on matched addons (including one-click switching CurseForge Manual Download addons to GitHub Releases, WoWInterface, or TukUI/ElvUI).
- **Install from URL** unified modal with live parsed-provider preview supporting GitHub repo, WoWInterface, CurseForge, and TukUI/ElvUI URLs.
- **Guided First-Run Onboarding (BYOK-first)**: auto-detected WoW clients, free zero-key providers highlighted (`GitHub Releases`, `WoWInterface`, `TukUI / ElvUI`), and direct link to [`console.curseforge.com`](https://console.curseforge.com) plus optional Wago Access Key guidance without making keys feel mandatory.
- **Periodic Background Update Checks & Windows Notifications**: configurable tray check interval (`Off`, `1h`, `4h`, `12h`) with optional Windows toast notifications when new updates arrive.
- **Start with Windows** toggle in Settings using a clean per-user `HKCU\...\Run` entry (no admin privileges required).
- **Export / Import Addon Profile (JSON)** (`AddonProfile` v1) in Settings for PC migration and sharing.
- **Graceful Offline-Mode Detection & Banner**: distinguishes unreachable network errors from auth/rate-limit errors, displays an Offline Mode indicator with Retry in the sidebar, and auto-recovers on the next successful request.

### Changed

- Unified app version to `env!("CARGO_PKG_VERSION")` across `build.rs` and all provider User-Agents.
- Eliminated all dead-code and clippy warnings across the codebase (0 warnings under `-D warnings`).
- Refactored monolithic `src/ops.rs` into `src/ops/{catalog,install,matching,mod,profile,scan,update,watch}.rs` and `src/ui/app.rs` into cohesive `src/ui/views/*.rs` modules.

## [0.7.0] - 2026-12-15

### Changed

- Warcraft III UI overhaul: textured dark weathered wood addon cards, forged stone framing, and carved recessed-slot 9-slice buttons.
- High-contrast provider and status badges.
- Updated Midnight, Forever, and compact-rows screenshots.

## [0.6.1] - 2026-12-14

### Added

- On-demand browser download watcher for CurseForge addons that block third-party API distribution: open the file page, watch Downloads, then extract and install the zip when the browser finishes saving it.

## [0.6.0] - 2026-12-14

### Added

- Built-in GitHub Releases auto-updater: background download, SHA-256 verification against `SHA256SUMS.txt`, one-click restart badge, and staged apply on the next launch.
- Post-update cleanup of temporary installer files without touching `%LOCALAPPDATA%\WowRust\wowrust.db`.

## [0.5.2] - 2026-12-14

### Added

- Initial public tree: native Windows desktop addon manager in Rust + Iced.
- CurseForge, Wago, WoWInterface, and GitHub Releases providers.
- Automatic WoW client detection, Zip-Slip-safe extraction, cards/rows UI, tray and taskbar badges.
- GitHub Actions CI and tagged Windows installer releases.

[Unreleased]: https://github.com/PauloFranco/wowrust/compare/v0.9.0...HEAD
[0.9.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.9.0
[0.7.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.7.0
[0.6.1]: https://github.com/PauloFranco/wowrust/releases/tag/v0.6.1
[0.6.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.6.0
[0.5.2]: https://github.com/PauloFranco/wowrust/releases/tag/v0.5.2
