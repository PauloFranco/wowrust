//! Addon detail fetching, catalog search, and provider API key verification.

use crate::db::Database;
use crate::ops::{AddonDetailData, non_empty_token, wowi_cache_path};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::github::GitHubClient;
use crate::providers::tukui::TukUiClient;
use crate::providers::wago::WagoClient;
use crate::providers::wowinterface::WoWInterfaceClient;
use crate::providers::{ProviderKind, ReleaseChannel, RemoteAddon, SearchQuery};

pub async fn fetch_installed_addon_detail(
    paths: AppPaths,
    addon_id: i64,
) -> Result<AddonDetailData, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let mut addon = db.get_addon(addon_id).map_err(|e| e.to_string())?;
    let activities = db
        .list_addon_activities(addon_id, 20)
        .map_err(|e| e.to_string())?;

    let mut screenshots = addon.screenshots();
    let mut description = None;
    let mut changelog = None;
    let mut download_count = None;

    if let Some(ref ext_id) = addon.external_id {
        match addon.provider.as_str() {
            "wago" => {
                let flavor = db
                    .get_installation(addon.installation_id)
                    .map(|i| i.flavor)
                    .ok();
                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                if let Ok(client) = WagoClient::new(&settings.wago_api_key)
                    && let Ok((remote, desc, chg)) = client
                        .get_addon_with_detail(ext_id, flavor.as_deref(), ch)
                        .await
                {
                    download_count = remote.download_count;
                    if !remote.screenshots.is_empty() {
                        screenshots = remote.screenshots;
                    }
                    if let Ok(sc_json) = serde_json::to_string(&screenshots) {
                        let _ = db.update_addon_media(
                            addon.id,
                            remote.thumbnail_url.as_deref(),
                            &sc_json,
                        );
                        addon.screenshots_json = sc_json;
                    }
                    if addon.thumbnail_url.is_none() {
                        addon.thumbnail_url = remote.thumbnail_url;
                    }
                    description = desc;
                    changelog = chg;
                }
            }
            "wowinterface" => {
                if let Ok(client) = WoWInterfaceClient::new()
                    && let Ok((remote, desc, chg)) = client.get_addon_with_detail(ext_id).await
                {
                    download_count = remote.download_count;
                    screenshots = remote.screenshots;
                    if let Ok(sc_json) = serde_json::to_string(&screenshots) {
                        let _ = db.update_addon_media(
                            addon.id,
                            remote.thumbnail_url.as_deref(),
                            &sc_json,
                        );
                        addon.screenshots_json = sc_json;
                    }
                    if addon.thumbnail_url.is_none() {
                        addon.thumbnail_url = remote.thumbnail_url;
                    }
                    description = desc;
                    changelog = chg;
                }
            }
            "tukui" => {
                if let Ok(client) = TukUiClient::new()
                    && let Ok((remote, desc, chg)) = client.get_addon_with_detail(ext_id).await
                {
                    download_count = remote.download_count;
                    if !remote.screenshots.is_empty() {
                        screenshots = remote.screenshots;
                    }
                    if let Ok(sc_json) = serde_json::to_string(&screenshots) {
                        let _ = db.update_addon_media(
                            addon.id,
                            remote.thumbnail_url.as_deref(),
                            &sc_json,
                        );
                        addon.screenshots_json = sc_json;
                    }
                    if addon.thumbnail_url.is_none() {
                        addon.thumbnail_url = remote.thumbnail_url;
                    }
                    description = desc;
                    changelog = chg;
                }
            }
            "github" => {
                let flavor = db
                    .get_installation(addon.installation_id)
                    .map(|i| i.flavor)
                    .unwrap_or_else(|_| "retail".to_string());
                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                if let Ok(client) = GitHubClient::new(non_empty_token(&settings.github_token))
                    && let Ok((remote, desc, chg)) =
                        client.get_addon_with_detail(ext_id, &flavor, ch).await
                {
                    download_count = remote.download_count;
                    if addon.thumbnail_url.is_none() {
                        let _ = db.update_addon_media(
                            addon.id,
                            remote.thumbnail_url.as_deref(),
                            &addon.screenshots_json,
                        );
                        addon.thumbnail_url = remote.thumbnail_url;
                    }
                    description = desc;
                    changelog = chg;
                }
            }
            _ => {
                if !settings.curseforge_api_key.trim().is_empty()
                    && let Ok(client) = CurseForgeClient::new(&settings.curseforge_api_key)
                {
                    let file_id = addon.latest_file_id.or(addon.installed_file_id);
                    let (mod_res, desc_res, chg_res) = tokio::join!(
                        client.get_addon(ext_id),
                        client.get_description_text(ext_id),
                        async {
                            match file_id {
                                Some(fid) => client.get_changelog_text(ext_id, fid).await.ok(),
                                None => None,
                            }
                        }
                    );

                    if let Ok(remote) = mod_res {
                        download_count = remote.download_count;
                        screenshots = remote.screenshots;
                        if let Ok(sc_json) = serde_json::to_string(&screenshots) {
                            let _ = db.update_addon_media(
                                addon.id,
                                remote.thumbnail_url.as_deref(),
                                &sc_json,
                            );
                            addon.screenshots_json = sc_json;
                        }
                        if addon.thumbnail_url.is_none() {
                            addon.thumbnail_url = remote.thumbnail_url;
                        }
                    }
                    description = desc_res.ok();
                    changelog = chg_res;
                }
            }
        }
    }

    Ok(AddonDetailData {
        provider: addon.provider.clone(),
        external_id: addon.external_id.clone(),
        name: addon.name.clone(),
        author: addon.author.clone(),
        version_label: addon
            .installed_version
            .clone()
            .or_else(|| addon.latest_version.clone()),
        summary: addon.summary.clone(),
        description,
        changelog,
        thumbnail_url: addon.thumbnail_url.clone(),
        website_url: addon.website_url.clone(),
        screenshots,
        download_count,
        allow_distribution: addon.allow_distribution,
        installed_addon: Some(addon),
        activities,
    })
}

