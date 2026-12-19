//! Manual browser download launch and OS Downloads-folder watcher for third-party-restricted addons.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::db::{Database, InstalledAddon};
use crate::ops::install::{FinalizeInstallInput, finalize_installed_addon};
use crate::ops::{AddonTransferStage, AppSnapshot, resolve_latest_file};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::{ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile};
use crate::wow::installer;

#[derive(Debug, Clone)]
pub struct ManualDownloadRequest {
    pub paths: AppPaths,
    pub installation_id: i64,
    pub existing_addon_id: Option<i64>,
    pub provider: String,
    pub external_id: String,
    pub channel: ReleaseChannel,
    pub cancel_flag: Arc<AtomicBool>,
}

pub async fn manual_download_and_install_with_progress<F>(
    req: ManualDownloadRequest,
    mut on_progress: F,
) -> Result<AppSnapshot, String>
where
    F: FnMut(AddonTransferStage),
{
    let ManualDownloadRequest {
        paths,
        installation_id,
        existing_addon_id,
        provider,
        external_id,
        channel,
        cancel_flag,
    } = req;

    on_progress(AddonTransferStage::Preparing);
    let provider = ProviderKind::from_str_lossy(&provider).as_str().to_string();
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;

    let existing = match existing_addon_id {
        Some(id) => Some(db.get_addon(id).map_err(|e| e.to_string())?),
        None => db
            .list_addons(installation_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|a| {
                a.provider == provider && a.external_id.as_deref() == Some(external_id.as_str())
            }),
    };

    let client = CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;
    let remote = client
        .get_addon(&external_id)
        .await
        .map_err(|e| e.to_string())?;
    let file = resolve_latest_file(
        &client,
        &remote,
        installation.curseforge_game_version_type_id,
        channel,
    )
    .await
    .ok_or_else(|| {
        format!(
            "No compatible {} file found on CurseForge for {}.",
            channel.label(),
            remote.name
        )
    })?;

    let direct_url = build_manual_download_url(&remote, &file)
        .ok_or_else(|| format!("No CurseForge website link available for {}.", remote.name))?;
    let downloads_dir = resolve_downloads_dir()?;
    let pre_existing = snapshot_zip_entries(&downloads_dir);
    let watch_started = SystemTime::now();

    open::that(&direct_url).map_err(|e| format!("Could not open browser for download: {e}"))?;

    let timeout = Duration::from_secs(180);
    let poll_interval = Duration::from_millis(750);
    let deadline = watch_started + timeout;

    let downloaded_zip = loop {
        if cancel_flag.load(Ordering::Relaxed) {
            crate::logging::info(
                "watch",
                format!("Manual download watch cancelled for '{}'.", remote.name),
            );
            return Err("MANUAL_WATCH_CANCELLED".to_string());
        }
        let now = SystemTime::now();
        let remaining_secs = deadline
            .duration_since(now)
            .unwrap_or(Duration::ZERO)
            .as_secs();

        on_progress(AddonTransferStage::WaitingForDownload {
            file_name: file.file_name.clone(),
            remaining_secs,
        });

        if let Some(candidate) = find_matching_download_zip(
            &downloads_dir,
            &file.file_name,
            &pre_existing,
            watch_started,
        ) {
            let size_a = std::fs::metadata(&candidate).map(|m| m.len()).ok();
            tokio::time::sleep(Duration::from_millis(400)).await;
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("MANUAL_WATCH_CANCELLED".to_string());
            }
            let size_b = std::fs::metadata(&candidate).map(|m| m.len()).ok();
            if size_a.is_some() && size_a == size_b && is_zip_ready(&candidate) {
                break candidate;
            }
        }

        if now >= deadline {
            crate::logging::warn(
                "watch",
                format!(
                    "Timed out waiting for '{}' in '{}'.",
                    file.file_name,
                    downloads_dir.display()
                ),
            );
            return Err(format!(
                "Timed out waiting for '{}' in {}. Save it in your browser and retry if needed.",
                file.file_name,
                downloads_dir.display()
            ));
        }

        tokio::time::sleep(poll_interval).await;
    };

    on_progress(AddonTransferStage::Extracting);
    let existing_folders = existing
        .as_ref()
        .map(InstalledAddon::folders)
        .unwrap_or_default();

    let installed_folders = installer::install_from_zip(
        &downloaded_zip,
        Path::new(&installation.addons_path),
        &existing_folders,
    )
    .await
    .map_err(|e| {
        let msg = e.to_string();
        crate::logging::error(
            "watch",
            format!(
                "Manual install extraction failed for '{}' into '{}': {msg}",
                remote.name, installation.addons_path
            ),
        );
        let _ = db.record_activity(
            installation_id,
            existing.as_ref().map(|a| a.id),
            Some(&remote.name),
            "error",
            existing
                .as_ref()
                .and_then(|a| a.installed_version.as_deref()),
            Some(&file.display_name),
            Some(&msg),
        );
        msg
    })?;

    // Clean up the browser-downloaded archive only after extraction succeeds.
    let _ = std::fs::remove_file(&downloaded_zip);

    let url_hint = file.download_url.clone().or(Some(direct_url));
    finalize_installed_addon(
        &paths,
        &db,
        &installation,
        existing.as_ref(),
        FinalizeInstallInput {
            provider,
            external_id,
            remote,
            file,
            latest_download_url: url_hint,
            channel,
            installed_folders,
        },
    )
    .await
}

