# Security policy

## Supported versions

| Version | Supported |
| :--- | :--- |
| 0.7.x | Yes |
| 0.6.x | No |
| 0.5.x | No |
| Builds from `main` newer than the latest tag | Best effort until the next tagged release |

WowRust is Windows-only. Use the latest GitHub Release installer when possible.

## Reporting a vulnerability

**Do not open a public GitHub issue for security bugs.**

Use GitHub's **privately report a vulnerability** flow on this repository (Security advisory). Include:

- WowRust version (`WowRust-Setup-<version>.exe` or `git` revision)
- Windows version
- What you expected vs what happened
- A minimal reproduction
- Whether any user data or API keys are involved

You should get an acknowledgement when a maintainer sees the report. We will tell you whether we accept it, when a fix is planned, and when a patched release is tagged. Please give us a reasonable window before public disclosure.

If GitHub private reporting is unavailable, open a brief public issue that **only** says a private channel is needed and does not include exploit details.

## Credential handling (BYOK-first)

WowRust does not ship API keys and does not run a hosted CurseForge proxy.

- GitHub Releases, WoWInterface, and TukUI/ElvUI work with no key.
- CurseForge uses a free user API key from [console.curseforge.com](https://console.curseforge.com).
- Wago uses an access key the user supplies.

Keys and the local library are stored only on the user's machine in `%LOCALAPPDATA%\WowRust\wowrust.db` (or loaded from `CURSEFORGE_API_KEY`, `WAGO_API_KEY`, `GITHUB_TOKEN`). Never commit secrets. Never paste keys into issues, PRs, or logs.

## Zip-Slip extraction protection

Addon zips are validated before extract. Entries that escape the target directory (`..`, absolute paths, drive prefixes, NUL), symlinks, and other unsafe paths are rejected. Installation replaces the addon folder in place and leaves WoW `WTF` settings alone. See `src/wow/installer.rs`.

## SHA-256 verification

GitHub Releases attach `SHA256SUMS.txt` for the published `WowRust-Setup-<version>.exe` and `WowRust.exe`. The built-in auto-updater hashes the downloaded installer and refuses to apply it when the digest does not match. Prefer those checksums over an unverified copy.

## Code signing

**Pending SignPath Foundation application; current builds are unsigned.**

The signing posture, artifact scope, MFA roles, privacy/network behavior, uninstallation, and unsigned fallback are in the [Code signing policy](CODE_SIGNING_POLICY.md). After SignPath Foundation approval, only installer and binary artifacts built on GitHub-hosted runners from `v*` tags are submitted for Authenticode signing. Until then, verify SHA-256 and prefer downloads from this repository's GitHub Releases.
