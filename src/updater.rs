//! Self-updating client for GitHub Releases with background download, SHA-256 verification,
//! startup auto-apply, and post-update cleanup that preserves user settings in `wowrust.db`.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use chrono::Utc;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::paths::AppPaths;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/PauloFranco/wowrust/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/PauloFranco/wowrust/releases";

static CLEANED_UP_ON_STARTUP: AtomicBool = AtomicBool::new(false);

pub fn mark_cleaned_up_on_startup() {
    CLEANED_UP_ON_STARTUP.store(true, Ordering::SeqCst);
}

pub fn was_cleaned_up_on_startup() -> bool {
    CLEANED_UP_ON_STARTUP.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingUpdate {
    pub version: String,
    pub installer_path: PathBuf,
    pub sha256: String,
    pub release_url: String,
    pub downloaded_at: String,
}

#[derive(Debug, Clone)]
pub enum AppUpdateEvent {
    Checking {
        manual: bool,
    },
    Downloading {
        version: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Ready {
        update: PendingUpdate,
        manual: bool,
    },
    UpToDate {
        current_version: String,
        manual: bool,
    },
    Error {
        message: String,
        manual: bool,
    },
}

#[derive(Debug, Clone)]
pub enum StartupUpdateOutcome {
    Continue,
    CleanedUpAfterUpdate,
    InstallerLaunchedExit,
    LaunchDeclinedContinue,
}

#[derive(Debug, Deserialize)]
struct GitHubReleasePayload {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAssetPayload>,
}

#[derive(Debug, Deserialize)]
struct GitHubAssetPayload {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn normalize_version_str(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('+')
        .next()?
        .trim();
    if cleaned.is_empty() {
        return None;
    }

    let (core, pre) = match cleaned.split_once('-') {
        Some((c, p)) => {
            let p = p.trim();
            (
                c,
                if p.is_empty() {
                    None
                } else {
                    Some(p.to_string())
                },
            )
        }
        None => (cleaned, None),
    };

    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next()?.parse().ok()?;
    let patch: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }

    Some((major, minor, patch, pre))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let Some((cmaj, cmin, cpat, cpre)) = parse_semver(current) else {
        return false;
    };
    let Some((nmaj, nmin, npat, npre)) = parse_semver(candidate) else {
        return false;
    };

    match (nmaj, nmin, npat).cmp(&(cmaj, cmin, cpat)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (cpre, npre) {
            (Some(_), None) => true,
            (Some(c), Some(n)) => n > c,
            _ => false,
        },
    }
}

pub fn pending_meta_path(paths: &AppPaths) -> PathBuf {
    paths.updates_dir.join("pending.json")
}

fn read_pending_meta(paths: &AppPaths) -> Option<PendingUpdate> {
    let meta_path = pending_meta_path(paths);
    let raw = fs::read_to_string(meta_path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_pending_meta(paths: &AppPaths, pending: &PendingUpdate) -> std::io::Result<()> {
    fs::create_dir_all(&paths.updates_dir)?;
    let dest = pending_meta_path(paths);
    let part = paths.updates_dir.join("pending.json.part");
    let json = serde_json::to_vec_pretty(pending)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    fs::write(&part, json)?;
    if dest.exists() {
        let _ = fs::remove_file(&dest);
    }
    fs::rename(part, dest)?;
    Ok(())
}

pub fn load_valid_pending_update(paths: &AppPaths) -> Option<PendingUpdate> {
    let pending = read_pending_meta(paths)?;
    if !is_newer_version(CURRENT_VERSION, &pending.version) {
        return None;
    }
    if !pending.installer_path.is_file() {
        return None;
    }
    let actual_hash = sha256_file(&pending.installer_path).ok()?;
    if !actual_hash.eq_ignore_ascii_case(pending.sha256.trim()) {
        return None;
    }
    Some(pending)
}

/// Cleans staged installer payloads, temporary extraction files, and very old cached artwork
/// without ever touching `wowrust.db`, installed addons, or user preferences.
pub fn cleanup_after_update(paths: &AppPaths) -> usize {
    let mut removed = 0usize;
    removed += clear_directory_contents(&paths.updates_dir);
    removed += clear_directory_contents(&paths.tmp_dir);
    removed += prune_old_files(&paths.image_cache_dir, Duration::from_secs(30 * 24 * 3600));
    removed
}

/// Cleans incomplete `.part` downloads, orphaned installer binaries not referenced by a valid
/// pending update, and old files in `tmp_dir` older than 24 hours.
pub fn cleanup_stale_files(paths: &AppPaths) {
    if let Some(pending) = read_pending_meta(paths)
        && !is_newer_version(CURRENT_VERSION, &pending.version)
    {
        let _ = cleanup_after_update(paths);
        return;
    }

    let active_installer = load_valid_pending_update(paths).map(|p| p.installer_path);
    if let Ok(entries) = fs::read_dir(&paths.updates_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name().and_then(|n| n.to_str()) == Some("pending.json") {
                if active_installer.is_none() {
                    let _ = fs::remove_file(&p);
                }
                continue;
            }
            if active_installer.as_ref() == Some(&p) {
                continue;
            }
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }

    let _ = prune_old_files(&paths.tmp_dir, Duration::from_secs(24 * 3600));
}

fn clear_directory_contents(dir: &Path) -> usize {
    let mut removed = 0usize;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let ok = if p.is_dir() {
            fs::remove_dir_all(&p).is_ok()
        } else {
            fs::remove_file(&p).is_ok()
        };
        if ok {
            removed += 1;
        }
    }
    removed
}

fn prune_old_files(dir: &Path, max_age: Duration) -> usize {
    let mut removed = 0usize;
    let now = SystemTime::now();
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age >= max_age {
            let ok = if p.is_dir() {
                fs::remove_dir_all(&p).is_ok()
            } else {
                fs::remove_file(&p).is_ok()
            };
            if ok {
                removed += 1;
            }
        }
    }
    removed
}

pub fn handle_startup_update(
    paths: &AppPaths,
    release_mutex: impl FnOnce(),
    reacquire_mutex: impl FnOnce(),
) -> StartupUpdateOutcome {
    let has_updated_flag = std::env::args().any(|arg| arg == "--updated");

    if let Some(pending) = read_pending_meta(paths) {
        if !is_newer_version(CURRENT_VERSION, &pending.version) {
            let _ = cleanup_after_update(paths);
            mark_cleaned_up_on_startup();
            return StartupUpdateOutcome::CleanedUpAfterUpdate;
        }

        if let Some(valid) = load_valid_pending_update(paths) {
            release_mutex();
            match launch_staged_installer(&valid) {
                Ok(()) => return StartupUpdateOutcome::InstallerLaunchedExit,
                Err(_) => {
                    reacquire_mutex();
                    return StartupUpdateOutcome::LaunchDeclinedContinue;
                }
            }
        } else {
            let _ = clear_directory_contents(&paths.updates_dir);
        }
    }

    if has_updated_flag {
        let _ = cleanup_after_update(paths);
        mark_cleaned_up_on_startup();
        StartupUpdateOutcome::CleanedUpAfterUpdate
    } else {
        cleanup_stale_files(paths);
        StartupUpdateOutcome::Continue
    }
}

pub async fn check_and_stage_update_with_progress<F>(
    paths: AppPaths,
    github_token: Option<String>,
    manual: bool,
    mut on_event: F,
) where
    F: FnMut(AppUpdateEvent),
{
    on_event(AppUpdateEvent::Checking { manual });

    let client = match build_github_client(github_token.as_deref()) {
        Ok(c) => c,
        Err(err) => {
            on_event(AppUpdateEvent::Error {
                message: err,
                manual,
            });
            return;
        }
    };

    let resp = match client.get(RELEASES_API_URL).send().await {
        Ok(r) => r,
        Err(err) => {
            on_event(AppUpdateEvent::Error {
                message: format!("Network error contacting GitHub: {err}"),
                manual,
            });
            return;
        }
    };

    if resp.status() == StatusCode::NOT_FOUND {
        on_event(AppUpdateEvent::UpToDate {
            current_version: CURRENT_VERSION.to_string(),
            manual,
        });
        return;
    }

    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        on_event(AppUpdateEvent::Error {
            message: format!("GitHub API error {code}: {}", body.trim()),
            manual,
        });
        return;
    }

    let release: GitHubReleasePayload = match resp.json().await {
        Ok(r) => r,
        Err(err) => {
            on_event(AppUpdateEvent::Error {
                message: format!("Invalid GitHub release payload: {err}"),
                manual,
            });
            return;
        }
    };

    if release.draft || release.prerelease {
        on_event(AppUpdateEvent::UpToDate {
            current_version: CURRENT_VERSION.to_string(),
            manual,
        });
        return;
    }

    let latest_clean = normalize_version_str(&release.tag_name);
    if !is_newer_version(CURRENT_VERSION, &latest_clean) {
        on_event(AppUpdateEvent::UpToDate {
            current_version: CURRENT_VERSION.to_string(),
            manual,
        });
        return;
    }

    if let Some(existing) = load_valid_pending_update(&paths)
        && normalize_version_str(&existing.version) == latest_clean
    {
        on_event(AppUpdateEvent::Ready {
            update: existing,
            manual,
        });
        return;
    }

    let Some(installer_asset) = select_installer_asset(&release.assets) else {
        on_event(AppUpdateEvent::Error {
            message: format!(
                "Release v{latest_clean} does not include a Windows setup installer yet."
            ),
            manual,
        });
        return;
    };

    let expected_sha = fetch_expected_sha256(&client, &release.assets, &installer_asset.name).await;

    if let Err(err) = fs::create_dir_all(&paths.updates_dir) {
        on_event(AppUpdateEvent::Error {
            message: format!("Could not prepare updates directory: {err}"),
            manual,
        });
        return;
    }

    let part_path = paths
        .updates_dir
        .join(format!("{}.part", installer_asset.name));
    let dest_path = paths.updates_dir.join(&installer_asset.name);

    let mut dl_resp = match client
        .get(&installer_asset.browser_download_url)
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            on_event(AppUpdateEvent::Error {
                message: format!("Failed downloading v{latest_clean}: {err}"),
                manual,
            });
            return;
        }
    };

    if !dl_resp.status().is_success() {
        on_event(AppUpdateEvent::Error {
            message: format!("Installer download failed with HTTP {}", dl_resp.status()),
            manual,
        });
        return;
    }

    let total = dl_resp
        .content_length()
        .or_else(|| (installer_asset.size > 0).then_some(installer_asset.size));

    let mut file = match File::create(&part_path) {
        Ok(f) => f,
        Err(err) => {
            on_event(AppUpdateEvent::Error {
                message: format!("Failed creating staged installer file: {err}"),
                manual,
            });
            return;
        }
    };

    let mut downloaded = 0u64;
    let mut last_reported = 0u64;
    on_event(AppUpdateEvent::Downloading {
        version: latest_clean.clone(),
        downloaded: 0,
        total,
    });

    loop {
        match dl_resp.chunk().await {
            Ok(Some(chunk)) => {
                if let Err(err) = file.write_all(&chunk) {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    on_event(AppUpdateEvent::Error {
                        message: format!("Failed writing installer chunk: {err}"),
                        manual,
                    });
                    return;
                }
                downloaded += chunk.len() as u64;
                if downloaded.saturating_sub(last_reported) >= 128 * 1024 {
                    last_reported = downloaded;
                    on_event(AppUpdateEvent::Downloading {
                        version: latest_clean.clone(),
                        downloaded,
                        total,
                    });
                }
            }
            Ok(None) => break,
            Err(err) => {
                drop(file);
                let _ = fs::remove_file(&part_path);
                on_event(AppUpdateEvent::Error {
                    message: format!("Download interrupted: {err}"),
                    manual,
                });
                return;
            }
        }
    }

    if let Err(err) = file.flush() {
        drop(file);
        let _ = fs::remove_file(&part_path);
        on_event(AppUpdateEvent::Error {
            message: format!("Failed flushing installer file: {err}"),
            manual,
        });
        return;
    }
    drop(file);

    on_event(AppUpdateEvent::Downloading {
        version: latest_clean.clone(),
        downloaded,
        total: total.or(Some(downloaded)),
    });

    let actual_sha = match sha256_file(&part_path) {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_file(&part_path);
            on_event(AppUpdateEvent::Error {
                message: format!("Failed verifying installer checksum: {err}"),
                manual,
            });
            return;
        }
    };

    if let Some(ref exp) = expected_sha
        && !actual_sha.eq_ignore_ascii_case(exp)
    {
        let _ = fs::remove_file(&part_path);
        on_event(AppUpdateEvent::Error {
            message: "Downloaded installer checksum did not match SHA256SUMS.txt.".to_string(),
            manual,
        });
        return;
    }

    // Remove older staged installers before renaming the newly verified one into place.
    if let Ok(entries) = fs::read_dir(&paths.updates_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p != part_path && p.extension().and_then(|e| e.to_str()) == Some("exe") {
                let _ = fs::remove_file(&p);
            }
        }
    }

    if dest_path.exists() {
        let _ = fs::remove_file(&dest_path);
    }
    if let Err(err) = fs::rename(&part_path, &dest_path) {
        let _ = fs::remove_file(&part_path);
        on_event(AppUpdateEvent::Error {
            message: format!("Failed finalizing staged installer: {err}"),
            manual,
        });
        return;
    }

    let pending = PendingUpdate {
        version: latest_clean,
        installer_path: dest_path,
        sha256: actual_sha,
        release_url: release.html_url,
        downloaded_at: Utc::now().to_rfc3339(),
    };

    if let Err(err) = save_pending_meta(&paths, &pending) {
        on_event(AppUpdateEvent::Error {
            message: format!("Failed saving update metadata: {err}"),
            manual,
        });
        return;
    }

    on_event(AppUpdateEvent::Ready {
        update: pending,
        manual,
    });
}

