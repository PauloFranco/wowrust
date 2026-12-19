//! Multi-provider update checking for tracked addons.

use std::collections::{BTreeSet, HashMap};

use chrono::Utc;

use crate::db::{Database, InstalledAddon, UpsertAddon};
use crate::offline;
use crate::ops::{
    AppSnapshot, MOD_BATCH_CHUNK_SIZE, compute_addon_status, is_update_available, load_snapshot,
    non_empty_token, resolve_latest_file, wowi_cache_path,
};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::github::GitHubClient;
use crate::providers::tukui::TukUiClient;
use crate::providers::wago::{self, WagoClient};
use crate::providers::wowinterface::{WoWInterfaceClient, WowiListEntry};
use crate::providers::{ProviderError, ReleaseChannel, RemoteAddon, RemoteFile};

fn map_provider_err(err: ProviderError) -> String {
    err.to_string()
}

/// Surface rate-limits and offline/connectivity failures; ignore other per-addon errors.
fn surface_check_failure(err: ProviderError) -> Result<(), String> {
    if err.is_rate_limited() || offline::is_offline_provider_error(&err) {
        Err(map_provider_err(err))
    } else {
        Ok(())
    }
}

fn save_checked_addon(
    db: &Database,
    installation_id: i64,
    addon: &InstalledAddon,
    remote: &RemoteAddon,
    candidate: Option<&RemoteFile>,
    now: &str,
) -> Result<bool, String> {
    let ext_id = addon.external_id.as_deref();
    let allow_distribution = remote.allow_distribution;
    let latest_version = candidate.map(|f| f.display_name.clone());
    let latest_file_id = candidate.map(|f| f.id);
    let latest_download_url = if allow_distribution {
        candidate.and_then(|f| f.download_url.clone())
    } else {
        None
    };
    let update_available = candidate.is_some_and(|lf| {
        is_update_available(
            addon.installed_file_id,
            addon.installed_version.as_deref(),
            lf,
        )
    });
    let status = compute_addon_status(addon.is_ignored, ext_id, update_available);
    let has_update = status == "update_available";

    let screenshots_json =
        serde_json::to_string(&remote.screenshots).unwrap_or_else(|_| "[]".to_string());

    db.upsert_addon(&UpsertAddon {
        installation_id,
        provider: addon.provider.clone(),
        external_id: addon.external_id.clone(),
        name: remote.name.clone(),
        slug: remote.slug.clone().or_else(|| addon.slug.clone()),
        author: remote.author.clone().or_else(|| addon.author.clone()),
        summary: remote.summary.clone().or_else(|| addon.summary.clone()),
        thumbnail_url: remote
            .thumbnail_url
            .clone()
            .or_else(|| addon.thumbnail_url.clone()),
        screenshots_json,
        website_url: remote
            .website_url
            .clone()
            .or_else(|| addon.website_url.clone()),
        primary_folder: addon.primary_folder.clone(),
        folders_json: addon.folders_json.clone(),
        fingerprint: addon.fingerprint,
        folder_stat_sig: addon.folder_stat_sig.clone(),
        installed_version: addon.installed_version.clone(),
        installed_file_id: addon.installed_file_id,
        latest_version,
        latest_file_id,
        latest_download_url,
        allow_distribution,
        release_channel: addon.release_channel.clone(),
        status,
        auto_update: addon.auto_update,
        is_ignored: addon.is_ignored,
        last_checked_at: Some(now.to_string()),
    })
    .map_err(|e| e.to_string())?;

    Ok(has_update)
}

