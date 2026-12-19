//! Installation folder scanning and multi-provider fingerprint/TOC addon matching.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use chrono::Utc;

use crate::db::{Database, InstalledAddon, UpsertAddon};
use crate::ops::{
    AppSnapshot, FINGERPRINT_CHUNK_SIZE, MOD_BATCH_CHUNK_SIZE, compute_addon_status,
    is_update_available, load_snapshot, non_empty_token, resolve_latest_file, select_latest_file,
    toc_title, wowi_cache_path,
};
use crate::paths::AppPaths;
use crate::providers::curseforge::CurseForgeClient;
use crate::providers::github::GitHubClient;
use crate::providers::wago::{self, WagoClient, WagoMatchInput, WagoScanAddon};
use crate::providers::wowinterface::{self, WoWInterfaceClient, WowiListEntry};
use crate::providers::{FingerprintMatch, ReleaseChannel, RemoteAddon, RemoteFile};
use crate::wow::fingerprint::{self, CachedFolderSig, ScannedFolder};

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
        .map_err(|e| {
            crate::logging::error(
                "scan",
                format!(
                    "Failed to scan AddOns directory '{}': {e}",
                    installation.addons_path
                ),
            );
            e.to_string()
        })?;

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
                                .and_then(|p| {
                                    matched_name_to_ext.get(&p.to_ascii_lowercase()).cloned()
                                })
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
            Some(r) if provider == "wago" => {
                select_latest_file(&r.latest_files, None, channel).cloned()
            }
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
        Some(note) => {
            crate::logging::warn(
                "scan",
                format!(
                    "Scan for '{}' ({}) completed with warnings: {note}",
                    installation.name, installation.addons_path
                ),
            );
            format!(
                "Scanned {} folders ({matched_count} matched). {note}",
                scanned.len()
            )
        }
        None => {
            let msg = format!(
                "Scanned {} folders into {} addons ({matched_count} matched, {updates_count} updates available).",
                scanned.len(),
                active_primary_folders.len()
            );
            crate::logging::info("scan", format!("Scan for '{}': {msg}", installation.name));
            msg
        }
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