pub async fn fetch_remote_addon_detail(
    paths: AppPaths,
    remote: RemoteAddon,
) -> Result<AddonDetailData, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;

    let mut description = None;
    let mut changelog = None;
    let mut screenshots = remote.screenshots.clone();
    let mut thumbnail_url = remote.thumbnail_url.clone();
    let mut version_label = remote.latest_files.first().map(|f| f.display_name.clone());
    let file_id = remote.latest_files.first().map(|f| f.id);

    match remote.provider.as_str() {
        "wago" => {
            let ch = ReleaseChannel::from_str_lossy(&settings.default_release_channel);
            if let Ok(client) = WagoClient::new(&settings.wago_api_key)
                && let Ok((full, desc, chg)) = client
                    .get_addon_with_detail(&remote.external_id, None, ch)
                    .await
            {
                if !full.screenshots.is_empty() {
                    screenshots = full.screenshots;
                }
                if thumbnail_url.is_none() {
                    thumbnail_url = full.thumbnail_url;
                }
                if version_label.is_none()
                    && let Some(f) = full.latest_files.first()
                {
                    version_label = Some(f.display_name.clone());
                }
                description = desc;
                changelog = chg;
            }
        }
        "wowinterface" => {
            if let Ok(client) = WoWInterfaceClient::new()
                && let Ok((full, desc, chg)) =
                    client.get_addon_with_detail(&remote.external_id).await
            {
                if !full.screenshots.is_empty() {
                    screenshots = full.screenshots;
                }
                if thumbnail_url.is_none() {
                    thumbnail_url = full.thumbnail_url;
                }
                if let Some(f) = full.latest_files.first() {
                    version_label = Some(f.display_name.clone());
                }
                description = desc;
                changelog = chg;
            }
        }
        "tukui" => {
            if let Ok(client) = TukUiClient::new()
                && let Ok((full, desc, chg)) =
                    client.get_addon_with_detail(&remote.external_id).await
            {
                if !full.screenshots.is_empty() {
                    screenshots = full.screenshots;
                }
                if thumbnail_url.is_none() {
                    thumbnail_url = full.thumbnail_url;
                }
                if let Some(f) = full.latest_files.first() {
                    version_label = Some(f.display_name.clone());
                }
                description = desc;
                changelog = chg;
            }
        }
        "github" => {
            if let Ok(client) = GitHubClient::new(non_empty_token(&settings.github_token))
                && let Ok((_, desc, chg)) = client
                    .get_addon_with_detail(
                        &remote.external_id,
                        "retail",
                        ReleaseChannel::from_str_lossy(&settings.default_release_channel),
                    )
                    .await
            {
                description = desc;
                changelog = chg;
            }
        }
        _ => {
            if !settings.curseforge_api_key.trim().is_empty()
                && let Ok(client) = CurseForgeClient::new(&settings.curseforge_api_key)
            {
                let (mod_res, desc_res, chg_res) = tokio::join!(
                    async {
                        if screenshots.is_empty() {
                            client.get_addon(&remote.external_id).await.ok()
                        } else {
                            None
                        }
                    },
                    client.get_description_text(&remote.external_id),
                    async {
                        match file_id {
                            Some(fid) => client
                                .get_changelog_text(&remote.external_id, fid)
                                .await
                                .ok(),
                            None => None,
                        }
                    }
                );

                if let Some(full) = mod_res {
                    if !full.screenshots.is_empty() {
                        screenshots = full.screenshots;
                    }
                    if thumbnail_url.is_none() {
                        thumbnail_url = full.thumbnail_url;
                    }
                }
                description = desc_res.ok();
                changelog = chg_res;
            }
        }
    }

    Ok(AddonDetailData {
        installed_addon: None,
        provider: remote.provider,
        external_id: Some(remote.external_id),
        name: remote.name,
        author: remote.author,
        version_label,
        summary: remote.summary,
        description,
        changelog,
        thumbnail_url,
        website_url: remote.website_url,
        screenshots,
        download_count: remote.download_count,
        allow_distribution: remote.allow_distribution,
        activities: Vec::new(),
    })
}