pub async fn check_updates(paths: AppPaths, installation_id: i64) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;

    let addons = db.list_addons(installation_id).map_err(|e| e.to_string())?;
    let tracked: Vec<InstalledAddon> = addons
        .into_iter()
        .filter(|a| a.external_id.as_deref().is_some_and(|s| !s.is_empty()))
        .collect();

    if tracked.is_empty() {
        let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
        snap.message = Some("No matched addons to check. Run Re-Scan first.".to_string());
        return Ok(snap);
    }

    let now = Utc::now().to_rfc3339();
    let mut updates = 0usize;

    let cf_tracked: Vec<&InstalledAddon> = tracked
        .iter()
        .filter(|a| a.provider == "curseforge")
        .collect();
    if !cf_tracked.is_empty() {
        let client =
            CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;
        let ext_ids: Vec<String> = cf_tracked
            .iter()
            .filter_map(|a| a.external_id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let mut remote_map = HashMap::new();
        for chunk in ext_ids.chunks(MOD_BATCH_CHUNK_SIZE) {
            let batch = client
                .get_addons_batch(chunk)
                .await
                .map_err(map_provider_err)?;
            for r in batch {
                remote_map.insert(r.external_id.clone(), r);
            }
        }

        for addon in cf_tracked {
            let Some(ref ext_id) = addon.external_id else {
                continue;
            };
            let Some(remote) = remote_map.get(ext_id) else {
                continue;
            };
            let channel = ReleaseChannel::from_str_lossy(&addon.release_channel);
            let candidate = resolve_latest_file(
                &client,
                remote,
                installation.curseforge_game_version_type_id,
                channel,
            )
            .await;
            if save_checked_addon(
                &db,
                installation_id,
                addon,
                remote,
                candidate.as_ref(),
                &now,
            )? {
                updates += 1;
            }
        }
    }

    let wowi_tracked: Vec<&InstalledAddon> = tracked
        .iter()
        .filter(|a| a.provider == "wowinterface")
        .collect();
    if !wowi_tracked.is_empty() {
        let client = WoWInterfaceClient::new().map_err(|e| e.to_string())?;
        let entries = client
            .get_filelist(&wowi_cache_path(&paths))
            .await
            .map_err(map_provider_err)?;
        let by_id: HashMap<String, &WowiListEntry> =
            entries.iter().map(|e| (e.id.to_string(), e)).collect();

        for addon in wowi_tracked {
            let Some(ref ext_id) = addon.external_id else {
                continue;
            };
            let Some(entry) = by_id.get(ext_id) else {
                continue;
            };
            let list_remote = (*entry).clone().into_remote();
            let needs_detail = addon.latest_download_url.is_none()
                || list_remote.latest_files.first().is_some_and(|lf| {
                    is_update_available(
                        addon.installed_file_id,
                        addon.installed_version.as_deref(),
                        lf,
                    )
                });
            let remote = if needs_detail {
                match client.get_addon(ext_id).await {
                    Ok(detail) => detail,
                    Err(err) => {
                        surface_check_failure(err)?;
                        list_remote
                    }
                }
            } else {
                list_remote
            };
            let candidate = remote.latest_files.first();
            if save_checked_addon(&db, installation_id, addon, &remote, candidate, &now)? {
                updates += 1;
            }
        }
    }

    let wago_tracked: Vec<&InstalledAddon> =
        tracked.iter().filter(|a| a.provider == "wago").collect();
    if !wago_tracked.is_empty() {
        let client = WagoClient::new(&settings.wago_api_key).map_err(|e| e.to_string())?;
        let ext_ids: Vec<String> = wago_tracked
            .iter()
            .filter_map(|a| a.external_id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let mut remote_map = HashMap::new();
        for chunk in ext_ids.chunks(MOD_BATCH_CHUNK_SIZE) {
            let batch = client
                .get_recents(&installation.flavor, chunk)
                .await
                .map_err(map_provider_err)?;
            remote_map.extend(batch);
        }

        for addon in wago_tracked {
            let Some(ref ext_id) = addon.external_id else {
                continue;
            };
            let Some(waddon) = remote_map.get(ext_id) else {
                continue;
            };
            let channel = ReleaseChannel::from_str_lossy(&addon.release_channel);
            let remote = wago::scan_addon_to_remote(waddon, channel);
            let candidate = remote.latest_files.first();
            if save_checked_addon(&db, installation_id, addon, &remote, candidate, &now)? {
                updates += 1;
            }
        }
    }

    let gh_tracked: Vec<&InstalledAddon> =
        tracked.iter().filter(|a| a.provider == "github").collect();
    if !gh_tracked.is_empty() {
        let client = GitHubClient::new(non_empty_token(&settings.github_token))
            .map_err(|e| e.to_string())?;
        for addon in gh_tracked {
            let Some(ref ext_id) = addon.external_id else {
                continue;
            };
            let channel = ReleaseChannel::from_str_lossy(&addon.release_channel);
            match client
                .get_addon_with_detail(ext_id, &installation.flavor, channel)
                .await
            {
                Ok((remote, _, _)) => {
                    let candidate = remote.latest_files.first();
                    if save_checked_addon(&db, installation_id, addon, &remote, candidate, &now)? {
                        updates += 1;
                    }
                }
                Err(err) => surface_check_failure(err)?,
            }
        }
    }

    let tukui_tracked: Vec<&InstalledAddon> =
        tracked.iter().filter(|a| a.provider == "tukui").collect();
    if !tukui_tracked.is_empty() {
        let client = TukUiClient::new().map_err(|e| e.to_string())?;
        let catalog = client.list_addons().await.map_err(map_provider_err)?;
        let by_id: HashMap<String, RemoteAddon> = catalog
            .into_iter()
            .map(|r| (r.external_id.clone(), r))
            .collect();
        for addon in tukui_tracked {
            let Some(ref ext_id) = addon.external_id else {
                continue;
            };
            let slug = crate::providers::tukui::normalize_tukui_slug(ext_id)
                .unwrap_or_else(|_| ext_id.to_ascii_lowercase());
            let remote = if let Some(found) = by_id.get(&slug) {
                found.clone()
            } else {
                match client.get_addon(&slug).await {
                    Ok(remote) => remote,
                    Err(err) => {
                        surface_check_failure(err)?;
                        continue;
                    }
                }
            };
            let candidate = remote.latest_files.first();
            if save_checked_addon(&db, installation_id, addon, &remote, candidate, &now)? {
                updates += 1;
            }
        }
    }

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(format!(
        "Update check complete ({updates} update(s) available)."
    ));
    Ok(snap)
}
