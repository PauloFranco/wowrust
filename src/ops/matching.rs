//! Manual provider matching, switching providers, URL installation, and link candidate search.

use std::collections::HashSet;

use chrono::Utc;

use crate::db::{AppSettingsSnapshot, Database, InstalledAddon, UpsertAddon, WowInstallation};
use crate::ops::{
    AddonTransferStage, AppSnapshot, compute_addon_status, install_or_update_addon_with_progress,
    is_update_available, load_snapshot, non_empty_token, resolve_latest_file, wowi_cache_path,
};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::github::GitHubClient;
use crate::providers::tukui::TukUiClient;
use crate::providers::url_parser::parse_addon_url;
use crate::providers::wowinterface::WoWInterfaceClient;
use crate::providers::{ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile, SearchQuery};

pub const CURSEFORGE_CONSOLE_URL: &str = "https://console.curseforge.com";

pub fn curseforge_byok_error() -> String {
    format!(
        "CurseForge requires your own free API key (Bring Your Own Key). Get one at {CURSEFORGE_CONSOLE_URL} and save it in Settings — or use free GitHub, WoWInterface, or TukUI/ElvUI sources instead."
    )
}

/// Resolves a CurseForge addon by either numeric mod ID or slug.
pub async fn resolve_curseforge_addon(
    client: &CurseForgeClient,
    id_or_slug: &str,
    game_version_type_id: Option<i64>,
) -> Result<RemoteAddon, String> {
    let trimmed = id_or_slug.trim();
    if trimmed.is_empty() {
        return Err("CurseForge addon ID or slug cannot be empty.".to_string());
    }
    if trimmed.parse::<i64>().is_ok() {
        return client.get_addon(trimmed).await.map_err(|e| e.to_string());
    }

    let slug_lower = trimmed.to_ascii_lowercase();
    let search_terms = [trimmed.replace('-', " "), trimmed.to_string()];

    for vt_opt in [game_version_type_id, None] {
        for term in &search_terms {
            let results = client
                .search(&SearchQuery {
                    search_filter: Some(term.clone()),
                    game_version_type_id: vt_opt,
                    sort_field: Some(2),
                    sort_order: Some("desc".to_string()),
                    page_size: Some(25),
                    index: Some(0),
                })
                .await
                .map_err(|e| e.to_string())?;

            if let Some(exact) = results.into_iter().find(|r| {
                r.slug
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&slug_lower))
                    || r.website_url.as_deref().is_some_and(|u| {
                        u.trim_end_matches('/')
                            .to_ascii_lowercase()
                            .ends_with(&format!("/wow/addons/{slug_lower}"))
                    })
            }) {
                return Ok(exact);
            }
        }
        if vt_opt.is_none() {
            break;
        }
    }

    Err(format!(
        "Could not find CurseForge addon with slug '{trimmed}'. Try searching by addon name instead."
    ))
}

async fn fetch_remote_for_link(
    paths: &AppPaths,
    settings: &AppSettingsSnapshot,
    installation: &WowInstallation,
    provider: ProviderKind,
    identifier: &str,
    channel: ReleaseChannel,
) -> Result<(RemoteAddon, Option<RemoteFile>), String> {
    match provider {
        ProviderKind::GitHub => {
            let client = GitHubClient::new(non_empty_token(&settings.github_token))
                .map_err(|e| e.to_string())?;
            let (remote, _, _) = client
                .get_addon_with_detail(identifier, &installation.flavor, channel)
                .await
                .map_err(|e| e.to_string())?;
            let latest = remote.latest_files.first().cloned();
            Ok((remote, latest))
        }
        ProviderKind::WoWInterface => {
            let client = WoWInterfaceClient::new().map_err(|e| e.to_string())?;
            let remote = client
                .get_addon(identifier)
                .await
                .map_err(|e| e.to_string())?;
            let latest = remote.latest_files.first().cloned();
            Ok((remote, latest))
        }
        ProviderKind::TukUi => {
            let client = TukUiClient::new().map_err(|e| e.to_string())?;
            let remote = client
                .get_addon(identifier)
                .await
                .map_err(|e| e.to_string())?;
            let latest = remote.latest_files.first().cloned();
            Ok((remote, latest))
        }
        ProviderKind::CurseForge => {
            if settings.curseforge_api_key.trim().is_empty() {
                return Err(curseforge_byok_error());
            }
            let client =
                CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;
            let remote = resolve_curseforge_addon(
                &client,
                identifier,
                installation.curseforge_game_version_type_id,
            )
            .await?;
            let latest = resolve_latest_file(
                &client,
                &remote,
                installation.curseforge_game_version_type_id,
                channel,
            )
            .await;
            Ok((remote, latest))
        }
        ProviderKind::Wago => {
            let _ = paths;
            Err(
                "Linking directly via Wago URL is not supported yet. Use GitHub, WoWInterface, TukUI, or CurseForge."
                    .to_string(),
            )
        }
    }
}

