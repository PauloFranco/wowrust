//! High-level async workflows bridging SQLite, WoW filesystem operations, and CurseForge API v1.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use chrono::Utc;

use crate::db::{
    AddonActivity, AppSettingsSnapshot, Database, InstalledAddon, UpsertAddon, UpsertInstallation,
    WowInstallation,
};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::github::GitHubClient;
use crate::providers::wago::{self, WagoClient, WagoMatchInput, WagoScanAddon};
use crate::providers::wowinterface::{self, WoWInterfaceClient, WowiListEntry};
use crate::providers::{
    AddonScreenshot, FingerprintMatch, GameVersionType, ProviderKind, ReleaseChannel, RemoteAddon,
    RemoteFile, SearchQuery,
};
use crate::wow::detector;
use crate::wow::fingerprint::{self, CachedFolderSig, ScannedFolder};
use crate::wow::installer;
use crate::wow::toc::{self, TocMetadata};

const FINGERPRINT_CHUNK_SIZE: usize = 100;
const MOD_BATCH_CHUNK_SIZE: usize = 50;
const SANDBOX_PREFERRED: &[&str] = &[
    "Auctionator",
    "!BugGrabber",
    "BugSack",
    "AdvancedInterfaceOptions",
    "CityGuide",
    "AlterEgo",
];

#[derive(Debug, Clone)]
pub enum AddonTransferStage {
    Queued,
    Preparing,
    WaitingForDownload {
        file_name: String,
        remaining_secs: u64,
    },
    Downloading { downloaded: u64, total: Option<u64> },
    Extracting,
}

