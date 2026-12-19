//! Export and import addon profiles using a native file picker (no console flash).

use std::path::{Path, PathBuf};

use chrono::Utc;

use crate::db::Database;
use crate::ops::{AppSnapshot, load_snapshot};
use crate::paths::AppPaths;
use crate::profile::{
    ProfileAddonEntry, build_profile, parse_profile_json, plan_profile_import, profile_to_json,
};
use crate::providers::ReleaseChannel;
use crate::updater;

pub fn profiles_dir(paths: &AppPaths) -> PathBuf {
    paths.data_dir.join("profiles")
}

pub fn default_export_path(paths: &AppPaths) -> PathBuf {
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    profiles_dir(paths).join(format!("wowrust-profile-{stamp}.json"))
}

fn ensure_profiles_dir(paths: &AppPaths) -> Result<PathBuf, String> {
    let dir = profiles_dir(paths);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create profiles folder: {e}"))?;
    Ok(dir)
}

pub async fn export_profile_with_picker(
    paths: AppPaths,
    installation_id: i64,
) -> Result<Option<PathBuf>, String> {
    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let installation = db
        .get_installation(installation_id)
        .map_err(|e| e.to_string())?;
    let addons = db.list_addons(installation_id).map_err(|e| e.to_string())?;
    let profile = build_profile(&installation, &addons, updater::CURRENT_VERSION, Utc::now());
    let json = profile_to_json(&profile).map_err(|e| e.to_string())?;

    let fallback = default_export_path(&paths);
    let suggested_name = fallback
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("wowrust-profile.json")
        .to_string();
    let initial_dir = ensure_profiles_dir(&paths)?;

    let picked = tokio::task::spawn_blocking({
        let initial = initial_dir.clone();
        let name = suggested_name.clone();
        move || pick_json_dialog(true, &initial, &name)
    })
    .await
    .map_err(|e| format!("Profile export picker failed: {e}"))?;

    let target = match picked {
        Ok(Some(path)) => path,
        Ok(None) => return Ok(None),
        Err(err) => {
            crate::logging::warn(
                "profile",
                format!(
                    "Save dialog unavailable ({err}); writing to '{}'.",
                    fallback.display()
                ),
            );
            fallback
        }
    };

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create profile folder: {e}"))?;
    }
    std::fs::write(&target, json.as_bytes())
        .map_err(|e| format!("Could not write profile '{}': {e}", target.display()))?;
    Ok(Some(target))
}

pub async fn import_profile_with_picker(
    paths: AppPaths,
    installation_id: i64,
) -> Result<Option<AppSnapshot>, String> {
    let initial_dir = ensure_profiles_dir(&paths)?;
    let picked = tokio::task::spawn_blocking({
        let initial = initial_dir.clone();
        move || pick_json_dialog(false, &initial, "wowrust-profile.json")
    })
    .await
    .map_err(|e| format!("Profile import picker failed: {e}"))?;

    let source = match picked {
        Ok(Some(path)) => path,
        Ok(None) => return Ok(None),
        Err(err) => {
            let fallback = newest_profile_in(&initial_dir);
            match fallback {
                Some(path) => {
                    crate::logging::warn(
                        "profile",
                        format!(
                            "Open dialog unavailable ({err}); using '{}'.",
                            path.display()
                        ),
                    );
                    path
                }
                None => {
                    return Err(format!(
                        "Open dialog failed ({err}). Place a profile JSON in '{}'.",
                        initial_dir.display()
                    ));
                }
            }
        }
    };

    import_profile_from_path(paths, installation_id, &source)
        .await
        .map(Some)
}

