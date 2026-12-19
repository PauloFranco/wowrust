//! Addon download, installation/update finalization, and uninstallation workflows.

use std::collections::{HashMap, HashSet};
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
use crate::providers::tukui::TukUiClient;
use crate::providers::wago::WagoClient;
use crate::providers::wowinterface::WoWInterfaceClient;
use crate::providers::{ProviderError, ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile};
use crate::wow::{fingerprint, installer, toc};

pub const MAX_DEPENDENCY_DEPTH: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledAddonRef {
    pub provider: String,
    pub external_id: Option<String>,
    pub name: String,
    pub folders: Vec<String>,
}

impl InstalledAddonRef {
    fn from_addon(addon: &InstalledAddon) -> Self {
        Self {
            provider: addon.provider.clone(),
            external_id: addon.external_id.clone(),
            name: addon.name.clone(),
            folders: addon.folders(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurseForgeDepNode {
    pub mod_id: i64,
    pub name: String,
    pub allow_distribution: bool,
    pub required_mod_ids: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedDepReason {
    Cycle,
    MaxDepth,
    ManualDownload,
    MissingFromCatalog,
    TocOnly,
}

impl UnresolvedDepReason {
    fn label(self) -> &'static str {
        match self {
            Self::Cycle => "dependency cycle",
            Self::MaxDepth => "dependency depth limit",
            Self::ManualDownload => "manual download required",
            Self::MissingFromCatalog => "not found on CurseForge",
            Self::TocOnly => "not auto-installable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedDependency {
    pub label: String,
    pub reason: UnresolvedDepReason,
}

impl UnresolvedDependency {
    pub fn notice(&self) -> String {
        format!("{} ({})", self.label, self.reason.label())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoInstallDependency {
    pub mod_id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DependencyPlan {
    pub auto_install: Vec<AutoInstallDependency>,
    pub unresolved: Vec<UnresolvedDependency>,
}

pub fn cf_mod_is_installed(mod_id: i64, installed: &[InstalledAddonRef]) -> bool {
    let id = mod_id.to_string();
    installed.iter().any(|addon| {
        addon.provider == "curseforge" && addon.external_id.as_deref() == Some(id.as_str())
    })
}

pub fn folder_is_installed(folder: &str, installed: &[InstalledAddonRef]) -> bool {
    let needle = folder.trim();
    if needle.is_empty() {
        return true;
    }
    installed.iter().any(|addon| {
        addon.folders.iter().any(|f| f.eq_ignore_ascii_case(needle))
            || addon.name.eq_ignore_ascii_case(needle)
    })
}

pub fn missing_toc_required_deps(
    required: &[String],
    installed: &[InstalledAddonRef],
) -> Vec<UnresolvedDependency> {
    required
        .iter()
        .filter(|name| {
            let trimmed = name.trim();
            !trimmed.is_empty()
                && !trimmed.to_ascii_lowercase().starts_with("blizzard_")
                && !folder_is_installed(trimmed, installed)
        })
        .map(|name| UnresolvedDependency {
            label: name.clone(),
            reason: UnresolvedDepReason::TocOnly,
        })
        .collect()
}

pub fn plan_curseforge_dependencies(
    root_mod_id: i64,
    nodes: &HashMap<i64, CurseForgeDepNode>,
    installed: &[InstalledAddonRef],
    max_depth: usize,
) -> DependencyPlan {
    let mut plan = DependencyPlan::default();
    let mut path = Vec::new();
    let mut scheduled = HashSet::new();
    visit_cf_dep(
        root_mod_id,
        0,
        root_mod_id,
        nodes,
        installed,
        max_depth,
        &mut path,
        &mut scheduled,
        &mut plan,
    );
    plan
}

#[allow(clippy::too_many_arguments)]
fn visit_cf_dep(
    mod_id: i64,
    depth: usize,
    root_mod_id: i64,
    nodes: &HashMap<i64, CurseForgeDepNode>,
    installed: &[InstalledAddonRef],
    max_depth: usize,
    path: &mut Vec<i64>,
    scheduled: &mut HashSet<i64>,
    plan: &mut DependencyPlan,
) {
    if cf_mod_is_installed(mod_id, installed) || scheduled.contains(&mod_id) {
        return;
    }
    if path.contains(&mod_id) {
        plan.unresolved.push(UnresolvedDependency {
            label: format!("CurseForge #{mod_id}"),
            reason: UnresolvedDepReason::Cycle,
        });
        return;
    }
    if depth > max_depth {
        plan.unresolved.push(UnresolvedDependency {
            label: format!("CurseForge #{mod_id}"),
            reason: UnresolvedDepReason::MaxDepth,
        });
        return;
    }

    let Some(node) = nodes.get(&mod_id) else {
        if mod_id != root_mod_id {
            plan.unresolved.push(UnresolvedDependency {
                label: format!("CurseForge #{mod_id}"),
                reason: UnresolvedDepReason::MissingFromCatalog,
            });
        }
        return;
    };

    if mod_id != root_mod_id && !node.allow_distribution {
        plan.unresolved.push(UnresolvedDependency {
            label: node.name.clone(),
            reason: UnresolvedDepReason::ManualDownload,
        });
        return;
    }

    path.push(mod_id);
    for dep_id in &node.required_mod_ids {
        visit_cf_dep(
            *dep_id,
            depth + 1,
            root_mod_id,
            nodes,
            installed,
            max_depth,
            path,
            scheduled,
            plan,
        );
    }
    path.pop();

    if mod_id != root_mod_id && scheduled.insert(mod_id) {
        plan.auto_install.push(AutoInstallDependency {
            mod_id,
            name: node.name.clone(),
        });
    } else {
        scheduled.insert(mod_id);
    }
}

fn format_dependency_notices(unresolved: &[UnresolvedDependency]) -> Option<String> {
    if unresolved.is_empty() {
        return None;
    }
    let names = unresolved
        .iter()
        .map(UnresolvedDependency::notice)
        .collect::<Vec<_>>()
        .join("; ");
    Some(format!(
        "Missing required dependencies (not auto-installed): {names}."
    ))
}

fn root_mod_id(remote: &RemoteAddon, file: &RemoteFile) -> Option<i64> {
    remote
        .external_id
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .or_else(|| (file.addon_id > 0).then_some(file.addon_id))
}

async fn collect_cf_dep_nodes(
    client: &CurseForgeClient,
    root: &RemoteAddon,
    root_file: &RemoteFile,
    game_version_type_id: Option<i64>,
    channel: ReleaseChannel,
    installed: &[InstalledAddonRef],
) -> Result<
    (
        HashMap<i64, CurseForgeDepNode>,
        HashMap<i64, (RemoteAddon, RemoteFile)>,
    ),
    ProviderError,
> {
    let mut nodes = HashMap::new();
    let mut payloads = HashMap::new();
    let Some(root_id) = root_mod_id(root, root_file) else {
        return Ok((nodes, payloads));
    };

    nodes.insert(
        root_id,
        CurseForgeDepNode {
            mod_id: root_id,
            name: root.name.clone(),
            allow_distribution: root.allow_distribution,
            required_mod_ids: root_file.required_curseforge_mod_ids(),
        },
    );

    let mut queue: Vec<(i64, usize)> = root_file
        .required_curseforge_mod_ids()
        .into_iter()
        .map(|id| (id, 1))
        .collect();
    let mut queued: HashSet<i64> = queue.iter().map(|(id, _)| *id).collect();
    queued.insert(root_id);

    while let Some((mod_id, depth)) = queue.pop() {
        if depth > MAX_DEPENDENCY_DEPTH || cf_mod_is_installed(mod_id, installed) {
            continue;
        }
        if nodes.contains_key(&mod_id) {
            continue;
        }
        match client.get_addon(&mod_id.to_string()).await {
            Ok(remote) => {
                let file =
                    resolve_latest_file(client, &remote, game_version_type_id, channel).await;
                let required = file
                    .as_ref()
                    .map(RemoteFile::required_curseforge_mod_ids)
                    .unwrap_or_default();
                let allow_distribution = remote.allow_distribution;
                if allow_distribution && let Some(file) = file.clone() {
                    payloads.insert(mod_id, (remote.clone(), file));
                }
                nodes.insert(
                    mod_id,
                    CurseForgeDepNode {
                        mod_id,
                        name: remote.name.clone(),
                        allow_distribution,
                        required_mod_ids: required.clone(),
                    },
                );
                if allow_distribution {
                    for dep_id in required {
                        if queued.insert(dep_id) {
                            queue.push((dep_id, depth + 1));
                        }
                    }
                }
            }
            Err(err) if err.is_rate_limited() => return Err(err),
            Err(_) => {}
        }
    }

    Ok((nodes, payloads))
}

#[allow(clippy::too_many_arguments)]
async fn install_curseforge_payload<F>(
    paths: &AppPaths,
    db: &Database,
    api_key: &str,
    installation: &WowInstallation,
    remote: RemoteAddon,
    file: RemoteFile,
    channel: ReleaseChannel,
    on_progress: &mut F,
) -> Result<Vec<String>, String>
where
    F: FnMut(AddonTransferStage),
{
    let client = CurseForgeClient::new(api_key).map_err(|e| e.to_string())?;
    let download_url = file.download_url.clone().ok_or_else(|| {
        format!(
            "CurseForge did not provide a download URL for {}.",
            remote.name
        )
    })?;
    let zip_path = paths.tmp_dir.join(format!(
        "{}-{}.zip",
        sanitize_filename_part(&remote.name),
        Utc::now().timestamp_millis()
    ));
    let expected_len = file.file_length.and_then(|v| u64::try_from(v).ok());
    client
        .download_zip_with_progress(&download_url, &zip_path, |downloaded, total| {
            on_progress(AddonTransferStage::Downloading {
                downloaded,
                total: total.or(expected_len),
            });
        })
        .await
        .map_err(|e| e.to_string())?;
    on_progress(AddonTransferStage::Extracting);
    let installed_folders =
        installer::install_from_zip(&zip_path, Path::new(&installation.addons_path), &[])
            .await
            .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&zip_path);
    let folders = installed_folders.clone();
    finalize_installed_addon(
        paths,
        db,
        installation,
        None,
        FinalizeInstallInput {
            provider: "curseforge".to_string(),
            external_id: remote.external_id.clone(),
            remote,
            file,
            latest_download_url: Some(download_url),
            channel,
            installed_folders,
        },
    )
    .await?;
    Ok(folders)
}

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
    on_progress: F,
) -> Result<AppSnapshot, String>
where
    F: FnMut(AddonTransferStage),
{
    install_or_update_inner(
        paths,
        installation_id,
        existing_addon_id,
        provider,
        external_id,
        channel,
        true,
        on_progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn install_or_update_inner<F>(
    paths: AppPaths,
    installation_id: i64,
    existing_addon_id: Option<i64>,
    provider: String,
    external_id: String,
    channel: ReleaseChannel,
    resolve_dependencies: bool,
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
        "tukui" => {
            let client = TukUiClient::new().map_err(|e| e.to_string())?;
            let remote = client
                .get_addon(&external_id)
                .await
                .map_err(|e| e.to_string())?;
            let file = remote.latest_files.first().cloned().ok_or_else(|| {
                format!(
                    "No downloadable archive found on TukUI for {}.",
                    remote.name
                )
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

    let mut unresolved_deps = Vec::new();
    if resolve_dependencies && provider == "curseforge" {
        let client =
            CurseForgeClient::new(&settings.curseforge_api_key).map_err(|e| e.to_string())?;
        let mut installed_refs: Vec<InstalledAddonRef> = db
            .list_addons(installation_id)
            .map_err(|e| e.to_string())?
            .iter()
            .map(InstalledAddonRef::from_addon)
            .collect();
        let (nodes, payloads) = collect_cf_dep_nodes(
            &client,
            &remote,
            &file,
            installation.curseforge_game_version_type_id,
            channel,
            &installed_refs,
        )
        .await
        .map_err(|e| e.to_string())?;
        let root_id = root_mod_id(&remote, &file).unwrap_or(0);
        let plan =
            plan_curseforge_dependencies(root_id, &nodes, &installed_refs, MAX_DEPENDENCY_DEPTH);
        unresolved_deps.extend(plan.unresolved);
        for dep in plan.auto_install {
            let Some((dep_remote, dep_file)) = payloads.get(&dep.mod_id).cloned() else {
                unresolved_deps.push(UnresolvedDependency {
                    label: dep.name,
                    reason: UnresolvedDepReason::MissingFromCatalog,
                });
                continue;
            };
            match install_curseforge_payload(
                &paths,
                &db,
                &settings.curseforge_api_key,
                &installation,
                dep_remote.clone(),
                dep_file,
                channel,
                &mut on_progress,
            )
            .await
            {
                Ok(folders) => {
                    installed_refs.push(InstalledAddonRef {
                        provider: "curseforge".to_string(),
                        external_id: Some(dep.mod_id.to_string()),
                        name: dep_remote.name,
                        folders,
                    });
                }
                Err(err) => {
                    if err.to_ascii_lowercase().contains("rate limit") {
                        return Err(err);
                    }
                    unresolved_deps.push(UnresolvedDependency {
                        label: dep.name,
                        reason: UnresolvedDepReason::MissingFromCatalog,
                    });
                }
            }
        }
    }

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
        "tukui" => {
            let client = TukUiClient::new().map_err(|e| e.to_string())?;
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

    let toc_required: Vec<String> = installed_folders
        .iter()
        .filter_map(|folder| {
            toc::parse_addon_tocs(&Path::new(&installation.addons_path).join(folder)).ok()
        })
        .flatten()
        .flat_map(|meta| meta.dependencies)
        .collect();
    let mut installed_refs: Vec<InstalledAddonRef> = db
        .list_addons(installation_id)
        .unwrap_or_default()
        .iter()
        .map(InstalledAddonRef::from_addon)
        .collect();
    installed_refs.push(InstalledAddonRef {
        provider: provider.clone(),
        external_id: Some(external_id.clone()),
        name: remote.name.clone(),
        folders: installed_folders.clone(),
    });
    unresolved_deps.extend(missing_toc_required_deps(&toc_required, &installed_refs));

    let mut snap = finalize_installed_addon(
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
    .await?;
    if let Some(notice) = format_dependency_notices(&unresolved_deps) {
        snap.message = Some(notice);
    }
    Ok(snap)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(provider: &str, ext: &str, folders: &[&str]) -> InstalledAddonRef {
        InstalledAddonRef {
            provider: provider.to_string(),
            external_id: Some(ext.to_string()),
            name: folders.first().copied().unwrap_or(ext).to_string(),
            folders: folders.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    fn node(mod_id: i64, name: &str, allow: bool, deps: &[i64]) -> CurseForgeDepNode {
        CurseForgeDepNode {
            mod_id,
            name: name.to_string(),
            allow_distribution: allow,
            required_mod_ids: deps.to_vec(),
        }
    }

    #[test]
    fn skips_already_installed_curseforge_dependencies() {
        let mut nodes = HashMap::new();
        nodes.insert(1, node(1, "Root", true, &[2, 3]));
        nodes.insert(2, node(2, "LibA", true, &[]));
        nodes.insert(3, node(3, "LibB", true, &[]));
        let installed = vec![installed("curseforge", "2", &["LibA"])];
        let plan = plan_curseforge_dependencies(1, &nodes, &installed, MAX_DEPENDENCY_DEPTH);
        assert_eq!(plan.auto_install.len(), 1);
        assert_eq!(plan.auto_install[0].mod_id, 3);
        assert!(plan.unresolved.is_empty());
    }

    #[test]
    fn reports_cycles_and_does_not_loop() {
        let mut nodes = HashMap::new();
        nodes.insert(1, node(1, "Root", true, &[2]));
        nodes.insert(2, node(2, "LibA", true, &[3]));
        nodes.insert(3, node(3, "LibB", true, &[2]));
        let plan = plan_curseforge_dependencies(1, &nodes, &[], MAX_DEPENDENCY_DEPTH);
        assert!(plan.auto_install.iter().any(|d| d.mod_id == 2));
        assert!(
            plan.unresolved
                .iter()
                .any(|u| u.reason == UnresolvedDepReason::Cycle)
        );
    }

    #[test]
    fn reports_manual_and_missing_and_max_depth() {
        let mut nodes = HashMap::new();
        nodes.insert(1, node(1, "Root", true, &[2, 99]));
        nodes.insert(2, node(2, "PaidLib", false, &[]));
        let plan = plan_curseforge_dependencies(1, &nodes, &[], MAX_DEPENDENCY_DEPTH);
        assert!(
            plan.unresolved
                .iter()
                .any(|u| u.reason == UnresolvedDepReason::ManualDownload && u.label == "PaidLib")
        );
        assert!(
            plan.unresolved
                .iter()
                .any(|u| u.reason == UnresolvedDepReason::MissingFromCatalog)
        );

        let mut deep = HashMap::new();
        deep.insert(1, node(1, "Root", true, &[2]));
        deep.insert(2, node(2, "A", true, &[3]));
        deep.insert(3, node(3, "B", true, &[]));
        let limited = plan_curseforge_dependencies(1, &deep, &[], 0);
        assert!(
            limited
                .unresolved
                .iter()
                .any(|u| u.reason == UnresolvedDepReason::MaxDepth)
        );
    }

    #[test]
    fn reports_unresolved_toc_required_deps() {
        let installed = vec![installed("tukui", "elvui", &["ElvUI", "ElvUI_Options"])];
        let missing = missing_toc_required_deps(
            &[
                "ElvUI".to_string(),
                "Ace3".to_string(),
                "Blizzard_CombatLog".to_string(),
            ],
            &installed,
        );
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].label, "Ace3");
        let notice = format_dependency_notices(&missing).unwrap();
        assert!(notice.contains("Ace3"));
        assert!(notice.contains("not auto-installable"));
    }
}
