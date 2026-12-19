//! Versioned addon profile JSON (schema v1) with validation and import reconciliation.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::db::{InstalledAddon, WowInstallation};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProfileError {
    #[error("Malformed profile JSON: {0}")]
    MalformedJson(String),
    #[error("Unsupported profile schema_version {found}; expected {expected}")]
    UnsupportedSchema { found: u32, expected: u32 },
    #[error("Invalid profile: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonProfile {
    pub schema_version: u32,
    pub exported_at: String,
    pub wowrust_version: String,
    pub installation_name: String,
    pub flavor: String,
    pub addons: Vec<ProfileAddonEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileAddonEntry {
    pub name: String,
    pub provider: String,
    pub external_id: Option<String>,
    pub slug: Option<String>,
    pub primary_folder: String,
    pub release_channel: String,
    pub is_ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileImportPlan {
    pub already_installed: Vec<ProfileAddonEntry>,
    pub missing_installable: Vec<ProfileAddonEntry>,
    pub unmatched_local_only: Vec<ProfileAddonEntry>,
    pub extra_local_addons: Vec<String>,
}

impl ProfileAddonEntry {
    pub fn from_installed(addon: &InstalledAddon) -> Self {
        Self {
            name: addon.name.clone(),
            provider: addon.provider.clone(),
            external_id: addon.external_id.clone(),
            slug: addon.slug.clone(),
            primary_folder: addon.primary_folder.clone(),
            release_channel: addon.release_channel.clone(),
            is_ignored: addon.is_ignored,
        }
    }

    pub fn catalog_id(&self) -> Option<&str> {
        self.external_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
    }

    pub fn is_installable(&self) -> bool {
        !self.provider.trim().is_empty() && self.catalog_id().is_some()
    }
}

impl AddonProfile {
    pub fn validate(&self) -> Result<(), ProfileError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(ProfileError::UnsupportedSchema {
                found: self.schema_version,
                expected: SCHEMA_VERSION,
            });
        }
        if self.installation_name.trim().is_empty() {
            return Err(ProfileError::Invalid(
                "installation_name must not be empty".to_string(),
            ));
        }
        if self.flavor.trim().is_empty() {
            return Err(ProfileError::Invalid(
                "flavor must not be empty".to_string(),
            ));
        }
        if self.wowrust_version.trim().is_empty() {
            return Err(ProfileError::Invalid(
                "wowrust_version must not be empty".to_string(),
            ));
        }
        for (idx, addon) in self.addons.iter().enumerate() {
            if addon.name.trim().is_empty() {
                return Err(ProfileError::Invalid(format!(
                    "addons[{idx}].name must not be empty"
                )));
            }
            if addon.primary_folder.trim().is_empty() {
                return Err(ProfileError::Invalid(format!(
                    "addons[{idx}].primary_folder must not be empty"
                )));
            }
            if addon.provider.trim().is_empty() {
                return Err(ProfileError::Invalid(format!(
                    "addons[{idx}].provider must not be empty"
                )));
            }
        }
        Ok(())
    }
}

pub fn build_profile(
    installation: &WowInstallation,
    addons: &[InstalledAddon],
    wowrust_version: &str,
    exported_at: DateTime<Utc>,
) -> AddonProfile {
    AddonProfile {
        schema_version: SCHEMA_VERSION,
        exported_at: exported_at.to_rfc3339(),
        wowrust_version: wowrust_version.to_string(),
        installation_name: installation.name.clone(),
        flavor: installation.flavor.clone(),
        addons: addons
            .iter()
            .map(ProfileAddonEntry::from_installed)
            .collect(),
    }
}

pub fn profile_to_json(profile: &AddonProfile) -> Result<String, ProfileError> {
    profile.validate()?;
    serde_json::to_string_pretty(profile)
        .map_err(|err| ProfileError::MalformedJson(err.to_string()))
}

pub fn parse_profile_json(text: &str) -> Result<AddonProfile, ProfileError> {
    let profile: AddonProfile =
        serde_json::from_str(text).map_err(|err| ProfileError::MalformedJson(err.to_string()))?;
    profile.validate()?;
    Ok(profile)
}