fn build_github_client(token: Option<&str>) -> Result<reqwest::Client, String> {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::ACCEPT,
        reqwest::header::HeaderValue::from_static("application/vnd.github+json"),
    );
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(val) = reqwest::header::HeaderValue::from_str(&format!("Bearer {tok}"))
    {
        headers.insert(reqwest::header::AUTHORIZATION, val);
    }

    reqwest::Client::builder()
        .user_agent(concat!("WowRust/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .default_headers(headers)
        .build()
        .map_err(|e| format!("Failed initializing HTTP client: {e}"))
}

fn select_installer_asset(assets: &[GitHubAssetPayload]) -> Option<&GitHubAssetPayload> {
    assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.starts_with("wowrust-setup-") && low.ends_with(".exe")
        })
        .or_else(|| {
            assets.iter().find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.contains("setup") && low.ends_with(".exe")
            })
        })
}

async fn fetch_expected_sha256(
    client: &reqwest::Client,
    assets: &[GitHubAssetPayload],
    installer_name: &str,
) -> Option<String> {
    let sums_asset = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))?;
    let resp = client
        .get(&sums_asset.browser_download_url)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    parse_sha256sums(&body, installer_name)
}

pub fn parse_sha256sums(content: &str, filename: &str) -> Option<String> {
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name.eq_ignore_ascii_case(filename)
                || Path::new(name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(filename)))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn launch_staged_installer(pending: &PendingUpdate) -> Result<(), String> {
    if !pending.installer_path.is_file() {
        return Err("Staged installer binary no longer exists.".to_string());
    }
    let actual_hash = sha256_file(&pending.installer_path)
        .map_err(|e| format!("Could not read staged installer: {e}"))?;
    if !actual_hash.eq_ignore_ascii_case(pending.sha256.trim()) {
        return Err("Staged installer failed SHA-256 verification.".to_string());
    }

    let mut args =
        "/SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /FORCECLOSEAPPLICATIONS /SP-"
            .to_string();

    if let Ok(exe_path) = std::env::current_exe()
        && let Some(parent) = exe_path.parent()
    {
        let parent_str = parent.to_string_lossy();
        let low = parent_str.to_ascii_lowercase();
        if !low.contains("\\target\\") && !low.contains("/target/") {
            args.push_str(&format!(" /DIR=\"{}\"", parent_str.replace('"', "")));
        }
    }

    #[cfg(windows)]
    {
        use std::ptr::null_mut;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let to_wide =
            |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };

        let verb = to_wide("open");
        let file = to_wide(&pending.installer_path.to_string_lossy());
        let params = to_wide(&args);
        let dir_str = pending
            .installer_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = to_wide(&dir_str);

        let res = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                if dir_str.is_empty() {
                    std::ptr::null()
                } else {
                    dir.as_ptr()
                },
                SW_SHOWNORMAL,
            )
        };

        if (res as isize) > 32 {
            Ok(())
        } else {
            Err(format!(
                "Windows refused to launch the update installer (code {}).",
                res as isize
            ))
        }
    }

    #[cfg(not(windows))]
    {
        let _ = args;
        Err("In-app installer updates are supported on Windows only.".to_string())
    }
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

