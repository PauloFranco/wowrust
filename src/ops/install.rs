//! Addon download, installation/update finalization, and uninstallation workflows.

use std::path::Path;

use chrono::Utc;

use crate::db::{Database, InstalledAddon, UpsertAddon, WowInstallation};
use crate::ops::{
    AddonTransferStage, AppSnapshot, load_snapshot, non_empty_token, resolve_latest_file,
    sanitize_filename_part,
};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::github::GitHubClient;
use crate::providers::wago::WagoClient;
use crate::providers::wowinterface::WoWInterfaceClient;
use crate::providers::{ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile};
use crate::wow::{fingerprint, installer, toc};

pub(crate) struct FinalizeInstallInput {
    pub provider: String,
    pub external_id: String,
    pub remote: RemoteAddon,
    pub file: RemoteFile,
    pub latest_download_url: Option<String>,
    pub channel: ReleaseChannel,
    pub installed_folders: Vec<String>,
}

pub async fn install_or_update_addon_with_progress<F>(
    paths: AppPaths,
    installation_id: i64,
    existing_addon_id: Option<i64>,
    provider: String,
    external_id: String,
    channel: ReleaseChannel,
    mut on_progress: F,
) -> Result<AppSnapshot, String>
where
    F: FnMut(AddonTransferStage),
{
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

    let (remote, file) = match provider.as_str() {
        "wago" => {
            let client = WagoClient::new(&settings.wago_api_key).map_err(|e| e.to_string())?;
            let (remote, _, _) = client
                .get_addon_with_detail(&external_id, Some(&installation.flavor), channel)
                .await
                .map_err(|e| e.to_string())?;
            let file = remote.latest_files.first().cloned().ok_or_else(|| {
                format!(
                    "No downloadable {} release found on Wago for {}.",
                    channel.label(),
                    remote.name
                )
            })?;
            (remote, file)
        }
        "wowinterface" => {
            let client = WoWInterfaceClient::new().map_err(|e| e.to_string())?;
            let remote = client
                .get_addon(&external_id)
                .await
                .map_err(|e| e.to_string())?;
            let file = remote.latest_files.first().cloned().ok_or_else(|| {
                format!(
                    "No downloadable archive found on WoWInterface for {}.",
                    remote.name
                )
            })?;
            (remote, file)
        }
        "github" => {
            let client = GitHubClient::new(non_empty_token(&settings.github_token))
                .map_err(|e| e.to_string())?;
            let (remote, _, _) = client
                .get_addon_with_detail(&external_id, &installation.flavor, channel)
                .await
                .map_err(|e| e.to_string())?;
            let file = remote.latest_files.first().cloned().ok_or_else(|| {
                format!("No .zip release asset found on GitHub for {}.", remote.name)
            })?;
            (remote, file)
        }
        _ => {
            let client =
                CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;
            let remote = client
                .get_addon(&external_id)
                .await
                .map_err(|e| e.to_string())?;
            if !remote.allow_distribution {
                return Err(format!(
                    "{} requires manual download on CurseForge (third-party distribution disabled).",
                    remote.name
                ));
            }
            let target_file = resolve_latest_file(
                &client,
                &remote,
                installation.curseforge_game_version_type_id,
                channel,
            )
            .await;
            let file = target_file.ok_or_else(|| {
                format!(
                    "No compatible {} file found for {}.",
                    channel.label(),
                    remote.name
                )
            })?;
            (remote, file)
        }
    };

    let provider_label = ProviderKind::from_str_lossy(&provider).label();
    let download_url = file.download_url.clone().ok_or_else(|| {
        format!(
            "{provider_label} did not provide a download URL for {}.",
            remote.name
        )
    })?;

    let record_error = |err_msg: &str| {
        let _ = db.record_activity(
            installation_id,
            existing.as_ref().map(|a| a.id),
            Some(&remote.name),
            "error",
            existing
                .as_ref()
                .and_then(|a| a.installed_version.as_deref()),
            Some(&file.display_name),
            Some(err_msg),
        );
    };

    let zip_path = paths.tmp_dir.join(format!(
        "{}-{}.zip",
        sanitize_filename_part(&remote.name),
        Utc::now().timestamp_millis()
    ));
    let expected_len = file.file_length.and_then(|v| u64::try_from(v).ok());
    let dl_res = match provider.as_str() {
        "wago" => {
            let client = WagoClient::new(&settings.wago_api_key).map_err(|e| e.to_string())?;
            client
                .download_zip_with_progress(&download_url, &zip_path, |downloaded, total| {
                    on_progress(AddonTransferStage::Downloading {
                        downloaded,
                        total: total.or(expected_len),
                    });
                })
                .await
        }
        "wowinterface" => {
            let client = WoWInterfaceClient::new().map_err(|e| e.to_string())?;
            client
                .download_zip_with_progress(&download_url, &zip_path, |downloaded, total| {
                    on_progress(AddonTransferStage::Downloading {
                        downloaded,
                        total: total.or(expected_len),
                    });
                })
                .await
        }
        "github" => {
            let client = GitHubClient::new(non_empty_token(&settings.github_token))
                .map_err(|e| e.to_string())?;
            client
                .download_zip_with_progress(&download_url, &zip_path, |downloaded, total| {
                    on_progress(AddonTransferStage::Downloading {
                        downloaded,
                        total: total.or(expected_len),
                    });
                })
                .await
        }
        _ => {
            let client =
                CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;
            client
                .download_zip_with_progress(&download_url, &zip_path, |downloaded, total| {
                    on_progress(AddonTransferStage::Downloading {
                        downloaded,
                        total: total.or(expected_len),
                    });
                })
                .await
        }
    };
    dl_res.map_err(|e| {
        let msg = e.to_string();
        record_error(&msg);
        msg
    })?;

    on_progress(AddonTransferStage::Extracting);
    let existing_folders = existing
        .as_ref()
        .map(InstalledAddon::folders)
        .unwrap_or_default();
    let installed_folders = installer::install_from_zip(
        &zip_path,
        Path::new(&installation.addons_path),
        &existing_folders,
    )
    .await;
    let _ = std::fs::remove_file(&zip_path);
    let installed_folders = installed_folders.map_err(|e| {
        let msg = e.to_string();
        record_error(&msg);
        msg
    })?;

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
            latest_download_url: Some(download_url),
            channel,
            installed_folders,
        },
    )
    .await
}