fn resolve_provider_and_identifier(
    requested_provider: &str,
    raw_identifier: &str,
) -> Result<(ProviderKind, String), String> {
    let trimmed = raw_identifier.trim();
    if trimmed.is_empty() {
        return Err("Enter an addon URL, repository, or provider ID.".to_string());
    }

    if let Ok(parsed) = parse_addon_url(trimmed) {
        return Ok((parsed.provider, parsed.identifier));
    }

    let provider = ProviderKind::from_str_lossy(requested_provider);
    if provider == ProviderKind::GitHub {
        let slug = GitHubClient::parse_repo_slug(trimmed).ok_or_else(|| {
            "Enter a valid GitHub repository URL (https://github.com/owner/repo) or owner/repo."
                .to_string()
        })?;
        return Ok((ProviderKind::GitHub, slug));
    }

    Ok((provider, trimmed.to_string()))
}

/// Persists a manual provider link or provider switch in SQLite while preserving installed folders
/// and user preferences.
///
/// Resets `installed_file_id` when changing providers so incompatible file IDs from different
/// providers are never compared numerically.
pub fn persist_addon_provider_link(
    db: &Database,
    existing: &InstalledAddon,
    provider: ProviderKind,
    remote: &RemoteAddon,
    latest_file: Option<&RemoteFile>,
    is_switch: bool,
) -> Result<InstalledAddon, String> {
    let provider_str = provider.as_str().to_string();
    let provider_changed = existing.provider != provider_str
        || existing.external_id.as_deref() != Some(remote.external_id.as_str());

    let installed_file_id = if is_switch || provider_changed {
        None
    } else {
        existing.installed_file_id
    };

    let update_available = latest_file.is_some_and(|lf| {
        is_update_available(installed_file_id, existing.installed_version.as_deref(), lf)
    });

    let status = compute_addon_status(
        existing.is_ignored,
        Some(remote.external_id.as_str()),
        update_available,
    );

    let screenshots_json = if !remote.screenshots.is_empty() {
        serde_json::to_string(&remote.screenshots).unwrap_or_else(|_| "[]".to_string())
    } else {
        existing.screenshots_json.clone()
    };

    let latest_download_url = if remote.allow_distribution {
        latest_file.and_then(|f| f.download_url.clone())
    } else {
        None
    };

    let now = Utc::now().to_rfc3339();
    let saved = db
        .upsert_addon(&UpsertAddon {
            installation_id: existing.installation_id,
            provider: provider_str,
            external_id: Some(remote.external_id.clone()),
            name: remote.name.clone(),
            slug: remote.slug.clone().or_else(|| existing.slug.clone()),
            author: remote.author.clone().or_else(|| existing.author.clone()),
            summary: remote.summary.clone().or_else(|| existing.summary.clone()),
            thumbnail_url: remote
                .thumbnail_url
                .clone()
                .or_else(|| existing.thumbnail_url.clone()),
            screenshots_json,
            website_url: remote
                .website_url
                .clone()
                .or_else(|| existing.website_url.clone()),
            primary_folder: existing.primary_folder.clone(),
            folders_json: existing.folders_json.clone(),
            fingerprint: existing.fingerprint,
            folder_stat_sig: existing.folder_stat_sig.clone(),
            installed_version: existing.installed_version.clone(),
            installed_file_id,
            latest_version: latest_file.map(|f| f.display_name.clone()),
            latest_file_id: latest_file.map(|f| f.id),
            latest_download_url,
            allow_distribution: remote.allow_distribution,
            release_channel: existing.release_channel.clone(),
            status,
            auto_update: existing.auto_update,
            is_ignored: existing.is_ignored,
            last_checked_at: Some(now),
        })
        .map_err(|e| e.to_string())?;

    let action = if is_switch { "switch_provider" } else { "link" };
    let msg = if is_switch {
        format!(
            "Switched {} from {} to {} ({}).",
            saved.name,
            ProviderKind::from_str_lossy(&existing.provider).label(),
            provider.label(),
            remote.external_id
        )
    } else {
        format!(
            "Linked {} to {} ({}).",
            saved.name,
            provider.label(),
            remote.external_id
        )
    };
    let _ = db.record_activity(
        existing.installation_id,
        Some(saved.id),
        Some(&saved.name),
        action,
        existing.installed_version.as_deref(),
        saved.latest_version.as_deref(),
        Some(&msg),
    );

    Ok(saved)
}

