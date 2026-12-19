# Code signing policy

**Pending SignPath Foundation application; current builds are unsigned.**

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

WowRust will use SignPath Foundation to Authenticode-sign Windows release artifacts after the OSS application is approved. Until then, GitHub Releases publish **unsigned** `WowRust-Setup-<version>.exe` and `WowRust.exe` builds. The release workflow still succeeds: it logs that signing was skipped and attaches SHA-256 checksums for the published files.

## Artifact scope

Only WowRust's own artifacts are eligible for signing:

- the per-user Inno Setup installer `WowRust-Setup-<version>.exe`
- the application binary `WowRust.exe`

Those files are built on **GitHub-hosted `windows-latest` runners** from Git version tags (`v*`) by [`.github/workflows/release.yml`](.github/workflows/release.yml). Unsigned copies are uploaded with `actions/upload-artifact@v4` and, when signing is configured, submitted to SignPath via `github-artifact-id`. No other binaries, third-party installers, or locally produced files are signed.

## Roles

Every role below requires multi-factor authentication on GitHub (and on SignPath, once the project is accepted).

| Role | Responsibility | Who |
| :--- | :--- | :--- |
| **Author / committer** | Trusted to modify source, build scripts, and CI in this repository | Repository maintainers |
| **PR reviewer** | Reviews every change that is not from a committer (pull requests) | Repository maintainers |
| **Manual signing approver** | Approves each SignPath signing request before a release is signed | Repository owners in SignPath |

Until SignPath Foundation accepts the project, the approver role is unused and published builds remain unsigned.

## Privacy and network behavior

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

WowRust makes **direct API calls only** to:

- GitHub
- WoWInterface
- TukUI / ElvUI
- optional user-supplied CurseForge and Wago endpoints, using keys the user pastes in Settings

There is **no telemetry**, **no hosted CurseForge proxy**, and **no user accounts or cloud sync**. API keys and the local library live in `%LOCALAPPDATA%\WowRust\wowrust.db` on the user's machine.

## Uninstallation

Uninstall from the Start Menu shortcut **Uninstall WowRust**, or from Windows **Settings > Apps** (Apps & Features). The Inno Setup uninstaller removes the program files under `%LOCALAPPDATA%\Programs\WowRust`. It does not delete your library or API keys in `%LOCALAPPDATA%\WowRust`.

## Unsigned fallback (current default)

Signing runs only when **both** of these are set on the GitHub repository:

| Name | Kind | Purpose |
| :--- | :--- | :--- |
| `SIGNPATH_ORGANIZATION_ID` | Repository **variable** | SignPath organization id |
| `SIGNPATH_API_TOKEN` | Repository **secret** | SignPath REST API token with submitter permission |

When signing is enabled, also set:

| Name | Kind | Purpose | Default if unset |
| :--- | :--- | :--- | :--- |
| `SIGNPATH_PROJECT_SLUG` | Repository **variable** | SignPath project slug | `wowrust` |
| `SIGNPATH_SIGNING_POLICY_SLUG` | Repository **variable** | SignPath signing policy slug | `release-signing` |

No organization id, token, or other credential is stored in this repository. If the organization id or API token is missing, the workflow prints that signing was skipped and publishes the unsigned binaries plus `SHA256SUMS.txt` for those files.

## SignPath Foundation OSS setup (maintainer)

1. Apply at [SignPath Foundation](https://signpath.org) for an open-source signing subscription.
2. Create a SignPath project for this repository, with an artifact configuration that covers `WowRust-Setup-<version>.exe` and `WowRust.exe`.
3. Require a **manual approver** on the release signing policy.
4. Install the SignPath GitHub App on the repository if SignPath asks for origin verification.
5. Set the GitHub repository variable `SIGNPATH_ORGANIZATION_ID` and the repository secret `SIGNPATH_API_TOKEN`. Optionally override `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG`.
6. Push a `v*` tag. All jobs leading up to signing stay on GitHub-hosted `windows-latest` runners. A maintainer with MFA then approves the signing request in SignPath.

`SHA256SUMS.txt` is always generated from the files that are actually attached to the GitHub Release (signed when signing ran, unsigned when it was skipped). Release notes include a **Code signing policy** link to this file.