pub fn build_manual_download_url(remote: &RemoteAddon, file: &RemoteFile) -> Option<String> {
    if remote.provider == "curseforge" {
        let base = remote
            .website_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.trim_end_matches('/').to_string())
            .or_else(|| {
                remote
                    .slug
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|slug| format!("https://www.curseforge.com/wow/addons/{slug}"))
            })?;
        if file.id > 0 {
            Some(format!("{base}/download/{}", file.id))
        } else {
            Some(base)
        }
    } else {
        remote.website_url.clone()
    }
}

pub fn zip_matches_expected(candidate_name: &str, expected_file_name: &str) -> bool {
    let cand_low = candidate_name.trim().to_ascii_lowercase();
    if !cand_low.ends_with(".zip") {
        return false;
    }

    let strip_zip = |s: &str| -> String {
        let s = s.trim();
        let low = s.to_ascii_lowercase();
        if let Some(pos) = low.rfind(".zip") {
            s[..pos].to_string()
        } else {
            s.to_string()
        }
    };

    let mut cand_stem = strip_zip(candidate_name);
    // Strip trailing browser duplicate suffixes such as " (1)" or "(2)".
    if let Some(open) = cand_stem.rfind('(')
        && cand_stem.ends_with(')')
    {
        let inner = &cand_stem[open + 1..cand_stem.len() - 1];
        if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
            cand_stem = cand_stem[..open].trim_end().to_string();
        }
    }

    let exp_stem = strip_zip(expected_file_name);
    let normalize = |s: &str| -> String {
        s.replace("%20", " ")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };

    let norm_cand = normalize(&cand_stem);
    let norm_exp = normalize(&exp_stem);
    !norm_exp.is_empty() && norm_cand == norm_exp
}

fn resolve_downloads_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};

        let mut raw_ptr: windows_sys::core::PWSTR = std::ptr::null_mut();
        let hr = unsafe {
            SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut raw_ptr)
        };
        if hr == 0 && !raw_ptr.is_null() {
            let mut len = 0usize;
            unsafe {
                while *raw_ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(raw_ptr, len);
                let path = PathBuf::from(String::from_utf16_lossy(slice));
                CoTaskMemFree(raw_ptr.cast());
                if path.is_dir() {
                    return Ok(path);
                }
            }
        }
    }

    let fallback = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join("Downloads"))
        .ok_or_else(|| "Could not locate your Downloads folder.".to_string())?;
    if fallback.is_dir() {
        Ok(fallback)
    } else {
        Err(format!(
            "Downloads folder does not exist at {}",
            fallback.display()
        ))
    }
}