struct Sha256 {
    state: [u32; 8],
    bit_len: u64,
    buffer: [u8; 64],
    buf_len: usize,
}

impl Sha256 {
    const H0: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: Self::H0,
            bit_len: 0,
            buffer: [0u8; 64],
            buf_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.bit_len = self
            .bit_len
            .wrapping_add((data.len() as u64).wrapping_mul(8));

        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = data.len().min(need);
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buffer;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }

        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.state, &block);
            data = &data[64..];
        }

        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.bit_len;
        let mut pad = [0u8; 128];
        pad[0] = 0x80;

        let rem = self.buf_len;
        let pad_len = if rem < 56 { 56 - rem } else { 120 - rem };

        let mut total = [0u8; 136];
        total[..pad_len].copy_from_slice(&pad[..pad_len]);
        total[pad_len..pad_len + 8].copy_from_slice(&bit_len.to_be_bytes());

        let tail_len = pad_len + 8;
        self.buffer[self.buf_len..self.buf_len + (64 - self.buf_len).min(tail_len)]
            .copy_from_slice(&total[..(64 - self.buf_len).min(tail_len)]);
        let first_consumed = (64 - self.buf_len).min(tail_len);
        let block = self.buffer;
        Self::compress(&mut self.state, &block);

        if tail_len > first_consumed {
            let mut block2 = [0u8; 64];
            block2.copy_from_slice(&total[first_consumed..first_consumed + 64]);
            Self::compress(&mut self.state, &block2);
        }

        let mut out = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write;
            let _ = write!(out, "{word:08x}");
        }
        out
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for (&k, &w_i) in Self::K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(w_i);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("wowrust_{label}_{nanos}"))
    }

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_newer_version("0.5.2", "v0.6.0"));
        assert!(is_newer_version("0.6.0", "0.6.1"));
        assert!(is_newer_version("0.6.0-beta.1", "0.6.0"));
        assert!(!is_newer_version("0.6.0", "v0.6.0"));
        assert!(!is_newer_version("0.6.1", "0.6.0"));
        assert!(!is_newer_version("0.6.0", "0.6.0-rc.1"));
    }

    fn sha256_bytes(data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(data);
        hasher.finalize_hex()
    }

    #[test]
    fn computes_nist_sha256_and_parses_checksums_file() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let sums = "\
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  WowRust-Setup-0.6.0.exe\n\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  WowRust.exe\n";
        assert_eq!(
            parse_sha256sums(sums, "WowRust-Setup-0.6.0.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }

    #[test]
    fn post_update_cleanup_removes_staged_files_and_preserves_db_and_cache() {
        let root = unique_temp_dir("updater_cleanup");
        let paths = AppPaths::from_data_dir(root.clone()).expect("temp AppPaths");

        fs::write(&paths.db_path, b"sqlite-user-settings").expect("write db");
        let cached_file = paths.image_cache_dir.join("icon.png");
        fs::write(&cached_file, b"keep-cache").expect("write cache");

        fs::write(paths.updates_dir.join("WowRust-Setup-0.6.0.exe"), b"exe").expect("write exe");
        fs::write(paths.updates_dir.join("pending.json"), b"{}").expect("write pending");
        fs::write(paths.updates_dir.join("stale.part"), b"part").expect("write part");
        fs::write(paths.tmp_dir.join("extract.tmp"), b"tmp").expect("write tmp");

        let removed = cleanup_after_update(&paths);
        assert!(removed >= 4);
        assert!(!paths.updates_dir.join("WowRust-Setup-0.6.0.exe").exists());
        assert!(!paths.updates_dir.join("pending.json").exists());
        assert!(!paths.updates_dir.join("stale.part").exists());
        assert!(!paths.tmp_dir.join("extract.tmp").exists());

        assert_eq!(
            fs::read(&paths.db_path).expect("read db"),
            b"sqlite-user-settings"
        );
        assert!(cached_file.is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
