//! High-level async workflows bridging SQLite, WoW filesystem operations, and addon providers.

pub mod catalog;
pub mod install;
pub mod matching;
pub mod profile;
pub mod scan;
pub mod update;
pub mod watch;

use std::path::{Path, PathBuf};

use crate::db::{
    AddonActivity, AppSettingsSnapshot, CustomWowPath, Database, InstalledAddon,
    UpsertInstallation, WowInstallation,
};
use crate::logging;
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::{AddonScreenshot, GameVersionType, ReleaseChannel, RemoteAddon, RemoteFile};
use crate::wow::detector;
use crate::wow::toc::TocMetadata;

pub use catalog::{
    fetch_installed_addon_detail, fetch_remote_addon_detail, search_addons, test_curseforge_key,
    test_wago_key,
};
pub use install::{install_or_update_addon_with_progress, uninstall_addon};
pub use profile::{export_profile_with_picker, import_profile_with_picker};
pub use scan::scan_installation;
pub use update::check_updates;
pub use watch::{ManualDownloadRequest, manual_download_and_install_with_progress};

pub(crate) const FINGERPRINT_CHUNK_SIZE: usize = 100;
pub(crate) const MOD_BATCH_CHUNK_SIZE: usize = 50;

#[derive(Debug, Clone)]
pub enum AddonTransferStage {
    Queued,
    Preparing,
    WaitingForDownload {
        file_name: String,
        remaining_secs: u64,
    },
    Downloading {
        downloaded: u64,
        total: Option<u64>,
    },
    Extracting,
}