fn snapshot_zip_entries(dir: &Path) -> HashMap<PathBuf, (u64, SystemTime)> {
    let mut map = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let is_zip = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if is_zip
            && let Ok(meta) = entry.metadata()
            && meta.is_file()
            && let Ok(modified) = meta.modified()
        {
            map.insert(p, (meta.len(), modified));
        }
    }
    map
}

fn find_matching_download_zip(
    dir: &Path,
    expected_file_name: &str,
    pre_existing: &HashMap<PathBuf, (u64, SystemTime)>,
    watch_started: SystemTime,
) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let recent_cutoff = watch_started
        .checked_sub(Duration::from_secs(30))
        .unwrap_or(watch_started);

    let mut matches: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !zip_matches_expected(name, expected_file_name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };

        let changed_from_pre = match pre_existing.get(&path) {
            Some(&(prev_len, prev_mod)) => {
                prev_len != meta.len() || prev_mod != modified || modified >= recent_cutoff
            }
            None => true,
        };
        if !changed_from_pre {
            continue;
        }

        // Skip while Chromium/Firefox/Edge still holds a temp download sidecar.
        let has_partial = [".crdownload", ".part", ".tmp"].iter().any(|suffix| {
            let mut os = path.as_os_str().to_os_string();
            os.push(suffix);
            PathBuf::from(os).exists()
        });
        if has_partial {
            continue;
        }

        matches.push((modified, path));
    }

    matches.sort_by_key(|a| std::cmp::Reverse(a.0));
    matches.into_iter().next().map(|(_, p)| p)
}

fn is_zip_ready(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    zip::ZipArchive::new(file).is_ok_and(|archive| !archive.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_file(id: i64, vts: Vec<i64>) -> RemoteFile {
        RemoteFile {
            id,
            addon_id: 100,
            display_name: format!("file-{id}"),
            file_name: format!("addon-{id}.zip"),
            release_channel: ReleaseChannel::Release,
            file_date: None,
            file_length: None,
            download_url: Some(format!("https://example.com/{id}.zip")),
            game_versions: Vec::new(),
            game_version_type_ids: vts,
            modules: Vec::new(),
            is_available: true,
            required_dependencies: Vec::new(),
        }
    }

    #[test]
    fn builds_direct_curseforge_manual_download_url() {
        let remote = RemoteAddon {
            provider: "curseforge".to_string(),
            external_id: "999".to_string(),
            name: "Podium".to_string(),
            slug: Some("podium".to_string()),
            summary: None,
            author: None,
            website_url: Some("https://www.curseforge.com/wow/addons/podium/".to_string()),
            source_url: None,
            thumbnail_url: None,
            screenshots: Vec::new(),
            download_count: None,
            allow_distribution: false,
            latest_files: Vec::new(),
            categories: Vec::new(),
        };
        let file = sample_file(54321, vec![517]);
        assert_eq!(
            build_manual_download_url(&remote, &file).as_deref(),
            Some("https://www.curseforge.com/wow/addons/podium/download/54321")
        );
    }

    #[test]
    fn matches_expected_manual_download_zip_with_browser_suffixes() {
        assert!(zip_matches_expected(
            "Podium-1.20.8.zip",
            "Podium-1.20.8.zip"
        ));
        assert!(zip_matches_expected(
            "Podium-1.20.8 (1).zip",
            "Podium-1.20.8.zip"
        ));
        assert!(zip_matches_expected(
            "Map%20Wise-3.0.15(2).zip",
            "Map Wise-3.0.15.zip"
        ));
        assert!(!zip_matches_expected(
            "Podium-1.20.8.zip.crdownload",
            "Podium-1.20.8.zip"
        ));
        assert!(!zip_matches_expected(
            "OtherAddon-1.0.zip",
            "Podium-1.20.8.zip"
        ));
    }
}