fn norm(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

fn same_opt(a: Option<&str>, b: Option<&str>) -> bool {
    match (
        a.map(str::trim).filter(|s| !s.is_empty()),
        b.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(left), Some(right)) => left.eq_ignore_ascii_case(right),
        _ => false,
    }
}

pub fn addon_matches_entry(addon: &InstalledAddon, entry: &ProfileAddonEntry) -> bool {
    if same_opt(addon.external_id.as_deref(), entry.external_id.as_deref())
        && addon.provider.eq_ignore_ascii_case(entry.provider.trim())
    {
        return true;
    }
    if norm(&addon.primary_folder) == norm(&entry.primary_folder) {
        return true;
    }
    same_opt(addon.slug.as_deref(), entry.slug.as_deref())
        && addon.provider.eq_ignore_ascii_case(entry.provider.trim())
}

pub fn plan_profile_import(
    profile: &AddonProfile,
    installed: &[InstalledAddon],
) -> Result<ProfileImportPlan, ProfileError> {
    profile.validate()?;

    let mut already_installed = Vec::new();
    let mut missing_installable = Vec::new();
    let mut unmatched_local_only = Vec::new();
    let mut matched_local_ids = std::collections::HashSet::new();

    for entry in &profile.addons {
        if let Some(local) = installed
            .iter()
            .find(|addon| addon_matches_entry(addon, entry))
        {
            matched_local_ids.insert(local.id);
            already_installed.push(entry.clone());
        } else if entry.is_installable() {
            missing_installable.push(entry.clone());
        } else {
            unmatched_local_only.push(entry.clone());
        }
    }

    let extra_local_addons = installed
        .iter()
        .filter(|addon| !matched_local_ids.contains(&addon.id))
        .map(|addon| addon.name.clone())
        .collect();

    Ok(ProfileImportPlan {
        already_installed,
        missing_installable,
        unmatched_local_only,
        extra_local_addons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{InstalledAddon, WowInstallation};
    use chrono::TimeZone;

    fn sample_installation() -> WowInstallation {
        WowInstallation {
            id: 1,
            name: "Retail".to_string(),
            flavor: "retail".to_string(),
            product_code: "wow".to_string(),
            root_path: r"C:\WoW\_retail_".to_string(),
            addons_path: r"C:\WoW\_retail_\Interface\AddOns".to_string(),
            game_version: Some("12.0.0".to_string()),
            curseforge_game_version_type_id: Some(517),
            is_sandbox: false,
            is_custom: false,
            custom_source_path: None,
            last_scanned_at: None,
        }
    }

    fn sample_addon(
        id: i64,
        name: &str,
        provider: &str,
        external_id: Option<&str>,
        folder: &str,
        ignored: bool,
    ) -> InstalledAddon {
        InstalledAddon {
            id,
            installation_id: 1,
            provider: provider.to_string(),
            external_id: external_id.map(str::to_string),
            name: name.to_string(),
            slug: Some(folder.to_ascii_lowercase()),
            author: None,
            summary: None,
            thumbnail_url: None,
            screenshots_json: "[]".to_string(),
            website_url: None,
            primary_folder: folder.to_string(),
            folders_json: format!(r#"["{folder}"]"#),
            fingerprint: None,
            folder_stat_sig: None,
            installed_version: Some("1.0".to_string()),
            installed_file_id: Some(1),
            latest_version: Some("1.0".to_string()),
            latest_file_id: Some(1),
            latest_download_url: None,
            allow_distribution: true,
            release_channel: "release".to_string(),
            status: "up_to_date".to_string(),
            auto_update: false,
            is_ignored: ignored,
            last_checked_at: None,
        }
    }

    fn sample_profile() -> AddonProfile {
        AddonProfile {
            schema_version: 1,
            exported_at: "2026-12-19T12:00:00+00:00".to_string(),
            wowrust_version: "0.7.0".to_string(),
            installation_name: "Retail".to_string(),
            flavor: "retail".to_string(),
            addons: vec![
                ProfileAddonEntry {
                    name: "WeakAuras".to_string(),
                    provider: "curseforge".to_string(),
                    external_id: Some("10852".to_string()),
                    slug: Some("weakauras-2".to_string()),
                    primary_folder: "WeakAuras".to_string(),
                    release_channel: "release".to_string(),
                    is_ignored: false,
                },
                ProfileAddonEntry {
                    name: "BugSack".to_string(),
                    provider: "curseforge".to_string(),
                    external_id: Some("6273".to_string()),
                    slug: Some("bugsack".to_string()),
                    primary_folder: "BugSack".to_string(),
                    release_channel: "beta".to_string(),
                    is_ignored: true,
                },
            ],
        }
    }

    #[test]
    fn json_round_trip_preserves_v1_schema() {
        let profile = sample_profile();
        let json = profile_to_json(&profile).expect("serialize");
        assert!(json.contains("\"schema_version\": 1"));
        let parsed = parse_profile_json(&json).expect("deserialize");
        assert_eq!(parsed, profile);
    }

    #[test]
    fn build_profile_copies_tracked_addons() {
        let inst = sample_installation();
        let addons = vec![
            sample_addon(
                10,
                "WeakAuras",
                "curseforge",
                Some("10852"),
                "WeakAuras",
                false,
            ),
            sample_addon(11, "LocalThing", "curseforge", None, "LocalThing", false),
        ];
        let exported_at = Utc.with_ymd_and_hms(2026, 12, 19, 15, 30, 0).unwrap();
        let profile = build_profile(&inst, &addons, "0.7.0", exported_at);
        assert_eq!(profile.schema_version, 1);
        assert_eq!(profile.installation_name, "Retail");
        assert_eq!(profile.flavor, "retail");
        assert_eq!(profile.addons.len(), 2);
        assert_eq!(profile.addons[1].external_id, None);
        profile.validate().unwrap();
    }

    #[test]
    fn rejects_malformed_json_and_bad_schema() {
        match parse_profile_json("{not json") {
            Err(ProfileError::MalformedJson(_)) => {}
            other => panic!("expected malformed JSON, got {other:?}"),
        }
        match parse_profile_json("[]") {
            Err(ProfileError::MalformedJson(_)) => {}
            other => panic!("expected malformed object, got {other:?}"),
        }

        let mut bad = sample_profile();
        bad.schema_version = 99;
        match bad.validate() {
            Err(ProfileError::UnsupportedSchema {
                found: 99,
                expected: 1,
            }) => {}
            other => panic!("expected unsupported schema, got {other:?}"),
        }

        let mut empty_name = sample_profile();
        empty_name.installation_name.clear();
        assert!(matches!(
            empty_name.validate(),
            Err(ProfileError::Invalid(_))
        ));

        let mut empty_addon = sample_profile();
        empty_addon.addons[0].primary_folder.clear();
        assert!(matches!(
            empty_addon.validate(),
            Err(ProfileError::Invalid(_))
        ));
    }

    #[test]
    fn plan_profile_import_reconciles_installed_missing_and_local_only() {
        let mut profile = sample_profile();
        profile.addons.push(ProfileAddonEntry {
            name: "MysteryLocal".to_string(),
            provider: "curseforge".to_string(),
            external_id: None,
            slug: None,
            primary_folder: "MysteryLocal".to_string(),
            release_channel: "release".to_string(),
            is_ignored: false,
        });

        let installed = vec![
            sample_addon(
                10,
                "WeakAuras",
                "curseforge",
                Some("10852"),
                "WeakAuras",
                false,
            ),
            sample_addon(12, "Plater", "wago", Some("plater"), "Plater", false),
        ];

        let plan = plan_profile_import(&profile, &installed).expect("plan");
        assert_eq!(plan.already_installed.len(), 1);
        assert_eq!(plan.already_installed[0].name, "WeakAuras");
        assert_eq!(plan.missing_installable.len(), 1);
        assert_eq!(plan.missing_installable[0].name, "BugSack");
        assert_eq!(plan.unmatched_local_only.len(), 1);
        assert_eq!(plan.unmatched_local_only[0].name, "MysteryLocal");
        assert_eq!(plan.extra_local_addons, vec!["Plater".to_string()]);
    }

    #[test]
    fn plan_rejects_invalid_profiles() {
        let mut profile = sample_profile();
        profile.schema_version = 2;
        assert!(plan_profile_import(&profile, &[]).is_err());
    }
}