impl AddonTransferStage {
    pub fn fraction(&self) -> f32 {
        match self {
            Self::Queued => 0.0,
            Self::Preparing => 0.06,
            Self::WaitingForDownload { .. } => 0.30,
            Self::Downloading { downloaded, total } => match total {
                Some(t) if *t > 0 => {
                    0.08 + 0.80 * (*downloaded as f32 / *t as f32).clamp(0.0, 1.0)
                }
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

fn wowi_cache_path(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("wowi_filelist.json")
}

fn non_empty_token(raw: &str) -> Option<String> {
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

pub fn pick_primary_folder(folders: &[&ScannedFolder], remote: Option<&RemoteAddon>) -> String {
    if let Some(r) = remote {
        let slug = r.slug.as_deref().unwrap_or("");
        if let Some(exact) = folders.iter().find(|f| {
            f.folder_name.eq_ignore_ascii_case(&r.name)
                || (!slug.is_empty() && f.folder_name.eq_ignore_ascii_case(slug))
        }) {
            return exact.folder_name.clone();
        }
    }
    if let Some(core) = folders
        .iter()
        .find(|f| f.folder_name.to_ascii_lowercase().ends_with("-core"))
    {
        return core.folder_name.clone();
    }
    folders
        .iter()
        .map(|f| f.folder_name.clone())
        .min_by_key(|n| (n.len(), n.to_ascii_lowercase()))
        .unwrap_or_default()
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

async fn resolve_latest_file(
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

fn is_update_available(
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

fn sanitize_filename_part(input: &str) -> String {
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

fn toc_title(toc: Option<&TocMetadata>, fallback: &str) -> String {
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

    Ok(AppSnapshot {
        installations,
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
    let mut detected =
        detector::detect_installations(configured_path).map_err(|e| e.to_string())?;
    if detected.is_empty() {
        detected = detector::detect_default_installations().map_err(|e| e.to_string())?;
    }

    let client = if !settings.curseforge_api_key.trim().is_empty() {
        CurseForgeClient::new(&settings.curseforge_api_key).ok()
    } else {
        None
    };
    let vt_list = match client {
        Some(client) => client.get_version_types().await.unwrap_or_default(),
        None => Vec::new(),
    };

    for item in &detected {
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
        })
        .map_err(|e| e.to_string())?;
    }

    Ok(detected.len())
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
            "No WoW installations found at '{}'. Check Settings path.",
            settings.wow_base_path
        )
    });
    Ok(snap)
}

pub async fn create_sandbox(paths: AppPaths) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let _ = detect_and_sync_inner(&db, &settings).await?;
    let installations = db.list_installations().map_err(|e| e.to_string())?;

    let source = installations
        .iter()
        .find(|i| !i.is_sandbox && i.flavor == "retail")
        .or_else(|| installations.iter().find(|i| !i.is_sandbox))
        .cloned()
        .ok_or_else(|| "No WoW installation detected to copy addons into Sandbox.".to_string())?;

    let copied = installer::create_sandbox(
        Path::new(&source.addons_path),
        &paths.sandbox_addons_dir,
        SANDBOX_PREFERRED,
        6,
    )
    .await
    .map_err(|e| e.to_string())?;

    let root_path = paths
        .sandbox_addons_dir
        .parent()
        .unwrap_or(&paths.data_dir)
        .to_string_lossy()
        .into_owned();

    let sandbox = db
        .upsert_installation(&UpsertInstallation {
            name: format!("{} Sandbox", source.name),
            flavor: source.flavor.clone(),
            product_code: source.product_code.clone(),
            root_path,
            addons_path: paths.sandbox_addons_dir.to_string_lossy().into_owned(),
            game_version: source.game_version.clone(),
            curseforge_game_version_type_id: source
                .curseforge_game_version_type_id
                .or_else(|| default_game_version_type_id(&source.flavor)),
            is_sandbox: true,
        })
        .map_err(|e| e.to_string())?;

    let mut snap = scan_installation(paths, sandbox.id).await?;
    snap.message = Some(format!(
        "Safe Test Sandbox ready with {} copied addon(s) and scanned.",
        copied.len()
    ));
    Ok(snap)
}

pub async fn scan_installation(
    paths: AppPaths,
    installation_id: i64,
) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let settings = db.load_settings().map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;
    let existing = db.list_addons(installation_id).map_err(|e| e.to_string())?;

    let mut cached_sigs: HashMap<String, CachedFolderSig> = HashMap::new();
    let mut existing_by_ext: HashMap<String, InstalledAddon> = HashMap::new();
    let mut existing_by_folder: HashMap<String, InstalledAddon> = HashMap::new();

    for addon in existing {
        if let Some(ref sig) = addon.folder_stat_sig {
            let fp = addon.fingerprint.and_then(|v| u32::try_from(v).ok());
            cached_sigs.insert(
                addon.primary_folder.clone(),
                CachedFolderSig {
                    stat_sig: sig.clone(),
                    fingerprint: fp,
                },
            );
        }
        if let Some(ref ext) = addon.external_id {
            existing_by_ext
                .entry(format!("{}:{ext}", addon.provider))
                .or_insert_with(|| addon.clone());
        }
        existing_by_folder.insert(addon.primary_folder.clone(), addon);
    }

    let scanned = fingerprint::scan_addons_dir(Path::new(&installation.addons_path), &cached_sigs)
        .await
        .map_err(|e| e.to_string())?;

    let mut matched_groups: BTreeMap<String, Vec<&ScannedFolder>> = BTreeMap::new();
    let mut matched_files: HashMap<String, RemoteFile> = HashMap::new();
    let mut remote_addons: HashMap<String, RemoteAddon> = HashMap::new();
    let mut unmatched_folders: Vec<&ScannedFolder> = Vec::new();
    let mut provider_note: Option<String> = None;

    let mut cf_client: Option<CurseForgeClient> = None;
    if !settings.curseforge_api_key.trim().is_empty() {
        match CurseForgeClient::new(&settings.curseforge_api_key) {
            Ok(client) => {
                cf_client = Some(client.clone());
                let mut unique_fps = Vec::new();
                let mut seen_fps = BTreeSet::new();
                for f in &scanned {
                    if let Some(fp) = f.fingerprint
                        && seen_fps.insert(fp)
                    {
                        unique_fps.push(fp);
                    }
                }

                let mut all_matches: Vec<FingerprintMatch> = Vec::new();
                for chunk in unique_fps.chunks(FINGERPRINT_CHUNK_SIZE) {
                    match client.match_fingerprints(chunk).await {
                        Ok(res) => {
                            all_matches.extend(res.exact_matches);
                            all_matches.extend(res.partial_matches);
                        }
                        Err(err) => {
                            provider_note = Some(format!("CurseForge match warning: {err}"));
                            break;
                        }
                    }
                }

                let mut fp_to_match: HashMap<u32, FingerprintMatch> = HashMap::new();
                let mut mod_folder_to_match: HashMap<String, FingerprintMatch> = HashMap::new();

                for m in all_matches {
                    for module in &m.file.modules {
                        fp_to_match
                            .entry(module.fingerprint)
                            .or_insert_with(|| m.clone());
                        mod_folder_to_match
                            .entry(module.name.to_ascii_lowercase())
                            .or_insert_with(|| m.clone());
                    }
                }

                let mut need_toc_fallback = Vec::new();
                for folder in &scanned {
                    let hit = folder
                        .fingerprint
                        .and_then(|fp| fp_to_match.get(&fp).cloned())
                        .or_else(|| {
                            mod_folder_to_match
                                .get(&folder.folder_name.to_ascii_lowercase())
                                .cloned()
                        });

                    if let Some(m) = hit {
                        matched_groups
                            .entry(m.external_id.clone())
                            .or_default()
                            .push(folder);
                        matched_files.entry(m.external_id.clone()).or_insert(m.file);
                    } else {
                        need_toc_fallback.push(folder);
                    }
                }

                let mut toc_fallback_ids = BTreeSet::new();
                for folder in &need_toc_fallback {
                    if let Some(id) = folder
                        .toc
                        .as_ref()
                        .and_then(|t| t.curse_project_id.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                    {
                        toc_fallback_ids.insert(id.to_string());
                    }
                }

                let mut all_ext_ids: BTreeSet<String> = matched_groups.keys().cloned().collect();
                all_ext_ids.extend(toc_fallback_ids);
                let ext_vec: Vec<String> = all_ext_ids.into_iter().collect();

                for chunk in ext_vec.chunks(MOD_BATCH_CHUNK_SIZE) {
                    if let Ok(list) = client.get_addons_batch(chunk).await {
                        for remote in list {
                            remote_addons.insert(remote.external_id.clone(), remote);
                        }
                    }
                }

                let mut remote_module_folder_to_ext: HashMap<String, String> = HashMap::new();
                let mut matched_name_to_ext: HashMap<String, String> = HashMap::new();
                for (ext_id, folders) in &matched_groups {
                    if let Some(remote) = remote_addons.get(ext_id) {
                        matched_name_to_ext
                            .entry(remote.name.to_ascii_lowercase())
                            .or_insert_with(|| ext_id.clone());
                        if let Some(ref slug) = remote.slug
                            && !slug.trim().is_empty()
                        {
                            matched_name_to_ext
                                .entry(slug.to_ascii_lowercase())
                                .or_insert_with(|| ext_id.clone());
                        }
                        for file in &remote.latest_files {
                            for module in &file.modules {
                                remote_module_folder_to_ext
                                    .entry(module.name.to_ascii_lowercase())
                                    .or_insert_with(|| ext_id.clone());
                            }
                        }
                    }
                    for f in folders {
                        matched_name_to_ext
                            .entry(f.folder_name.to_ascii_lowercase())
                            .or_insert_with(|| ext_id.clone());
                    }
                }

                for folder in need_toc_fallback {
                    let toc_id = folder
                        .toc
                        .as_ref()
                        .and_then(|t| t.curse_project_id.as_deref())
                        .map(str::trim)
                        .filter(|ext| remote_addons.contains_key(*ext))
                        .map(str::to_string);
                    let resolved_ext = toc_id
                        .or_else(|| {
                            remote_module_folder_to_ext
                                .get(&folder.folder_name.to_ascii_lowercase())
                                .cloned()
                        })
                        .or_else(|| {
                            folder
                                .toc
                                .as_ref()
                                .and_then(|t| t.part_of.as_deref())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .and_then(|p| matched_name_to_ext.get(&p.to_ascii_lowercase()).cloned())
                        });

                    if let Some(ext_id) = resolved_ext {
                        matched_groups.entry(ext_id).or_default().push(folder);
                    } else {
                        unmatched_folders.push(folder);
                    }
                }
            }
            Err(err) => {
                provider_note = Some(err.to_string());
                unmatched_folders = scanned.iter().collect();
            }
        }
    } else if settings.wago_api_key.trim().is_empty() {
        provider_note = Some(
            "No CurseForge or Wago API key configured — using WoWInterface, GitHub, & local TOCs."
                .to_string(),
        );
        unmatched_folders = scanned.iter().collect();
    } else {
        unmatched_folders = scanned.iter().collect();
    }

    let default_channel = ReleaseChannel::from_str_lossy(&settings.default_release_channel);
    let wago_client = if !settings.wago_api_key.trim().is_empty() {
        match WagoClient::new(&settings.wago_api_key) {
            Ok(c) => Some(c),
            Err(err) => {
                append_note(&mut provider_note, format!("Wago init warning: {err}"));
                None
            }
        }
    } else {
        None
    };

    let mut wago_by_fp: HashMap<String, WagoScanAddon> = HashMap::new();
    let mut wago_by_id: HashMap<String, WagoScanAddon> = HashMap::new();
    let mut wago_by_cf: HashMap<String, WagoScanAddon> = HashMap::new();
    let mut wago_by_folder: HashMap<String, WagoScanAddon> = HashMap::new();

    if let Some(ref client) = wago_client {
        let mut wago_inputs: Vec<WagoMatchInput> = Vec::new();
        let mut seen_input_folders: BTreeSet<String> = BTreeSet::new();

        for (ext_id, folders) in &matched_groups {
            if remote_addons
                .get(ext_id)
                .is_some_and(|r| !r.allow_distribution)
                && let Some(first) = folders.first()
                && seen_input_folders.insert(first.folder_name.to_ascii_lowercase())
            {
                wago_inputs.push(to_wago_match_input(first));
            }
        }
        for folder in &unmatched_folders {
            if seen_input_folders.insert(folder.folder_name.to_ascii_lowercase()) {
                wago_inputs.push(to_wago_match_input(folder));
            }
        }

        for chunk in wago_inputs.chunks(FINGERPRINT_CHUNK_SIZE) {
            match client.match_addons(&installation.flavor, chunk).await {
                Ok(list) => {
                    for waddon in list {
                        wago_by_id
                            .entry(waddon.id.trim().to_string())
                            .or_insert_with(|| waddon.clone());
                        if let Some(ref wid) = waddon.wago
                            && !wid.trim().is_empty()
                        {
                            wago_by_id
                                .entry(wid.trim().to_string())
                                .or_insert_with(|| waddon.clone());
                        }
                        if let Some(ref cfid) = waddon.cf
                            && !cfid.trim().is_empty()
                        {
                            wago_by_cf
                                .entry(cfid.trim().to_string())
                                .or_insert_with(|| waddon.clone());
                        }
                        for (mod_folder, mod_info) in &waddon.modules {
                            if !mod_folder.trim().is_empty() {
                                wago_by_folder
                                    .entry(mod_folder.to_ascii_lowercase())
                                    .or_insert_with(|| waddon.clone());
                            }
                            if let Some(ref hash) = mod_info.hash
                                && !hash.trim().is_empty()
                            {
                                wago_by_fp
                                    .entry(hash.trim().to_string())
                                    .or_insert_with(|| waddon.clone());
                            }
                        }
                    }
                }
                Err(err) => {
                    append_note(&mut provider_note, format!("Wago match warning: {err}"));
                    break;
                }
            }
        }
    }

    let wowi_client = WoWInterfaceClient::new().ok();
    let wowi_entries: Vec<WowiListEntry> = match wowi_client.as_ref() {
        Some(client) => client
            .get_filelist(&wowi_cache_path(&paths))
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let gh_client = GitHubClient::new(non_empty_token(&settings.github_token)).ok();
    let mut gh_budget: usize = if non_empty_token(&settings.github_token).is_some() {
        24
    } else {
        12
    };
    let mut gh_cache: HashMap<String, Option<RemoteAddon>> = HashMap::new();

    struct MatchedScanGroup<'a> {
        provider: String,
        external_id: String,
        folders: Vec<&'a ScannedFolder>,
        remote: Option<RemoteAddon>,
        matched_file: Option<RemoteFile>,
    }

    let mut final_groups: Vec<MatchedScanGroup<'_>> = Vec::new();

    for (ext_id, folders) in matched_groups {
        let cf_remote = remote_addons.get(&ext_id).cloned();
        let matched_file = matched_files.get(&ext_id).cloned();

        if cf_remote.as_ref().is_some_and(|r| !r.allow_distribution) {
            let primary_folder = pick_primary_folder(&folders, cf_remote.as_ref());
            let primary_entry = folders
                .iter()
                .find(|f| f.folder_name == primary_folder)
                .copied()
                .unwrap_or(folders[0]);
            let wowi_id = primary_entry
                .toc
                .as_ref()
                .and_then(|t| t.wowi_id.as_deref());
            let toc_title_opt = primary_entry
                .toc
                .as_ref()
                .and_then(|t| t.clean_title.as_deref().or(t.title.as_deref()));

            if wago_client.is_some() {
                let wago_hit = primary_entry
                    .fingerprint
                    .and_then(|fp| wago_by_fp.get(&fp.to_string()))
                    .or_else(|| {
                        primary_entry
                            .toc
                            .as_ref()
                            .and_then(|t| t.wago_id.as_deref())
                            .and_then(|wid| wago_by_id.get(wid.trim()))
                    })
                    .or_else(|| wago_by_cf.get(ext_id.trim()))
                    .or_else(|| {
                        folders.iter().find_map(|f| {
                            f.fingerprint.and_then(|fp| wago_by_fp.get(&fp.to_string()))
                        })
                    })
                    .or_else(|| wago_by_folder.get(&primary_folder.to_ascii_lowercase()));

                if let Some(waddon) = wago_hit
                    && wago::select_release_for_channel(&waddon.recent_releases, default_channel)
                        .and_then(|(rel, _)| rel.link.as_deref())
                        .is_some_and(|l| !l.trim().is_empty())
                {
                    final_groups.push(MatchedScanGroup {
                        provider: "wago".to_string(),
                        external_id: waddon.id.clone(),
                        folders,
                        remote: Some(wago::scan_addon_to_remote(waddon, default_channel)),
                        matched_file: wago::scan_matched_file(waddon),
                    });
                    continue;
                }
            }

            if let Some(ref client) = wowi_client
                && let Some(entry) = wowinterface::match_folder_in_filelist(
                    &wowi_entries,
                    &primary_folder,
                    toc_title_opt,
                    wowi_id,
                )
                && let Ok(wowi_remote) = client.get_addon(&entry.id.to_string()).await
            {
                final_groups.push(MatchedScanGroup {
                    provider: "wowinterface".to_string(),
                    external_id: wowi_remote.external_id.clone(),
                    folders,
                    remote: Some(wowi_remote),
                    matched_file: None,
                });
                continue;
            }

            let gh_repo = primary_entry
                .toc
                .as_ref()
                .and_then(|t| t.github_repo.clone())
                .or_else(|| {
                    folders
                        .iter()
                        .find_map(|f| f.toc.as_ref().and_then(|t| t.github_repo.clone()))
                })
                .or_else(|| {
                    cf_remote
                        .as_ref()
                        .and_then(|r| r.source_url.as_deref())
                        .and_then(GitHubClient::parse_repo_slug)
                });
            if let Some(repo) = gh_repo
                && let Some(ref client) = gh_client
                && let Some(gh_remote) = fetch_github_cached(
                    client,
                    &repo,
                    &installation.flavor,
                    default_channel,
                    &mut gh_budget,
                    &mut gh_cache,
                )
                .await
            {
                final_groups.push(MatchedScanGroup {
                    provider: "github".to_string(),
                    external_id: gh_remote.external_id.clone(),
                    folders,
                    remote: Some(gh_remote),
                    matched_file: None,
                });
                continue;
            }
        }

        final_groups.push(MatchedScanGroup {
            provider: "curseforge".to_string(),
            external_id: ext_id,
            folders,
            remote: cf_remote,
            matched_file,
        });
    }

    let mut wago_matched_map: BTreeMap<String, (&WagoScanAddon, Vec<&ScannedFolder>)> =
        BTreeMap::new();
    let mut after_wago_primary: Vec<&ScannedFolder> = Vec::new();

    if wago_client.is_some() {
        for folder in unmatched_folders {
            let hit = folder
                .fingerprint
                .and_then(|fp| wago_by_fp.get(&fp.to_string()))
                .or_else(|| {
                    folder
                        .toc
                        .as_ref()
                        .and_then(|t| t.wago_id.as_deref())
                        .and_then(|wid| wago_by_id.get(wid.trim()))
                })
                .or_else(|| wago_by_folder.get(&folder.folder_name.to_ascii_lowercase()));

            if let Some(waddon) = hit {
                wago_matched_map
                    .entry(waddon.id.clone())
                    .or_insert_with(|| (waddon, Vec::new()))
                    .1
                    .push(folder);
            } else {
                after_wago_primary.push(folder);
            }
        }
    } else {
        after_wago_primary = unmatched_folders;
    }

    let mut wago_sub_to_id: HashMap<String, String> = HashMap::new();
    let mut wago_name_to_id: HashMap<String, String> = HashMap::new();
    for (id_str, (waddon, matched_list)) in &wago_matched_map {
        if !waddon.name.trim().is_empty() {
            wago_name_to_id
                .entry(waddon.name.to_ascii_lowercase())
                .or_insert_with(|| id_str.clone());
        }
        for mf in matched_list {
            wago_name_to_id
                .entry(mf.folder_name.to_ascii_lowercase())
                .or_insert_with(|| id_str.clone());
        }
        for mod_folder in waddon.modules.keys() {
            if !mod_folder.trim().is_empty() {
                wago_sub_to_id
                    .entry(mod_folder.to_ascii_lowercase())
                    .or_insert_with(|| id_str.clone());
            }
        }
    }

    let mut after_wago_sub: Vec<&ScannedFolder> = Vec::new();
    for folder in after_wago_primary {
        let by_mod = wago_sub_to_id
            .get(&folder.folder_name.to_ascii_lowercase())
            .cloned();
        let by_part_of = folder
            .toc
            .as_ref()
            .and_then(|t| t.part_of.as_deref())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .and_then(|n| wago_name_to_id.get(&n).cloned());

        if let Some(id_str) = by_mod.or(by_part_of)
            && let Some((_, folders)) = wago_matched_map.get_mut(&id_str)
        {
            folders.push(folder);
        } else {
            after_wago_sub.push(folder);
        }
    }

    for (id_str, (waddon, folders)) in wago_matched_map {
        final_groups.push(MatchedScanGroup {
            provider: "wago".to_string(),
            external_id: id_str,
            folders,
            remote: Some(wago::scan_addon_to_remote(waddon, default_channel)),
            matched_file: wago::scan_matched_file(waddon),
        });
    }

    let mut wowi_matched_map: BTreeMap<String, (&WowiListEntry, Vec<&ScannedFolder>)> =
        BTreeMap::new();
    let mut remaining_after_wowi: Vec<&ScannedFolder> = Vec::new();
    for folder in after_wago_sub {
        let wowi_id = folder.toc.as_ref().and_then(|t| t.wowi_id.as_deref());
        let title_opt = folder
            .toc
            .as_ref()
            .and_then(|t| t.clean_title.as_deref().or(t.title.as_deref()));
        if let Some(entry) = wowinterface::match_folder_in_filelist(
            &wowi_entries,
            &folder.folder_name,
            title_opt,
            wowi_id,
        ) {
            let id_str = entry.id.to_string();
            wowi_matched_map
                .entry(id_str)
                .or_insert_with(|| (entry, Vec::new()))
                .1
                .push(folder);
        } else {
            remaining_after_wowi.push(folder);
        }
    }

    let mut wowi_sub_to_id: HashMap<String, String> = HashMap::new();
    let mut wowi_title_to_id: HashMap<String, String> = HashMap::new();
    for (id_str, (entry, _)) in &wowi_matched_map {
        wowi_title_to_id
            .entry(wowinterface::normalize_title(&entry.title))
            .or_insert_with(|| id_str.clone());
        for a in &entry.addons {
            if !a.path.trim().is_empty() {
                wowi_sub_to_id
                    .entry(a.path.to_ascii_lowercase())
                    .or_insert_with(|| id_str.clone());
            }
        }
    }

    let mut after_wowi_sub: Vec<&ScannedFolder> = Vec::new();
    for folder in remaining_after_wowi {
        let by_path = wowi_sub_to_id
            .get(&folder.folder_name.to_ascii_lowercase())
            .cloned();
        let by_part_of = folder
            .toc
            .as_ref()
            .and_then(|t| t.part_of.as_deref())
            .map(wowinterface::normalize_title)
            .filter(|n| !n.is_empty())
            .and_then(|n| wowi_title_to_id.get(&n).cloned());

        if let Some(id_str) = by_path.or(by_part_of)
            && let Some((_, folders)) = wowi_matched_map.get_mut(&id_str)
        {
            folders.push(folder);
        } else {
            after_wowi_sub.push(folder);
        }
    }

    for (id_str, (entry, folders)) in wowi_matched_map {
        let remote = match wowi_client.as_ref() {
            Some(client) => client
                .get_addon(&id_str)
                .await
                .unwrap_or_else(|_| entry.clone().into_remote()),
            None => entry.clone().into_remote(),
        };
        final_groups.push(MatchedScanGroup {
            provider: "wowinterface".to_string(),
            external_id: id_str,
            folders,
            remote: Some(remote),
            matched_file: None,
        });
    }

    let mut gh_groups: BTreeMap<String, Vec<&ScannedFolder>> = BTreeMap::new();
    let mut final_unmatched: Vec<&ScannedFolder> = Vec::new();
    for folder in after_wowi_sub {
        if let Some(repo) = folder.toc.as_ref().and_then(|t| t.github_repo.clone()) {
            gh_groups.entry(repo).or_default().push(folder);
        } else {
            final_unmatched.push(folder);
        }
    }

    for (repo, folders) in gh_groups {
        if let Some(ref client) = gh_client
            && let Some(gh_remote) = fetch_github_cached(
                client,
                &repo,
                &installation.flavor,
                default_channel,
                &mut gh_budget,
                &mut gh_cache,
            )
            .await
        {
            final_groups.push(MatchedScanGroup {
                provider: "github".to_string(),
                external_id: gh_remote.external_id.clone(),
                folders,
                remote: Some(gh_remote),
                matched_file: None,
            });
        } else {
            final_unmatched.extend(folders);
        }
    }

    let now = Utc::now().to_rfc3339();
    let mut active_primary_folders = Vec::new();
    let mut matched_count = 0usize;
    let mut updates_count = 0usize;

    for group in final_groups {
        let provider = group.provider;
        let ext_id = group.external_id;
        let folders = group.folders;
        let remote = group.remote;
        let matched_file = group.matched_file;
        let primary_folder = pick_primary_folder(&folders, remote.as_ref());
        let primary_entry = folders
            .iter()
            .find(|f| f.folder_name == primary_folder)
            .copied()
            .unwrap_or(folders[0]);

        let mut folder_names: Vec<String> = folders.iter().map(|f| f.folder_name.clone()).collect();
        folder_names.sort_by_key(|a| a.to_ascii_lowercase());
        folder_names.dedup();
        let folders_json =
            serde_json::to_string(&folder_names).unwrap_or_else(|_| "[]".to_string());

        let prev = existing_by_ext
            .get(&format!("{provider}:{ext_id}"))
            .or_else(|| existing_by_folder.get(&primary_folder));

        let channel_str = prev
            .map(|p| p.release_channel.clone())
            .unwrap_or_else(|| settings.default_release_channel.clone());
        let channel = ReleaseChannel::from_str_lossy(&channel_str);
        let is_ignored = prev.is_some_and(|p| p.is_ignored);
        let auto_update = prev.is_some_and(|p| p.auto_update);
        let prev_same_provider = prev.filter(|p| p.provider == provider);

        let installed_file_id = matched_file
            .as_ref()
            .map(|f| f.id)
            .or_else(|| prev_same_provider.and_then(|p| p.installed_file_id));
        let installed_version = matched_file
            .as_ref()
            .map(|f| f.display_name.clone())
            .or_else(|| primary_entry.toc.as_ref().and_then(|t| t.version.clone()))
            .or_else(|| prev.and_then(|p| p.installed_version.clone()));

        let latest_file = match remote.as_ref() {
            Some(r) if provider == "curseforge" => match cf_client.as_ref() {
                Some(client) => {
                    resolve_latest_file(
                        client,
                        r,
                        installation.curseforge_game_version_type_id,
                        channel,
                    )
                    .await
                }
                None => select_latest_file(
                    &r.latest_files,
                    installation.curseforge_game_version_type_id,
                    channel,
                )
                .cloned(),
            },
            Some(r) if provider == "wago" => select_latest_file(&r.latest_files, None, channel).cloned(),
            Some(r) => r.latest_files.first().cloned(),
            None => None,
        };
        let allow_distribution = remote.as_ref().is_none_or(|r| r.allow_distribution);
        let latest_version = latest_file
            .as_ref()
            .map(|f| f.display_name.clone())
            .or_else(|| installed_version.clone());
        let latest_file_id = latest_file.as_ref().map(|f| f.id).or(installed_file_id);
        let latest_download_url = if allow_distribution {
            latest_file.as_ref().and_then(|f| f.download_url.clone())
        } else {
            None
        };

        let mut update_available = latest_file.as_ref().is_some_and(|lf| {
            is_update_available(installed_file_id, installed_version.as_deref(), lf)
        });
        if !update_available
            && provider == "curseforge"
            && let (Some(mf), Some(lf), Some(vt)) = (
                matched_file.as_ref(),
                latest_file.as_ref(),
                installation.curseforge_game_version_type_id,
            )
            && !mf.game_version_type_ids.is_empty()
            && !mf.game_version_type_ids.contains(&vt)
            && lf.game_version_type_ids.contains(&vt)
            && lf.id != mf.id
        {
            update_available = true;
        }
        let status = compute_addon_status(is_ignored, Some(&ext_id), update_available);
        if status == "update_available" {
            updates_count += 1;
        }
        matched_count += 1;
        active_primary_folders.push(primary_folder.clone());

        let screenshots_json = remote
            .as_ref()
            .map(|r| serde_json::to_string(&r.screenshots).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| "[]".to_string());

        db.upsert_addon(&UpsertAddon {
            installation_id,
            provider,
            external_id: Some(ext_id),
            name: remote
                .as_ref()
                .map(|r| r.name.clone())
                .unwrap_or_else(|| toc_title(primary_entry.toc.as_ref(), &primary_folder)),
            slug: remote.as_ref().and_then(|r| r.slug.clone()),
            author: remote
                .as_ref()
                .and_then(|r| r.author.clone())
                .or_else(|| primary_entry.toc.as_ref().and_then(|t| t.author.clone())),
            summary: remote.as_ref().and_then(|r| r.summary.clone()).or_else(|| {
                primary_entry
                    .toc
                    .as_ref()
                    .and_then(|t| t.clean_notes.clone())
            }),
            thumbnail_url: remote.as_ref().and_then(|r| r.thumbnail_url.clone()),
            screenshots_json,
            website_url: remote.as_ref().and_then(|r| r.website_url.clone()),
            primary_folder,
            folders_json,
            fingerprint: primary_entry.fingerprint.map(i64::from),
            folder_stat_sig: Some(primary_entry.stat_sig.clone()),
            installed_version,
            installed_file_id,
            latest_version,
            latest_file_id,
            latest_download_url,
            allow_distribution,
            release_channel: channel_str,
            status,
            auto_update,
            is_ignored,
            last_checked_at: Some(now.clone()),
        })
        .map_err(|e| e.to_string())?;
    }

    for folder in final_unmatched {
        let prev = existing_by_folder.get(&folder.folder_name);
        let is_ignored = prev.is_some_and(|p| p.is_ignored);
        let auto_update = prev.is_some_and(|p| p.auto_update);
        let channel_str = prev
            .map(|p| p.release_channel.clone())
            .unwrap_or_else(|| settings.default_release_channel.clone());

        let folders_json = serde_json::to_string(&vec![folder.folder_name.clone()])
            .unwrap_or_else(|_| "[]".to_string());
        active_primary_folders.push(folder.folder_name.clone());

        db.upsert_addon(&UpsertAddon {
            installation_id,
            provider: "curseforge".to_string(),
            external_id: None,
            name: toc_title(folder.toc.as_ref(), &folder.folder_name),
            slug: None,
            author: folder.toc.as_ref().and_then(|t| t.author.clone()),
            summary: folder.toc.as_ref().and_then(|t| t.clean_notes.clone()),
            thumbnail_url: None,
            screenshots_json: "[]".to_string(),
            website_url: None,
            primary_folder: folder.folder_name.clone(),
            folders_json,
            fingerprint: folder.fingerprint.map(i64::from),
            folder_stat_sig: Some(folder.stat_sig.clone()),
            installed_version: folder.toc.as_ref().and_then(|t| t.version.clone()),
            installed_file_id: None,
            latest_version: None,
            latest_file_id: None,
            latest_download_url: None,
            allow_distribution: true,
            release_channel: channel_str,
            status: compute_addon_status(is_ignored, None, false),
            auto_update,
            is_ignored,
            last_checked_at: Some(now.clone()),
        })
        .map_err(|e| e.to_string())?;
    }

    db.prune_stale_addons(installation_id, &active_primary_folders)
        .map_err(|e| e.to_string())?;
    db.touch_installation_scanned(installation_id)
        .map_err(|e| e.to_string())?;

    let summary = match provider_note {
        Some(note) => format!(
            "Scanned {} folders ({matched_count} matched). {note}",
            scanned.len()
        ),
        None => format!(
            "Scanned {} folders into {} addons ({matched_count} matched, {updates_count} updates available).",
            scanned.len(),
            active_primary_folders.len()
        ),
    };
    let _ = db.record_activity(
        installation_id,
        None,
        None,
        "scan",
        None,
        None,
        Some(&summary),
    );

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(summary);
    Ok(snap)
}

fn append_note(note: &mut Option<String>, msg: String) {
    match note {
        Some(existing) if !existing.is_empty() => {
            existing.push(' ');
            existing.push_str(&msg);
        }
        _ => *note = Some(msg),
    }
}

fn to_wago_match_input(folder: &ScannedFolder) -> WagoMatchInput {
    WagoMatchInput {
        name: folder.folder_name.clone(),
        hash: folder
            .fingerprint
            .map(|f| f.to_string())
            .unwrap_or_default(),
        wago: folder.toc.as_ref().and_then(|t| t.wago_id.clone()),
        cf: folder.toc.as_ref().and_then(|t| t.curse_project_id.clone()),
        wowi: folder.toc.as_ref().and_then(|t| t.wowi_id.clone()),
    }
}

async fn fetch_github_cached(
    client: &GitHubClient,
    repo: &str,
    flavor: &str,
    channel: ReleaseChannel,
    budget: &mut usize,
    cache: &mut HashMap<String, Option<RemoteAddon>>,
) -> Option<RemoteAddon> {
    if let Some(cached) = cache.get(repo) {
        return cached.clone();
    }
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    let res = client
        .get_addon_with_detail(repo, flavor, channel)
        .await
        .ok()
        .map(|(remote, _, _)| remote);
    cache.insert(repo.to_string(), res.clone());
    res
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
                .map_err(|e| e.to_string())?;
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
            .map_err(|e| e.to_string())?;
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
                client.get_addon(ext_id).await.unwrap_or(list_remote)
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
                .map_err(|e| e.to_string())?;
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
            if let Ok((remote, _, _)) = client
                .get_addon_with_detail(ext_id, &installation.flavor, channel)
                .await
            {
                let candidate = remote.latest_files.first();
                if save_checked_addon(&db, installation_id, addon, &remote, candidate, &now)? {
                    updates += 1;
                }
            }
        }
    }

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(format!(
        "Update check complete ({updates} update(s) available)."
    ));
    Ok(snap)
}

pub async fn install_or_update_addon(
    paths: AppPaths,
    installation_id: i64,
    existing_addon_id: Option<i64>,
    provider: String,
    external_id: String,
    channel: ReleaseChannel,
) -> Result<AppSnapshot, String> {
    install_or_update_addon_with_progress(
        paths,
        installation_id,
        existing_addon_id,
        provider,
        external_id,
        channel,
        |_| {},
    )
    .await
}

pub async fn install_from_github_url_with_progress<F>(
    paths: AppPaths,
    installation_id: i64,
    url_or_slug: String,
    channel: ReleaseChannel,
    on_progress: F,
) -> Result<AppSnapshot, String>
where
    F: FnMut(AddonTransferStage),
{
    let slug = GitHubClient::parse_repo_slug(&url_or_slug).ok_or_else(|| {
        "Enter a valid GitHub repository URL (https://github.com/owner/repo) or owner/repo."
            .to_string()
    })?;
    install_or_update_addon_with_progress(
        paths,
        installation_id,
        None,
        "github".to_string(),
        slug,
        channel,
        on_progress,
    )
    .await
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
            .find(|a| a.provider == provider && a.external_id.as_deref() == Some(external_id.as_str())),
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
                format!("No downloadable archive found on WoWInterface for {}.", remote.name)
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
            existing.as_ref().and_then(|a| a.installed_version.as_deref()),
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
        provider,
        external_id,
        remote,
        file,
        Some(download_url),
        channel,
        installed_folders,
    )
    .await
}

pub async fn manual_download_and_install_with_progress<F>(
    paths: AppPaths,
    installation_id: i64,
    existing_addon_id: Option<i64>,
    provider: String,
    external_id: String,
    channel: ReleaseChannel,
    cancel_flag: Arc<AtomicBool>,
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
            .find(|a| a.provider == provider && a.external_id.as_deref() == Some(external_id.as_str())),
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

    let direct_url = build_manual_download_url(&remote, &file).ok_or_else(|| {
        format!(
            "No CurseForge website link available for {}.",
            remote.name
        )
    })?;
    let downloads_dir = resolve_downloads_dir()?;
    let pre_existing = snapshot_zip_entries(&downloads_dir);
    let watch_started = SystemTime::now();

    open::that(&direct_url).map_err(|e| format!("Could not open browser for download: {e}"))?;

    let timeout = Duration::from_secs(180);
    let poll_interval = Duration::from_millis(750);
    let deadline = watch_started + timeout;

    let downloaded_zip = loop {
        if cancel_flag.load(Ordering::Relaxed) {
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

        if let Some(candidate) =
            find_matching_download_zip(&downloads_dir, &file.file_name, &pre_existing, watch_started)
        {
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
        let _ = db.record_activity(
            installation_id,
            existing.as_ref().map(|a| a.id),
            Some(&remote.name),
            "error",
            existing.as_ref().and_then(|a| a.installed_version.as_deref()),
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
        provider,
        external_id,
        remote,
        file,
        url_hint,
        channel,
        installed_folders,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn finalize_installed_addon(
    paths: &AppPaths,
    db: &Database,
    installation: &WowInstallation,
    existing: Option<&InstalledAddon>,
    provider: String,
    external_id: String,
    remote: RemoteAddon,
    file: RemoteFile,
    latest_download_url: Option<String>,
    channel: ReleaseChannel,
    installed_folders: Vec<String>,
) -> Result<AppSnapshot, String> {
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

    matches.sort_by(|a, b| b.0.cmp(&a.0));
    matches.into_iter().next().map(|(_, p)| p)
}

fn is_zip_ready(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    zip::ZipArchive::new(file).is_ok_and(|archive| !archive.is_empty())
}

pub async fn batch_update_addons(
    paths: AppPaths,
    installation_id: i64,
) -> Result<AppSnapshot, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let addons = db.list_addons(installation_id).map_err(|e| e.to_string())?;
    let eligible: Vec<InstalledAddon> = addons
        .into_iter()
        .filter(|a| {
            !a.is_ignored
                && a.allow_distribution
                && a.status == "update_available"
                && a.external_id.is_some()
        })
        .collect();

    if eligible.is_empty() {
        let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
        snap.message = Some("No auto-downloadable updates available.".to_string());
        return Ok(snap);
    }

    let mut updated = 0usize;
    let mut errors = Vec::new();

    for addon in eligible {
        if let Some(ext_id) = addon.external_id.clone() {
            let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
            match install_or_update_addon(
                paths.clone(),
                installation_id,
                Some(addon.id),
                addon.provider,
                ext_id,
                ch,
            )
            .await
            {
                Ok(_) => updated += 1,
                Err(e) => errors.push(format!("{}: {e}", addon.name)),
            }
        }
    }

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    snap.message = Some(if errors.is_empty() {
        format!("Updated {updated} addon(s).")
    } else {
        format!(
            "Updated {updated} addon(s); {} failed: {}",
            errors.len(),
            errors.join("; ")
        )
    });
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
                && let Ok((full, desc, chg)) =
                    client.get_addon_with_detail(&remote.external_id, None, ch).await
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
                && let Ok((full, desc, chg)) = client.get_addon_with_detail(&remote.external_id).await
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
        let retail_and_tbc = vec![
            sample_file(200, vec![517]),
            sample_file(201, vec![73246]),
        ];
        assert!(select_latest_file_strict(&retail_and_tbc, Some(88568), ReleaseChannel::Release).is_none());

        let with_forever = vec![
            sample_file(200, vec![517]),
            sample_file(199, vec![88568]),
            sample_file(201, vec![73246]),
        ];
        let picked =
            select_latest_file_strict(&with_forever, Some(88568), ReleaseChannel::Release).unwrap();
        assert_eq!(picked.id, 199);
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