pub async fn import_profile_from_path(
    paths: AppPaths,
    installation_id: i64,
    source: &Path,
) -> Result<AppSnapshot, String> {
    let raw = std::fs::read_to_string(source)
        .map_err(|e| format!("Could not read profile '{}': {e}", source.display()))?;
    let profile = parse_profile_json(&raw).map_err(|e| e.to_string())?;

    let db = Database::open(&paths.db_path).map_err(|e| e.to_string())?;
    let installed = db.list_addons(installation_id).map_err(|e| e.to_string())?;
    let plan = plan_profile_import(&profile, &installed).map_err(|e| e.to_string())?;

    let to_install: Vec<ProfileAddonEntry> = plan
        .missing_installable
        .iter()
        .filter(|entry| !entry.is_ignored)
        .cloned()
        .collect();
    let skipped_ignored = plan
        .missing_installable
        .iter()
        .filter(|entry| entry.is_ignored)
        .count();

    let mut installed_ok = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for entry in &to_install {
        let Some(ext_id) = entry.catalog_id().map(str::to_string) else {
            continue;
        };
        let channel = ReleaseChannel::from_str_lossy(&entry.release_channel);
        match crate::ops::install_or_update_addon_with_progress(
            paths.clone(),
            installation_id,
            None,
            entry.provider.clone(),
            ext_id,
            channel,
            |_| {},
        )
        .await
        {
            Ok(_) => installed_ok += 1,
            Err(err) => failed.push(format!("{}: {err}", entry.name)),
        }
    }

    let mut snap = load_snapshot(&paths, Some(installation_id), false).await?;
    let mut parts = vec![format!(
        "Imported '{}': {installed_ok} installed, {} already present, {} unmatched local-only",
        source
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("profile.json"),
        plan.already_installed.len(),
        plan.unmatched_local_only.len()
    )];
    if skipped_ignored > 0 {
        parts.push(format!("{skipped_ignored} ignored skipped"));
    }
    if !failed.is_empty() {
        parts.push(format!(
            "{} failed ({})",
            failed.len(),
            failed.into_iter().take(3).collect::<Vec<_>>().join("; ")
        ));
    }
    snap.message = Some(parts.join(" — "));
    Ok(snap)
}

fn newest_profile_in(dir: &Path) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let modified = entry.metadata().ok().and_then(|m| m.modified().ok())?;
        match &newest {
            Some((ts, _)) if modified <= *ts => {}
            _ => newest = Some((modified, path)),
        }
    }
    newest.map(|(_, path)| path)
}

#[cfg(windows)]
fn pick_json_dialog(
    save: bool,
    initial_dir: &Path,
    file_name: &str,
) -> Result<Option<PathBuf>, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let kind = if save { "save" } else { "open" };
    let script = "\
        Add-Type -AssemblyName System.Windows.Forms; \
        $kind = $env:WOWRUST_DIALOG_KIND; \
        if ($kind -eq 'save') { \
            $d = New-Object System.Windows.Forms.SaveFileDialog; \
            $d.OverwritePrompt = $true; \
            $d.FileName = $env:WOWRUST_DIALOG_FILE \
        } else { \
            $d = New-Object System.Windows.Forms.OpenFileDialog; \
            $d.CheckFileExists = $true; \
            $d.Multiselect = $false \
        }; \
        $d.Filter = 'JSON Profile (*.json)|*.json|All files (*.*)|*.*'; \
        $d.Title = 'WowRust addon profile'; \
        $d.AddExtension = $true; \
        $d.DefaultExt = 'json'; \
        if ($env:WOWRUST_DIALOG_DIR -and (Test-Path -LiteralPath $env:WOWRUST_DIALOG_DIR)) { \
            $d.InitialDirectory = $env:WOWRUST_DIALOG_DIR \
        }; \
        $top = New-Object System.Windows.Forms.Form; \
        $top.TopMost = $true; \
        if ($d.ShowDialog($top) -eq [System.Windows.Forms.DialogResult]::OK) { \
            [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
            Write-Output $d.FileName \
        }; \
        $top.Dispose(); \
        $d.Dispose();";
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("WOWRUST_DIALOG_KIND", kind)
        .env("WOWRUST_DIALOG_DIR", initial_dir.as_os_str())
        .env("WOWRUST_DIALOG_FILE", file_name)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not launch file picker: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("File picker failed: {}", stderr.trim()));
    }

    let selected = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(PathBuf::from);
    Ok(selected)
}

#[cfg(not(windows))]
fn pick_json_dialog(
    _save: bool,
    _initial_dir: &Path,
    _file_name: &str,
) -> Result<Option<PathBuf>, String> {
    Err("Native Windows file picker is only available on Windows.".to_string())
}
