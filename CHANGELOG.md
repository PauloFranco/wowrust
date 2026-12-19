# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Per-user Inno Setup installer (`%LOCALAPPDATA%\Programs\WowRust`, `PrivilegesRequired=lowest`) so silent auto-updates do not show a UAC prompt.
- CI quality gates: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` on GitHub-hosted Windows runners.
- Guarded [SignPath Foundation](https://signpath.org) code-signing scaffold in the release workflow. Unsigned builds still succeed when SignPath is not configured.
- Repository hygiene: [Code signing policy](CODE_SIGNING_POLICY.md), contributing guide, security policy, changelog, and GitHub Issue Forms.

### Planned — v0.8.0 (Providers, Diagnostics & Windows Safety)

- Stronger provider diagnostics when fingerprint matching, API keys, or downloads fail.
- Windows safety hardening around extraction, path handling, and update staging.
- Provider coverage improvements that stay BYOK-first (GitHub Releases, WoWInterface, and TukUI/ElvUI remain key-free; CurseForge stays a user key from [console.curseforge.com](https://console.curseforge.com)).

### Planned — v0.9.0 (Day-1 UX, Manual Matching & Tray Value)

- First-run / day-1 setup so a new install reaches a useful library faster.
- Manual matching tools for addons that fingerprint matching cannot resolve.
- Tray and taskbar value: clearer update counts and actions without opening the main window.

### Planned — v1.0.0 (Public Launch)

- Public launch of the Windows desktop app.
- Per-user installer as the supported install path (UAC-free silent updates).
- SignPath Foundation Authenticode signing of `WowRust-Setup-<version>.exe` and `WowRust.exe` once the OSS application is approved.

### Out of scope

The following are **not** planned for these milestones and should not land in this tree:

- macOS or Linux ports
- WeakAuras / Plater companion syncing
- Cloud sync or user accounts
- Custom user-authored themes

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

[Unreleased]: https://github.com/PauloFranco/wowrust/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.7.0
[0.6.1]: https://github.com/PauloFranco/wowrust/releases/tag/v0.6.1
[0.6.0]: https://github.com/PauloFranco/wowrust/releases/tag/v0.6.0
[0.5.2]: https://github.com/PauloFranco/wowrust/releases/tag/v0.5.2