impl AddonTransferStage {
    pub fn fraction(&self) -> f32 {
        match self {
            Self::Queued => 0.0,
            Self::Preparing => 0.06,
            Self::WaitingForDownload { .. } => 0.30,
            Self::Downloading { downloaded, total } => match total {
                Some(t) if *t > 0 => 0.08 + 0.80 * (*downloaded as f32 / *t as f32).clamp(0.0, 1.0),
                _ => 0.45,
            },
            Self::Extracting => 0.94,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Queued => "Queued".to_string(),
            Self::Preparing => "Preparing...".to_string(),
            Self::WaitingForDownload {
                file_name,
                remaining_secs,
            } => {
                let short: String = file_name.chars().take(12).collect();
                let suffix = if file_name.chars().count() > 12 {
                    "…"
                } else {
                    ""
                };
                format!(
                    "Waiting {short}{suffix} ({}:{:02})",
                    remaining_secs / 60,
                    remaining_secs % 60
                )
            }
            Self::Downloading {
                downloaded,
                total: Some(total),
            } if *total > 0 => {
                let pct = ((*downloaded as f64 / *total as f64) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u32;
                format!(
                    "{pct}% • {} / {}",
                    format_bytes(*downloaded),
                    format_bytes(*total)
                )
            }
            Self::Downloading { downloaded, .. } => {
                format!("Downloading {}...", format_bytes(*downloaded))
            }
            Self::Extracting => "Installing...".to_string(),
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1_024 {
        format!("{} KB", (bytes as f64 / 1_024.0).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Debug, Clone)]
pub struct AppSnapshot {
    pub installations: Vec<WowInstallation>,
    pub custom_wow_paths: Vec<CustomWowPath>,
    pub active_installation_id: Option<i64>,
    pub addons: Vec<InstalledAddon>,
    pub activities: Vec<AddonActivity>,
    pub settings: AppSettingsSnapshot,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AddonDetailData {
    pub installed_addon: Option<InstalledAddon>,
    pub provider: String,
    pub external_id: Option<String>,
    pub name: String,
    pub author: Option<String>,
    pub version_label: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub changelog: Option<String>,
    pub thumbnail_url: Option<String>,
    pub website_url: Option<String>,
    pub screenshots: Vec<AddonScreenshot>,
    pub download_count: Option<u64>,
    pub allow_distribution: bool,
    pub activities: Vec<AddonActivity>,
}

pub(crate) fn wowi_cache_path(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("wowi_filelist.json")
}

pub(crate) fn non_empty_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn default_game_version_type_id(flavor: &str) -> Option<i64> {
    match flavor {
        "retail" | "xptr" | "beta" => Some(517),
        "forever" => Some(88568),
        "classic_era" => Some(67408),
        "classic" => Some(79434),
        _ => None,
    }
}

fn match_version_type_id(flavor: &str, version_types: &[GameVersionType]) -> Option<i64> {
    let target_slugs: &[&str] = match flavor {
        "retail" | "xptr" | "beta" => &["game", "wow-retail", "wow_retail", "retail"],
        "forever" => &["wow-forever", "wow_forever", "forever"],
        "classic_era" => &["wow-classic", "wow_classic", "classic"],
        "classic" => &[
            "wow-mists-of-pandaria-classic",
            "wow-cataclysm-classic",
            "wow-classic",
        ],
        _ => &[],
    };
    for slug in target_slugs {
        if let Some(found) = version_types
            .iter()
            .find(|vt| vt.slug.eq_ignore_ascii_case(slug))
        {
            return Some(found.id);
        }
    }
    default_game_version_type_id(flavor)
}

pub fn select_latest_file_strict(
    files: &[RemoteFile],
    game_version_type_id: Option<i64>,
    channel: ReleaseChannel,
) -> Option<&RemoteFile> {
    let filter_by_flavor = |f: &&RemoteFile| -> bool {
        if !f.is_available {
            return false;
        }
        match game_version_type_id {
            Some(vt) => f.game_version_type_ids.contains(&vt),
            None => true,
        }
    };

    let mut matching: Vec<&RemoteFile> = files
        .iter()
        .filter(|f| filter_by_flavor(f) && channel.allows(f.release_channel))
        .collect();

    if matching.is_empty() {
        matching = files.iter().filter(filter_by_flavor).collect();
    }

    matching.into_iter().max_by_key(|f| f.id)
}

pub fn select_latest_file(
    files: &[RemoteFile],
    game_version_type_id: Option<i64>,
    channel: ReleaseChannel,
) -> Option<&RemoteFile> {
    select_latest_file_strict(files, game_version_type_id, channel)
        .or_else(|| files.iter().filter(|f| f.is_available).max_by_key(|f| f.id))
}

pub(crate) async fn resolve_latest_file(
    client: &CurseForgeClient,
    remote: &RemoteAddon,
    game_version_type_id: Option<i64>,
    channel: ReleaseChannel,
) -> Option<RemoteFile> {
    if let Some(f) = select_latest_file_strict(&remote.latest_files, game_version_type_id, channel)
    {
        return Some(f.clone());
    }
    if game_version_type_id.is_some()
        && let Ok(files) = client
            .get_addon_files(&remote.external_id, game_version_type_id)
            .await
        && let Some(f) = select_latest_file_strict(&files, game_version_type_id, channel)
    {
        return Some(f.clone());
    }
    select_latest_file(&remote.latest_files, None, channel).cloned()
}

pub(crate) fn is_update_available(
    installed_file_id: Option<i64>,
    installed_version: Option<&str>,
    latest: &RemoteFile,
) -> bool {
    if let Some(inst_fid) = installed_file_id {
        return latest.id > inst_fid;
    }
    if let Some(inst_ver) = installed_version {
        let a = inst_ver.trim().trim_start_matches(['v', 'V']);
        let b = latest.display_name.trim().trim_start_matches(['v', 'V']);
        let c = latest.file_name.trim();
        return !a.is_empty() && a != b && !c.contains(a);
    }
    false
}

pub fn compute_addon_status(
    is_ignored: bool,
    external_id: Option<&str>,
    update_available: bool,
) -> String {
    if is_ignored {
        "ignored".to_string()
    } else if external_id.is_none() {
        "unmatched".to_string()
    } else if update_available {
        "update_available".to_string()
    } else {
        "up_to_date".to_string()
    }
}

pub(crate) fn sanitize_filename_part(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "addon".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub(crate) fn toc_title(toc: Option<&TocMetadata>, fallback: &str) -> String {
    toc.and_then(|t| t.clean_title.as_deref().or(t.title.as_deref()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

pub async fn load_snapshot(
    paths: &AppPaths,
    active_installation_id: Option<i64>,
    auto_detect_if_empty: bool,
) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let mut installations = db.list_installations().map_err(|e| e.to_string())?;
    let mut message = None;

    if installations.is_empty() && auto_detect_if_empty {
        let count = detect_and_sync_inner(&db, &settings).await?;
        installations = db.list_installations().map_err(|e| e.to_string())?;
        if count > 0 {
            message = Some(format!(
                "Detected {count} World of Warcraft installation(s)."
            ));
        }
    }

    let chosen_id = active_installation_id
        .filter(|id| installations.iter().any(|i| i.id == *id))
        .or_else(|| installations.first().map(|i| i.id));

    let addons = if let Some(id) = chosen_id {
        db.list_addons(id).map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    let activities = db.list_activities(100).map_err(|e| e.to_string())?;
    let custom_wow_paths = db.list_custom_wow_paths().map_err(|e| e.to_string())?;

    Ok(AppSnapshot {
        installations,
        custom_wow_paths,
        active_installation_id: chosen_id,
        addons,
        activities,
        settings,
        message,
    })
}

async fn detect_and_sync_inner(
    db: &Database,
    settings: &AppSettingsSnapshot,
) -> Result<usize, String> {
    let configured_path = Path::new(settings.wow_base_path.trim());
    let mut auto_detected =
        detector::detect_installations(configured_path).map_err(|e| e.to_string())?;
    if auto_detected.is_empty() {
        auto_detected = detector::detect_default_installations().map_err(|e| e.to_string())?;
    }

    let custom_entries = db.list_custom_wow_paths().map_err(|e| e.to_string())?;
    let mut custom_detected = Vec::new();
    for entry in &custom_entries {
        match detector::resolve_custom_path(Path::new(&entry.path)) {
            Ok(found) => {
                for inst in found {
                    custom_detected.push((inst, entry.path.clone()));
                }
            }
            Err(err) => {
                logging::warn(
                    "detector",
                    format!(
                        "Custom WoW folder '{}' is invalid or unavailable: {err}",
                        entry.path
                    ),
                );
            }
        }
    }

    let merged = detector::merge_and_deduplicate_installations(auto_detected, custom_detected);

    let client = if !settings.curseforge_api_key.trim().is_empty() {
        CurseForgeClient::new(&settings.curseforge_api_key).ok()
    } else {
        None
    };
    let vt_list = match client {
        Some(client) => client.get_version_types().await.unwrap_or_default(),
        None => Vec::new(),
    };

    for (item, is_custom, custom_source_path) in &merged {
        let vt_id = match_version_type_id(&item.flavor, &vt_list);
        db.upsert_installation(&UpsertInstallation {
            name: item.name.clone(),
            flavor: item.flavor.clone(),
            product_code: item.product_code.clone(),
            root_path: item.root_path.to_string_lossy().into_owned(),
            addons_path: item.addons_path.to_string_lossy().into_owned(),
            game_version: item.game_version.clone(),
            curseforge_game_version_type_id: vt_id,
            is_sandbox: false,
            is_custom: *is_custom,
            custom_source_path: custom_source_path.clone(),
        })
        .map_err(|e| e.to_string())?;
    }

    let auto_count = merged.iter().filter(|(_, is_c, _)| !*is_c).count();
    let custom_count = merged.len().saturating_sub(auto_count);
    logging::info(
        "detector",
        format!(
            "Synced {} WoW installation(s) ({auto_count} auto-detected, {custom_count} custom).",
            merged.len()
        ),
    );

    Ok(merged.len())
}

pub async fn detect_clients(
    paths: AppPaths,
    active_id: Option<i64>,
) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let count = detect_and_sync_inner(&db, &settings).await?;
    let mut snap = load_snapshot(&paths, active_id, false).await?;
    snap.message = Some(if count > 0 {
        format!("Detected {count} World of Warcraft installation(s).")
    } else {
        format!(
            "No WoW installations found at '{}'. Check Settings path or add a custom folder.",
            settings.wow_base_path
        )
    });
    Ok(snap)
}

pub async fn add_custom_wow_folder(
    paths: AppPaths,
    raw_path: String,
    active_id: Option<i64>,
) -> Result<AppSnapshot, String> {
    let trimmed = raw_path.trim().trim_matches('"').to_string();
    let resolved = detector::resolve_custom_path(Path::new(&trimmed)).map_err(|e| {
        logging::warn(
            "custom_folder",
            format!("Rejected custom WoW folder '{trimmed}': {e}"),
        );
        e.to_string()
    })?;

    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let existing_installs = db.list_installations().map_err(|e| e.to_string())?;
    let existing_keys: std::collections::HashSet<String> = existing_installs
        .iter()
        .map(|i| detector::normalize_path_key(Path::new(&i.addons_path)))
        .collect();

    let new_items: Vec<_> = resolved
        .iter()
        .filter(|inst| !existing_keys.contains(&detector::normalize_path_key(&inst.addons_path)))
        .collect();

    if new_items.is_empty() {
        let mut snap = load_snapshot(&paths, active_id, false).await?;
        snap.message = Some(format!(
            "All WoW client(s) under '{trimmed}' are already tracked."
        ));
        return Ok(snap);
    }

    let label = new_items
        .first()
        .map(|i| i.name.as_str())
        .filter(|n| !n.is_empty());
    let stored_path = detector::strip_verbatim_prefix(PathBuf::from(&trimmed))
        .to_string_lossy()
        .into_owned();
    db.add_custom_wow_path(&stored_path, label)
        .map_err(|e| e.to_string())?;

    let settings = db.load_settings().map_err(|e| e.to_string())?;
    detect_and_sync_inner(&db, &settings).await?;

    let added_key = detector::normalize_path_key(&new_items[0].addons_path);
    let updated_installs = db.list_installations().map_err(|e| e.to_string())?;
    let select_id = updated_installs
        .iter()
        .find(|i| detector::normalize_path_key(Path::new(&i.addons_path)) == added_key)
        .map(|i| i.id)
        .or(active_id);

    logging::info(
        "custom_folder",
        format!(
            "Added custom WoW folder '{stored_path}' ({} new installation(s)).",
            new_items.len()
        ),
    );

    let mut snap = load_snapshot(&paths, select_id, false).await?;
    snap.message = Some(format!(
        "Added {} custom WoW installation(s) from '{stored_path}'.",
        new_items.len()
    ));
    Ok(snap)
}

pub async fn remove_custom_wow_folder(
    paths: AppPaths,
    source_path: String,
    active_id: Option<i64>,
) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let removed_installs = db
        .delete_installations_by_custom_source(&source_path)
        .map_err(|e| e.to_string())?;
    db.remove_custom_wow_path(&source_path)
        .map_err(|e| e.to_string())?;

    logging::info(
        "custom_folder",
        format!(
            "Removed custom WoW folder tracking entry '{source_path}' ({removed_installs} installation row(s); game files untouched)."
        ),
    );

    let mut snap = load_snapshot(&paths, active_id, false).await?;
    snap.message = Some(format!(
        "Removed custom folder '{source_path}' from WowRust (no game files deleted)."
    ));
    Ok(snap)
}

pub async fn browse_for_wow_folder() -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(|| {
        detector::pick_folder_dialog("Select World of Warcraft root, flavor, or AddOns folder")
            .map(|opt| opt.map(|p| p.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| format!("Folder picker task failed: {e}"))?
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
    fn maps_forever_and_classic_era_version_types_accurately() {
        assert_eq!(default_game_version_type_id("forever"), Some(88568));
        assert_eq!(default_game_version_type_id("classic_era"), Some(67408));
        assert_eq!(default_game_version_type_id("retail"), Some(517));
    }

    #[test]
    fn strict_file_selector_never_leaks_other_flavors() {
        let retail_and_tbc = vec![sample_file(200, vec![517]), sample_file(201, vec![73246])];
        assert!(
            select_latest_file_strict(&retail_and_tbc, Some(88568), ReleaseChannel::Release)
                .is_none()
        );

        let with_forever = vec![
            sample_file(200, vec![517]),
            sample_file(199, vec![88568]),
            sample_file(201, vec![73246]),
        ];
        let picked =
            select_latest_file_strict(&with_forever, Some(88568), ReleaseChannel::Release).unwrap();
        assert_eq!(picked.id, 199);
    }
}