/// Links an existing unmatched local addon to a provider by external ID, URL, or search result.
pub async fn link_addon_to_provider(
    paths: AppPaths,
    installation_id: i64,
    addon_id: i64,
    provider: String,
    identifier: String,
) -> Result<AppSnapshot, String> {
    let (resolved_provider, resolved_id) = resolve_provider_and_identifier(&provider, &identifier)?;
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;
    let existing = db.get_addon(addon_id).map_err(|e| e.to_string())?;
    let channel = ReleaseChannel::from_str_lossy(&existing.release_channel);

    let (remote, latest_file) = fetch_remote_for_link(
        &paths,
        &settings,
        &installation,
        resolved_provider,
        &resolved_id,
        channel,
    )
    .await?;

    let saved = persist_addon_provider_link(
        &db,
        &existing,
        resolved_provider,
        &remote,
        latest_file.as_ref(),
        false,
    )?;

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(format!(
        "Linked {} to {} ({}).",
        saved.name,
        resolved_provider.label(),
        saved.external_id.as_deref().unwrap_or(&resolved_id)
    ));
    Ok(snap)
}

/// Switches an already-matched addon to a different provider and refreshes its metadata.
pub async fn switch_addon_provider(
    paths: AppPaths,
    installation_id: i64,
    addon_id: i64,
    new_provider: String,
    identifier: String,
) -> Result<AppSnapshot, String> {
    let (resolved_provider, resolved_id) =
        resolve_provider_and_identifier(&new_provider, &identifier)?;
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;
    let existing = db.get_addon(addon_id).map_err(|e| e.to_string())?;
    let channel = ReleaseChannel::from_str_lossy(&existing.release_channel);
    let old_label = ProviderKind::from_str_lossy(&existing.provider).label();

    let (remote, latest_file) = fetch_remote_for_link(
        &paths,
        &settings,
        &installation,
        resolved_provider,
        &resolved_id,
        channel,
    )
    .await?;

    let saved = persist_addon_provider_link(
        &db,
        &existing,
        resolved_provider,
        &remote,
        latest_file.as_ref(),
        true,
    )?;

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(format!(
        "Switched {} from {old_label} to {}.",
        saved.name,
        resolved_provider.label()
    ));
    Ok(snap)
}

/// Parses an addon URL and resolves the target provider and installable external identifier.
pub async fn resolve_addon_from_url(
    paths: &AppPaths,
    installation_id: i64,
    raw_url: &str,
) -> Result<(ProviderKind, String, RemoteAddon), String> {
    let parsed = parse_addon_url(raw_url)?;
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;
    let channel = ReleaseChannel::from_str_lossy(&settings.default_release_channel);

    let (remote, _) = fetch_remote_for_link(
        paths,
        &settings,
        &installation,
        parsed.provider,
        &parsed.identifier,
        channel,
    )
    .await?;
    let ext_id = remote.external_id.clone();
    Ok((parsed.provider, ext_id, remote))
}