pub async fn search_addons(
    paths: AppPaths,
    installation_id: Option<i64>,
    provider: String,
    query_text: String,
    sort_field: i32,
) -> Result<Vec<RemoteAddon>, String> {
    let kind = ProviderKind::from_str_lossy(&provider);
    if kind == ProviderKind::WoWInterface {
        let client = WoWInterfaceClient::new().map_err(|e| e.to_string())?;
        return client
            .search(&wowi_cache_path(&paths), &query_text, sort_field, 30)
            .await
            .map_err(|e| e.to_string());
    }

    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;

    if kind == ProviderKind::Wago {
        let flavor = installation_id
            .and_then(|id| db.get_installation(id).ok())
            .map(|i| i.flavor)
            .unwrap_or_else(|| "retail".to_string());
        let channel = ReleaseChannel::from_str_lossy(&settings.default_release_channel);
        let client = WagoClient::new(&settings.wago_api_key).map_err(|e| e.to_string())?;
        return client
            .search(&query_text, &flavor, channel, sort_field)
            .await
            .map_err(|e| e.to_string());
    }

    if kind == ProviderKind::TukUi {
        let flavor = installation_id
            .and_then(|id| db.get_installation(id).ok())
            .map(|i| i.flavor)
            .unwrap_or_else(|| "retail".to_string());
        let client = TukUiClient::new().map_err(|e| e.to_string())?;
        return client
            .search(&query_text, &flavor, sort_field)
            .await
            .map_err(|e| e.to_string());
    }

    let client = CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;

    let vt_id = installation_id
        .and_then(|id| db.get_installation(id).ok())
        .and_then(|i| i.curseforge_game_version_type_id);

    client
        .search(&SearchQuery {
            search_filter: if query_text.trim().is_empty() {
                None
            } else {
                Some(query_text)
            },
            game_version_type_id: vt_id,
            sort_field: Some(sort_field),
            sort_order: Some(if sort_field == 4 { "asc" } else { "desc" }.to_string()),
            page_size: Some(25),
            index: Some(0),
        })
        .await
        .map_err(|e| e.to_string())
}

pub async fn test_curseforge_key(api_key: String) -> Result<String, String> {
    let client = CurseForgeClient::new(api_key).map_err(|e| e.to_string())?;
    let count = client.test_connection().await.map_err(|e| e.to_string())?;
    Ok(format!(
        "CurseForge API connected ({count} WoW version types available)."
    ))
}

pub async fn test_wago_key(api_key: String) -> Result<String, String> {
    let client = WagoClient::new(api_key).map_err(|e| e.to_string())?;
    let count = client.test_connection().await.map_err(|e| e.to_string())?;
    Ok(format!(
        "Wago Addons API connected ({count} popular addons available)."
    ))
}