pub(crate) async fn finalize_installed_addon(
    paths: &AppPaths,
    db: &Database,
    installation: &WowInstallation,
    existing: Option<&InstalledAddon>,
    input: FinalizeInstallInput,
) -> Result<AppSnapshot, String> {
    let FinalizeInstallInput {
        provider,
        external_id,
        remote,
        file,
        latest_download_url,
        channel,
        installed_folders,
    } = input;

    let installation_id = installation.id;
    let addons_path = Path::new(&installation.addons_path);
    let primary_folder = installed_folders
        .iter()
        .find(|f| f.eq_ignore_ascii_case(&remote.name))
        .or_else(|| {
            installed_folders
                .iter()
                .find(|f| f.to_ascii_lowercase().ends_with("-core"))
        })
        .or_else(|| installed_folders.first())
        .cloned()
        .unwrap_or_else(|| remote.name.clone());

    let primary_path = addons_path.join(&primary_folder);
    let fp = fingerprint::fingerprint_folder(&primary_path)
        .ok()
        .flatten();
    let stat_sig = fingerprint::compute_folder_stat_sig(&primary_path).ok();
    let toc_ver = toc::parse_addon_tocs(&primary_path)
        .ok()
        .and_then(|v| v.into_iter().next())
        .and_then(|t| t.version);

    let from_ver = existing.and_then(|a| a.installed_version.clone());
    let action = if existing.is_some() {
        "update"
    } else {
        "install"
    };
    let now = Utc::now().to_rfc3339();
    let folders_json =
        serde_json::to_string(&installed_folders).unwrap_or_else(|_| "[]".to_string());
    let screenshots_json =
        serde_json::to_string(&remote.screenshots).unwrap_or_else(|_| "[]".to_string());

    let saved = db
        .upsert_addon(&UpsertAddon {
            installation_id,
            provider,
            external_id: Some(external_id),
            name: remote.name.clone(),
            slug: remote.slug,
            author: remote.author,
            summary: remote.summary,
            thumbnail_url: remote.thumbnail_url,
            screenshots_json,
            website_url: remote.website_url,
            primary_folder,
            folders_json,
            fingerprint: fp.map(i64::from),
            folder_stat_sig: stat_sig,
            installed_version: Some(file.display_name.clone()).or(toc_ver),
            installed_file_id: Some(file.id),
            latest_version: Some(file.display_name.clone()),
            latest_file_id: Some(file.id),
            latest_download_url,
            allow_distribution: remote.allow_distribution,
            release_channel: channel.as_str().to_string(),
            status: if existing.is_some_and(|a| a.is_ignored) {
                "ignored".to_string()
            } else {
                "up_to_date".to_string()
            },
            auto_update: existing.is_some_and(|a| a.auto_update),
            is_ignored: existing.is_some_and(|a| a.is_ignored),
            last_checked_at: Some(now),
        })
        .map_err(|e| e.to_string())?;

    if let Ok(all_addons) = db.list_addons(installation_id) {
        let saved_ext = saved.external_id.as_deref();
        for row in all_addons {
            if row.id == saved.id {
                continue;
            }
            let same_identity = saved_ext.is_some()
                && row.provider == saved.provider
                && row.external_id.as_deref() == saved_ext;
            let folder_claimed = installed_folders
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&row.primary_folder));
            if same_identity || folder_claimed {
                let _ = db.delete_addon(row.id);
            }
        }
    }

    let msg = format!(
        "{} {} ({})",
        if action == "update" {
            "Updated"
        } else {
            "Installed"
        },
        remote.name,
        file.display_name
    );
    let _ = db.record_activity(
        installation_id,
        Some(saved.id),
        Some(&remote.name),
        action,
        from_ver.as_deref(),
        Some(&file.display_name),
        Some(&msg),
    );

    let mut snap = load_snapshot(paths, Some(installation_id), false).await?;
    snap.message = None;
    Ok(snap)
}

pub async fn uninstall_addon(
    paths: AppPaths,
    installation_id: i64,
    addon_id: i64,
) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;
    let addon = db.get_addon(addon_id).map_err(|e| e.to_string())?;

    installer::uninstall_folders(Path::new(&installation.addons_path), &addon.folders())
        .await
        .map_err(|e| e.to_string())?;

    db.delete_addon(addon.id).map_err(|e| e.to_string())?;
    let msg = format!("Uninstalled {}.", addon.name);
    let _ = db.record_activity(
        installation_id,
        None,
        Some(&addon.name),
        "uninstall",
        addon.installed_version.as_deref(),
        None,
        Some(&msg),
    );

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(msg);
    Ok(snap)
}