/// Installs an addon directly from a GitHub, WoWInterface, TukUI/ElvUI, or CurseForge URL
/// while reporting download/extraction progress.
pub async fn install_from_url_with_progress<F>(
    paths: AppPaths,
    installation_id: i64,
    raw_url: String,
    channel: ReleaseChannel,
    on_progress: F,
) -> Result<AppSnapshot, String>
where
    F: FnMut(AddonTransferStage),
{
    let (provider, external_id, remote) =
        resolve_addon_from_url(&paths, installation_id, &raw_url).await?;
    if !remote.allow_distribution {
        return Err(format!(
            "{} requires manual download on {} (third-party distribution disabled).",
            remote.name,
            provider.label()
        ));
    }
    install_or_update_addon_with_progress(
        paths,
        installation_id,
        None,
        provider.as_str().to_string(),
        external_id,
        channel,
        on_progress,
    )
    .await
}

/// Convenience wrapper for installing an addon from a URL without a progress callback.
#[allow(dead_code)]
pub async fn install_from_url(
    paths: AppPaths,
    installation_id: i64,
    raw_url: String,
    channel: ReleaseChannel,
) -> Result<AppSnapshot, String> {
    install_from_url_with_progress(paths, installation_id, raw_url, channel, |_| {}).await
}

/// Searches across CurseForge, WoWInterface, TukUI/ElvUI, and GitHub (when given a repo URL or
/// `owner/repo`) to populate the Match/Link and Switch Provider modals.
pub async fn search_link_candidates(
    paths: AppPaths,
    installation_id: Option<i64>,
    provider_filter: Option<ProviderKind>,
    query: String,
) -> Result<Vec<RemoteAddon>, String> {
    let trimmed = query.trim();
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = installation_id.and_then(|id| db.get_installation(id).ok());
    let flavor = installation
        .as_ref()
        .map(|i| i.flavor.as_str())
        .unwrap_or("retail");
    let vt_id = installation
        .as_ref()
        .and_then(|i| i.curseforge_game_version_type_id);
    let channel = ReleaseChannel::from_str_lossy(&settings.default_release_channel);

    let mut results: Vec<RemoteAddon> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut attempted = 0usize;

    // Direct URL or GitHub repo lookup when matching GitHub or when query is a GitHub slug/URL.
    if provider_filter == Some(ProviderKind::GitHub) {
        attempted += 1;
        let parsed = parse_addon_url(trimmed).ok();
        let slug_opt = match parsed {
            Some(ref p) if p.provider == ProviderKind::GitHub => Some(p.identifier.clone()),
            _ => GitHubClient::parse_repo_slug(trimmed),
        };
        if let Some(slug) = slug_opt {
            match GitHubClient::new(non_empty_token(&settings.github_token)) {
                Ok(client) => match client.get_addon_with_detail(&slug, flavor, channel).await {
                    Ok((remote, _, _)) => results.push(remote),
                    Err(e) => errors.push(format!("GitHub: {e}")),
                },
                Err(e) => errors.push(format!("GitHub: {e}")),
            }
        } else {
            errors.push(
                "GitHub search accepts a repository URL (https://github.com/owner/repo) or owner/repo."
                    .to_string(),
            );
        }
    } else if provider_filter.is_none()
        && let Some(slug) = GitHubClient::parse_repo_slug(trimmed)
        && let Ok(client) = GitHubClient::new(non_empty_token(&settings.github_token))
        && let Ok((remote, _, _)) = client.get_addon_with_detail(&slug, flavor, channel).await
    {
        attempted += 1;
        results.push(remote);
    }

    if matches!(provider_filter, None | Some(ProviderKind::TukUi)) {
        attempted += 1;
        match TukUiClient::new() {
            Ok(client) => match client.search(trimmed, flavor, 2).await {
                Ok(mut list) => {
                    list.truncate(12);
                    results.extend(list);
                }
                Err(e) => errors.push(format!("TukUI: {e}")),
            },
            Err(e) => errors.push(format!("TukUI: {e}")),
        }
    }

    if matches!(provider_filter, None | Some(ProviderKind::WoWInterface)) {
        attempted += 1;
        match WoWInterfaceClient::new() {
            Ok(client) => match client
                .search(&wowi_cache_path(&paths), trimmed, 2, 15)
                .await
            {
                Ok(list) => results.extend(list),
                Err(e) => errors.push(format!("WoWInterface: {e}")),
            },
            Err(e) => errors.push(format!("WoWInterface: {e}")),
        }
    }

    let try_cf = match provider_filter {
        Some(ProviderKind::CurseForge) => true,
        None => !settings.curseforge_api_key.trim().is_empty(),
        _ => false,
    };
    if try_cf {
        attempted += 1;
        if settings.curseforge_api_key.trim().is_empty() {
            errors.push(curseforge_byok_error());
        } else {
            match CurseForgeClient::new(&settings.curseforge_api_key) {
                Ok(client) => match client
                    .search(&SearchQuery {
                        search_filter: (!trimmed.is_empty()).then(|| trimmed.to_string()),
                        game_version_type_id: vt_id,
                        sort_field: Some(2),
                        sort_order: Some("desc".to_string()),
                        page_size: Some(15),
                        index: Some(0),
                    })
                    .await
                {
                    Ok(list) => results.extend(list),
                    Err(e) => errors.push(format!("CurseForge: {e}")),
                },
                Err(e) => errors.push(format!("CurseForge: {e}")),
            }
        }
    }

    // Deduplicate by (provider, external_id)
    let mut seen = HashSet::new();
    results.retain(|r| seen.insert((r.provider.clone(), r.external_id.clone())));

    if results.is_empty() && attempted > 0 && !errors.is_empty() {
        return Err(errors.join(" • "));
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::UpsertInstallation;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_db(label: &str) -> (std::path::PathBuf, Database, WowInstallation) {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("wowrust_match_{label}_{}_{id}", std::process::id()));
        let db = Database::open(&dir.join("wowrust.db")).expect("open temp db");
        let inst = db
            .upsert_installation(&UpsertInstallation {
                name: "Retail".to_string(),
                flavor: "retail".to_string(),
                product_code: "wow".to_string(),
                root_path: r"C:\WoW\_retail_".to_string(),
                addons_path: r"C:\WoW\_retail_\Interface\AddOns".to_string(),
                game_version: Some("12.1.7".to_string()),
                curseforge_game_version_type_id: Some(517),
                is_sandbox: false,
                is_custom: false,
                custom_source_path: None,
            })
            .expect("insert installation");
        (dir, db, inst)
    }

    fn sample_remote(provider: &str, ext_id: &str, name: &str, allow_dist: bool) -> RemoteAddon {
        RemoteAddon {
            provider: provider.to_string(),
            external_id: ext_id.to_string(),
            name: name.to_string(),
            slug: Some(name.to_ascii_lowercase()),
            summary: Some("Updated summary".to_string()),
            author: Some("AuthorName".to_string()),
            website_url: Some(format!("https://example.com/{ext_id}")),
            source_url: None,
            thumbnail_url: Some("https://example.com/icon.png".to_string()),
            screenshots: Vec::new(),
            download_count: Some(1000),
            allow_distribution: allow_dist,
            latest_files: Vec::new(),
            categories: Vec::new(),
        }
    }

    fn sample_file(id: i64, display_name: &str, download_url: Option<&str>) -> RemoteFile {
        RemoteFile {
            id,
            addon_id: 1,
            display_name: display_name.to_string(),
            file_name: format!("addon-{display_name}.zip"),
            release_channel: ReleaseChannel::Release,
            file_date: None,
            file_length: Some(4096),
            download_url: download_url.map(ToString::to_string),
            game_versions: vec!["12.1.7".to_string()],
            game_version_type_ids: vec![517],
            modules: Vec::new(),
            is_available: true,
            required_dependencies: Vec::new(),
        }
    }

    #[test]
    fn links_unmatched_addon_and_preserves_folders_and_preferences() {
        let (dir, db, inst) = temp_db("link");

        let unmatched = db
            .upsert_addon(&UpsertAddon {
                installation_id: inst.id,
                provider: "curseforge".to_string(),
                external_id: None,
                name: "MyLocalAddon".to_string(),
                slug: None,
                author: None,
                summary: None,
                thumbnail_url: None,
                screenshots_json: "[]".to_string(),
                website_url: None,
                primary_folder: "MyLocalAddon".to_string(),
                folders_json: r#"["MyLocalAddon","MyLocalAddon_Options"]"#.to_string(),
                fingerprint: Some(424242),
                folder_stat_sig: Some("10:20:30".to_string()),
                installed_version: Some("1.0.0".to_string()),
                installed_file_id: None,
                latest_version: None,
                latest_file_id: None,
                latest_download_url: None,
                allow_distribution: true,
                release_channel: "beta".to_string(),
                status: "unmatched".to_string(),
                auto_update: true,
                is_ignored: false,
                last_checked_at: None,
            })
            .unwrap();

        let remote = sample_remote("github", "owner/MyLocalAddon", "MyLocalAddon", true);
        let latest = sample_file(9001, "v1.2.0", Some("https://github.com/owner/repo/a.zip"));

        let saved = persist_addon_provider_link(
            &db,
            &unmatched,
            ProviderKind::GitHub,
            &remote,
            Some(&latest),
            false,
        )
        .unwrap();

        assert_eq!(saved.provider, "github");
        assert_eq!(saved.external_id.as_deref(), Some("owner/MyLocalAddon"));
        assert_eq!(saved.primary_folder, "MyLocalAddon");
        assert_eq!(
            saved.folders(),
            vec!["MyLocalAddon", "MyLocalAddon_Options"]
        );
        assert_eq!(saved.fingerprint, Some(424242));
        assert_eq!(saved.folder_stat_sig.as_deref(), Some("10:20:30"));
        assert_eq!(saved.release_channel, "beta");
        assert!(saved.auto_update);
        assert!(saved.allow_distribution);
        assert_eq!(saved.latest_version.as_deref(), Some("v1.2.0"));
        assert_eq!(saved.latest_file_id, Some(9001));
        assert_eq!(
            saved.latest_download_url.as_deref(),
            Some("https://github.com/owner/repo/a.zip")
        );
        assert_eq!(saved.status, "update_available");

        let activities = db.list_addon_activities(saved.id, 10).unwrap();
        assert_eq!(activities.len(), 1);
        assert_eq!(activities[0].action, "link");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switches_manual_curseforge_addon_to_github_and_resets_file_id() {
        let (dir, db, inst) = temp_db("switch");

        let manual_cf = db
            .upsert_addon(&UpsertAddon {
                installation_id: inst.id,
                provider: "curseforge".to_string(),
                external_id: Some("999999".to_string()),
                name: "LockedAddon".to_string(),
                slug: Some("locked-addon".to_string()),
                author: Some("Author".to_string()),
                summary: Some("Manual only on CF".to_string()),
                thumbnail_url: None,
                screenshots_json: "[]".to_string(),
                website_url: Some("https://www.curseforge.com/wow/addons/locked-addon".to_string()),
                primary_folder: "LockedAddon".to_string(),
                folders_json: r#"["LockedAddon"]"#.to_string(),
                fingerprint: Some(111222),
                folder_stat_sig: Some("1:2:3".to_string()),
                installed_version: Some("2.0.0".to_string()),
                installed_file_id: Some(90_000_000), // High CF file ID
                latest_version: Some("2.1.0".to_string()),
                latest_file_id: Some(90_000_123),
                latest_download_url: None,
                allow_distribution: false,
                release_channel: "release".to_string(),
                status: "update_available".to_string(),
                auto_update: false,
                is_ignored: false,
                last_checked_at: None,
            })
            .unwrap();

        // GitHub asset ID is lower numerically than CF file ID; resetting installed_file_id ensures
        // version strings are compared instead of incompatible ID spaces.
        let gh_remote = sample_remote("github", "author/LockedAddon", "LockedAddon", true);
        let gh_same_ver = sample_file(
            500,
            "2.0.0",
            Some("https://github.com/author/LockedAddon/2.0.0.zip"),
        );

        let switched_same = persist_addon_provider_link(
            &db,
            &manual_cf,
            ProviderKind::GitHub,
            &gh_remote,
            Some(&gh_same_ver),
            true,
        )
        .unwrap();

        assert_eq!(switched_same.provider, "github");
        assert_eq!(
            switched_same.external_id.as_deref(),
            Some("author/LockedAddon")
        );
        assert!(switched_same.allow_distribution);
        assert_eq!(switched_same.installed_file_id, None);
        assert_eq!(switched_same.latest_file_id, Some(500));
        assert_eq!(switched_same.status, "up_to_date");

        // Now verify update detection works when GitHub has a newer version string even with low ID.
        let gh_new_ver = sample_file(
            501,
            "2.2.0",
            Some("https://github.com/author/LockedAddon/2.2.0.zip"),
        );
        let switched_new = persist_addon_provider_link(
            &db,
            &manual_cf,
            ProviderKind::GitHub,
            &gh_remote,
            Some(&gh_new_ver),
            true,
        )
        .unwrap();
        assert_eq!(switched_new.status, "update_available");
        assert_eq!(
            switched_new.latest_download_url.as_deref(),
            Some("https://github.com/author/LockedAddon/2.2.0.zip")
        );

        let activities = db.list_addon_activities(switched_new.id, 10).unwrap();
        assert!(activities.iter().any(|a| a.action == "switch_provider"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_to_manual_curseforge_clears_download_url() {
        let (dir, db, inst) = temp_db("manual_clear");

        let wowi = db
            .upsert_addon(&UpsertAddon {
                installation_id: inst.id,
                provider: "wowinterface".to_string(),
                external_id: Some("12345".to_string()),
                name: "SomeAddon".to_string(),
                slug: None,
                author: None,
                summary: None,
                thumbnail_url: None,
                screenshots_json: "[]".to_string(),
                website_url: None,
                primary_folder: "SomeAddon".to_string(),
                folders_json: r#"["SomeAddon"]"#.to_string(),
                fingerprint: None,
                folder_stat_sig: None,
                installed_version: Some("1.0".to_string()),
                installed_file_id: Some(100),
                latest_version: Some("1.0".to_string()),
                latest_file_id: Some(100),
                latest_download_url: Some("https://cdn.wowinterface.com/a.zip".to_string()),
                allow_distribution: true,
                release_channel: "release".to_string(),
                status: "up_to_date".to_string(),
                auto_update: false,
                is_ignored: false,
                last_checked_at: None,
            })
            .unwrap();

        let cf_manual = sample_remote("curseforge", "44444", "SomeAddon", false);
        let cf_file = sample_file(888, "1.1", Some("https://edge.forgecdn.net/ignored.zip"));
        let saved = persist_addon_provider_link(
            &db,
            &wowi,
            ProviderKind::CurseForge,
            &cf_manual,
            Some(&cf_file),
            true,
        )
        .unwrap();

        assert!(!saved.allow_distribution);
        assert_eq!(saved.latest_download_url, None);
        assert_eq!(saved.provider, "curseforge");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_provider_and_identifier_handles_urls_and_github_slugs() {
        let (p, id) =
            resolve_provider_and_identifier("curseforge", "https://github.com/foo/bar.git")
                .unwrap();
        assert_eq!(p, ProviderKind::GitHub);
        assert_eq!(id, "foo/bar");

        let (p, id) = resolve_provider_and_identifier(
            "github",
            "https://www.wowinterface.com/downloads/info24680-Test.html",
        )
        .unwrap();
        assert_eq!(p, ProviderKind::WoWInterface);
        assert_eq!(id, "24680");

        let (p, id) = resolve_provider_and_identifier("github", "funkydude/BugSack").unwrap();
        assert_eq!(p, ProviderKind::GitHub);
        assert_eq!(id, "funkydude/BugSack");

        assert!(resolve_provider_and_identifier("github", "   ").is_err());
    }

    #[test]
    fn curseforge_byok_error_links_console_and_mentions_free_providers() {
        let msg = curseforge_byok_error();
        assert!(msg.contains("https://console.curseforge.com"));
        assert!(msg.contains("GitHub"));
        assert!(msg.contains("WoWInterface"));
        assert!(msg.contains("TukUI"));
    }
}
