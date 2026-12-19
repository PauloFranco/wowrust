# Contributing to WowRust

Thanks for helping with WowRust. This is a Windows-only Rust desktop app. Please read the scope boundaries before opening a pull request.

## Prerequisites

- Windows 10/11 (x64)
- [Rust](https://rustup.rs/) `1.99+` (MSVC or LLVM-MinGW UCRT toolchain)
- Optional: [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) if you need to compile `packaging/wowrust.iss`

API keys are BYOK. GitHub Releases, WoWInterface, and TukUI/ElvUI work with no key. CurseForge uses a free user key from [console.curseforge.com](https://console.curseforge.com). Never commit keys or paste them into issues.

## Local checks

CI on `main` and pull requests runs the same gates. Run them before you push:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Release-shaped binary (optional):

```powershell
cargo build --release
```

Installer (optional, needs Inno Setup 6 and `target\release\WowRust.exe`):

```powershell
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" .\packaging\wowrust.iss
```

Do not commit anything under `packaging/dist/` or any `.exe`.

## Pull requests

1. Branch from `main`.
2. Keep the change focused. Match existing Rust, installer, and workflow style.
3. Run the local checks above.
4. Open a PR against `main`. Describe what changed and how you verified it.
5. Expect review from a maintainer. External PRs are not merged unreviewed.

Issue templates live in [`.github/ISSUE_TEMPLATE/`](.github/ISSUE_TEMPLATE/). Use **Bug report** or **Feature request** instead of a blank issue when they fit.

## Scope boundaries

In scope: the Windows desktop app, per-user installer, GitHub Actions, and the docs in this repository.

**Out of scope** (will be closed or rejected):

- macOS or Linux ports
- WeakAuras / Plater companion syncing
- Cloud sync or user accounts
- Custom user-authored themes
- A hosted CurseForge proxy (1.0 is BYOK-first)

Installer policy is **per-user only**: `{localappdata}\Programs\WowRust` and `PrivilegesRequired=lowest`. Do not add `PrivilegesRequiredOverridesAllowed` or an admin/machine install path.

## Releases and SignPath signing

Version strings must stay in lockstep:

- `Cargo.toml` (`version`)
- `build.rs` (`ProductVersion`, `FileVersion`)
- `packaging/wowrust.iss` (`AppVersion`, `AppVerName`, `OutputBaseFilename`)
- Provider User-Agents in `src/providers/`

The [Release workflow](.github/workflows/release.yml) runs on GitHub-hosted `windows-latest` runners for `v*` tags. It tests, builds `WowRust.exe`, compiles the per-user installer, optionally submits those files to SignPath, then publishes the **final** binaries and `SHA256SUMS.txt`.

Signing is skipped unless repository variable `SIGNPATH_ORGANIZATION_ID` and repository secret `SIGNPATH_API_TOKEN` are both set. Setup, roles, artifact scope, and the unsigned fallback are documented in the [Code signing policy](CODE_SIGNING_POLICY.md). Do not put organization ids, tokens, or other credentials in the tree.

After SignPath Foundation approval, a maintainer with MFA approves each signing request. Until then, published GitHub Release assets are unsigned.
