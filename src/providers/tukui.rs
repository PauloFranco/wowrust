//! TukUI / ElvUI v1 API client (`https://api.tukui.org/v1/`). Free, no API key.

use std::path::Path;
use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;

use crate::providers::curseforge::html_to_plain_text;
use crate::providers::{
    AddonScreenshot, ProviderError, ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile,
    deserialize_null_default, download_file_with_progress, parse_json_response, send_checked,
};

pub const TUKUI_API_BASE_URL: &str = "https://api.tukui.org/v1";
const API_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
pub struct TukUiClient {
    base_url: String,
    http: Client,
}

impl TukUiClient {
    pub fn new() -> Result<Self, ProviderError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .user_agent(concat!("WowRust/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|err| ProviderError::from_reqwest("initializing TukUI HTTP client", err))?;
        Ok(Self {
            base_url: TUKUI_API_BASE_URL.to_owned(),
            http,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    pub async fn list_addons(&self) -> Result<Vec<RemoteAddon>, ProviderError> {
        let response = send_checked(
            ProviderKind::TukUi,
            "GET TukUI /addons",
            self.http
                .get(self.url("/addons"))
                .timeout(API_REQUEST_TIMEOUT)
                .header("Accept", "application/json"),
        )
        .await?;
        let entries: Vec<TukUiAddon> = parse_json_response(response, "GET TukUI /addons").await?;
        Ok(entries.into_iter().map(TukUiAddon::into_remote).collect())
    }

    pub async fn search(
        &self,
        query: &str,
        flavor: &str,
        sort_field: i32,
    ) -> Result<Vec<RemoteAddon>, ProviderError> {
        let mut results: Vec<RemoteAddon> = self
            .list_addons()
            .await?
            .into_iter()
            .filter(|addon| addon_matches_flavor(addon, flavor))
            .collect();

        let needle = query.trim().to_ascii_lowercase();
        if !needle.is_empty() {
            results.retain(|addon| {
                addon.name.to_ascii_lowercase().contains(&needle)
                    || addon
                        .slug
                        .as_deref()
                        .is_some_and(|s| s.to_ascii_lowercase().contains(&needle))
                    || addon
                        .author
                        .as_deref()
                        .is_some_and(|a| a.to_ascii_lowercase().contains(&needle))
                    || addon
                        .summary
                        .as_deref()
                        .is_some_and(|s| s.to_ascii_lowercase().contains(&needle))
            });
        }

        match sort_field {
            4 => results.sort_by(|a, b| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            }),
            3 => results.sort_by(|a, b| {
                let b_id = b.latest_files.first().map(|f| f.id).unwrap_or(0);
                let a_id = a.latest_files.first().map(|f| f.id).unwrap_or(0);
                b_id.cmp(&a_id)
            }),
            _ => results.sort_by_key(|a| std::cmp::Reverse(a.download_count.unwrap_or(0))),
        }

        Ok(results)
    }

    pub async fn get_addon(&self, external_id: &str) -> Result<RemoteAddon, ProviderError> {
        Ok(self.get_addon_with_detail(external_id).await?.0)
    }

    pub async fn get_addon_with_detail(
        &self,
        external_id: &str,
    ) -> Result<(RemoteAddon, Option<String>, Option<String>), ProviderError> {
        let slug = normalize_tukui_slug(external_id)?;
        let context = format!("GET TukUI /addon/{slug}");
        let response = send_checked(
            ProviderKind::TukUi,
            &context,
            self.http
                .get(self.url(&format!("/addon/{slug}")))
                .timeout(API_REQUEST_TIMEOUT)
                .header("Accept", "application/json"),
        )
        .await?;
        let entry: TukUiAddon = parse_json_response(response, &context).await?;
        let description = non_empty_text(&entry.desc).or_else(|| non_empty_text(&entry.small_desc));
        let changelog_url = entry.changelog_url.clone();
        let remote = entry.into_remote();
        let changelog = self.fetch_changelog(changelog_url.as_deref()).await;
        Ok((remote, description, changelog))
    }

    async fn fetch_changelog(&self, url: Option<&str>) -> Option<String> {
        let url = url.map(str::trim).filter(|u| !u.is_empty())?;
        let response = send_checked(
            ProviderKind::TukUi,
            "GET TukUI changelog",
            self.http.get(url).timeout(API_REQUEST_TIMEOUT),
        )
        .await
        .ok()?;
        let body = response.text().await.ok()?;
        let text = html_to_plain_text(&body);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    pub async fn download_zip_with_progress<F>(
        &self,
        url: &str,
        dest_path: &Path,
        on_progress: F,
    ) -> Result<(), ProviderError>
    where
        F: FnMut(u64, Option<u64>),
    {
        download_file_with_progress(
            &self.http,
            url,
            dest_path,
            DOWNLOAD_TIMEOUT,
            None,
            ProviderKind::TukUi,
            on_progress,
        )
        .await
    }
}

pub fn normalize_tukui_slug(external_id: &str) -> Result<String, ProviderError> {
    let trimmed = external_id.trim();
    if trimmed.is_empty() {
        return Err(ProviderError::InvalidInput(
            "TukUI addon slug cannot be empty.".to_owned(),
        ));
    }
    let slug = match trimmed {
        "-1" => "tukui",
        "-2" => "elvui",
        other => other,
    };
    Ok(slug.to_ascii_lowercase())
}

pub fn parse_patch_major_minor(patch: &str) -> Option<(u32, u32)> {
    let mut parts = patch.split('.');
    let major = parts.next()?.trim().parse::<u32>().ok()?;
    let minor = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    Some((major, minor))
}

pub fn map_patch_to_flavors(patch: &str) -> Vec<&'static str> {
    let normalized = patch.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Vec::new();
    }
    match normalized.as_str() {
        "retail" | "mainline" | "midnight" | "thewarwithin" | "dragonflight" => {
            return vec!["retail"];
        }
        "classic_era" | "vanilla" | "era" | "seasonofdiscovery" | "sod" => {
            return vec!["classic_era"];
        }
        "classic" | "mop" | "mists" | "cata" | "cataclysm" | "wrath" | "tbc" | "bcc" | "wotlk" => {
            return vec!["classic"];
        }
        "forever" | "anniversary" | "wow_forever" | "classic_forever" => {
            return vec!["forever"];
        }
        "titan" | "titan_reforged" | "reforged" => return vec!["classic_era"],
        "ptr" | "xptr" => return vec!["xptr", "retail"],
        "beta" => return vec!["beta", "retail"],
        _ => {}
    }

    let Some((major, minor)) = parse_patch_major_minor(&normalized) else {
        return Vec::new();
    };
    match (major, minor) {
        (1, 60..=79) => vec!["forever"],
        (1, 13..=15) => vec!["classic_era"],
        (1, min) if min >= 80 => vec!["forever"],
        (2..=5, _) => vec!["classic"],
        (9..=20, _) => vec!["retail"],
        _ => Vec::new(),
    }
}

pub fn flavor_compatible(patches: &[String], flavor: &str) -> bool {
    if patches.is_empty() {
        return true;
    }
    let flavor = normalize_wowrust_flavor(flavor);
    if patches
        .iter()
        .any(|p| map_patch_to_flavors(p).contains(&flavor))
    {
        return true;
    }
    matches!(flavor, "xptr" | "beta")
        && patches
            .iter()
            .any(|p| map_patch_to_flavors(p).contains(&"retail"))
}

fn normalize_wowrust_flavor(flavor: &str) -> &'static str {
    match flavor.trim().to_ascii_lowercase().as_str() {
        "xptr" | "ptr" => "xptr",
        "beta" => "beta",
        "forever" | "anniversary" => "forever",
        "classic_era" | "vanilla" | "era" => "classic_era",
        "classic" => "classic",
        _ => "retail",
    }
}

fn addon_matches_flavor(addon: &RemoteAddon, flavor: &str) -> bool {
    flavor_compatible(&addon_patches_from_files(addon), flavor)
}

fn addon_patches_from_files(addon: &RemoteAddon) -> Vec<String> {
    addon
        .latest_files
        .iter()
        .flat_map(|f| f.game_versions.iter().cloned())
        .collect()
}

pub fn tukui_file_id(last_update: &str, version: &str) -> i64 {
    let date_part = last_update
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse::<i64>()
        .unwrap_or(0);
    let version_part = version_sort_key(version);
    date_part
        .saturating_mul(1_000_000)
        .saturating_add(version_part.min(999_999))
        .max(1)
}

fn version_sort_key(version: &str) -> i64 {
    let mut parts = version
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|p| p.parse::<i64>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    major
        .saturating_mul(10_000)
        .saturating_add(minor.saturating_mul(100))
        .saturating_add(patch.min(99))
}

fn non_empty_text(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn deserialize_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Vec<String>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a string or array of strings")
        }

        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![trimmed.to_string()])
            }
        }

        fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> {
            self.visit_str(&v)
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while let Some(item) = seq.next_element::<Option<String>>()? {
                if let Some(s) = item {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_string());
                    }
                }
            }
            Ok(out)
        }

        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }
    }

    deserializer.deserialize_any(Visitor)
}

#[derive(Debug, Deserialize)]
struct TukUiAddon {
    #[serde(default)]
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    slug: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    author: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    version: String,
    #[serde(default)]
    changelog_url: Option<String>,
    #[serde(default)]
    git_url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    patch: Vec<String>,
    #[serde(default)]
    last_update: Option<String>,
    #[serde(default)]
    web_url: Option<String>,
    #[serde(default)]
    small_desc: Option<String>,
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    screenshot_url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    gallery_url: Vec<String>,
    #[serde(default)]
    logo_url: Option<String>,
    #[serde(default)]
    logo_square_url: Option<String>,
    #[serde(default)]
    downloads: Option<u64>,
}

impl TukUiAddon {
    fn into_remote(self) -> RemoteAddon {
        let slug = if self.slug.trim().is_empty() {
            match self.id {
                -1 => "tukui".to_string(),
                -2 => "elvui".to_string(),
                _ => self.name.trim().to_ascii_lowercase().replace(' ', "-"),
            }
        } else {
            self.slug.trim().to_ascii_lowercase()
        };
        let version = if self.version.trim().is_empty() {
            "latest".to_string()
        } else {
            self.version.trim().to_string()
        };
        let last_update = self
            .last_update
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let file_id = tukui_file_id(last_update.unwrap_or(""), &version);
        let download_url = self
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let file = RemoteFile {
            id: file_id,
            addon_id: self.id,
            display_name: version.clone(),
            file_name: format!("{slug}-{version}.zip"),
            release_channel: ReleaseChannel::Release,
            file_date: last_update.map(ToString::to_string),
            file_length: None,
            download_url: download_url.clone(),
            game_versions: self.patch.clone(),
            game_version_type_ids: Vec::new(),
            modules: Vec::new(),
            is_available: download_url.is_some(),
            required_dependencies: Vec::new(),
        };

        let mut screenshots = Vec::new();
        let mut shot_id = 1i64;
        if let Some(url) = self
            .screenshot_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            screenshots.push(AddonScreenshot {
                id: shot_id,
                title: "Screenshot".to_string(),
                description: String::new(),
                thumbnail_url: None,
                url: url.to_string(),
            });
            shot_id += 1;
        }
        for url in &self.gallery_url {
            let url = url.trim();
            if url.is_empty() || screenshots.iter().any(|s| s.url == url) {
                continue;
            }
            screenshots.push(AddonScreenshot {
                id: shot_id,
                title: format!("Gallery {shot_id}"),
                description: String::new(),
                thumbnail_url: None,
                url: url.to_string(),
            });
            shot_id += 1;
        }

        let thumbnail_url = self
            .logo_square_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.logo_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                screenshots
                    .first()
                    .and_then(|s| s.thumbnail_url.as_deref().or(Some(s.url.as_str())))
            })
            .map(ToString::to_string);

        RemoteAddon {
            provider: "tukui".to_string(),
            external_id: slug.clone(),
            name: if self.name.trim().is_empty() {
                slug.clone()
            } else {
                self.name
            },
            slug: Some(slug),
            summary: non_empty_text(&self.small_desc),
            author: {
                let author = self.author.trim();
                if author.is_empty() {
                    None
                } else {
                    Some(author.to_string())
                }
            },
            website_url: self
                .web_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            source_url: self
                .git_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            thumbnail_url,
            screenshots,
            download_count: self.downloads,
            allow_distribution: true,
            latest_files: vec![file],
            categories: vec!["TukUI".to_string()],
        }
    }
}

#[cfg(test)]
const ELVUI_FIXTURE: &str = r#"{
    "id": -2,
    "slug": "elvui",
    "author": "Elv",
    "name": "ElvUI",
    "url": "https://api.tukui.org/v1/download/elvui/HabTgDdpnxHYj0CM",
    "version": "16.04",
    "changelog_url": "https://api.tukui.org/v1/changelog/elvui",
    "ticket_url": "https://github.com/tukui-org/ElvUI/issues",
    "git_url": "https://github.com/tukui-org/ElvUI",
    "patch": ["12.1.5", "1.60.1", "5.5.4", "1.15.9", "2.5.6"],
    "last_update": "2026-12-02",
    "web_url": "https://tukui.org/elvui",
    "donate_url": "http://tukui.org/support",
    "small_desc": "A user interface designed around user-friendliness with extra features that are not included in the standard UI.",
    "desc": "ElvUI is a full user interface replacement for World of Warcraft.",
    "screenshot_url": "https://storage.tukui.org/ElvUI-1.jpg",
    "gallery_url": ["https://storage.tukui.org/ElvUI-2.jpg", "https://storage.tukui.org/ElvUI-3.jpg"],
    "logo_url": "https://storage.tukui.org/ElvUI-Logo.png",
    "logo_square_url": "https://storage.tukui.org/ElvUI-Logo-Square.png",
    "directories": ["ElvUI", "ElvUI_Libraries", "ElvUI_Options"]
}"#;

#[cfg(test)]
const TUKUI_FIXTURE: &str = r#"{
    "id": -1,
    "slug": "tukui",
    "author": "Tukz",
    "name": "Tukui",
    "url": "https://api.tukui.org/v1/download/tukui/token",
    "version": "20.463",
    "changelog_url": "https://api.tukui.org/v1/changelog/tukui",
    "git_url": "https://github.com/tukui-org/Tukui",
    "patch": "11.1.7",
    "last_update": "2025-12-05",
    "web_url": "https://tukui.org/tukui",
    "small_desc": "Minimalistic and lightweight World of Warcraft user interface.",
    "desc": "Minimalistic and lightweight World of Warcraft user interface.",
    "screenshot_url": "https://storage.tukui.org/Tukui-1.jpg",
    "gallery_url": [],
    "logo_url": "https://storage.tukui.org/Tukui-Logo.png",
    "logo_square_url": "https://storage.tukui.org/Tukui-Logo-Square.png",
    "directories": ["Tukui"]
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_elvui_detail_and_maps_flavors() {
        let parsed: TukUiAddon = serde_json::from_str(ELVUI_FIXTURE).unwrap();
        let remote = parsed.into_remote();
        assert_eq!(remote.provider, "tukui");
        assert_eq!(remote.external_id, "elvui");
        assert_eq!(remote.name, "ElvUI");
        assert_eq!(remote.author.as_deref(), Some("Elv"));
        assert_eq!(remote.slug.as_deref(), Some("elvui"));
        assert_eq!(remote.screenshots.len(), 3);
        assert_eq!(
            remote.thumbnail_url.as_deref(),
            Some("https://storage.tukui.org/ElvUI-Logo-Square.png")
        );
        let file = remote.latest_files.first().unwrap();
        assert_eq!(file.display_name, "16.04");
        assert!(
            file.download_url
                .as_deref()
                .is_some_and(|u| u.contains("download/elvui"))
        );
        assert!(flavor_compatible(&file.game_versions, "retail"));
        assert!(flavor_compatible(&file.game_versions, "forever"));
        assert!(flavor_compatible(&file.game_versions, "classic"));
        assert!(flavor_compatible(&file.game_versions, "classic_era"));
        assert!(flavor_compatible(&file.game_versions, "xptr"));
        assert!(file.id > 0);
    }

    #[test]
    fn parses_tukui_string_patch_and_version() {
        let parsed: TukUiAddon = serde_json::from_str(TUKUI_FIXTURE).unwrap();
        let remote = parsed.into_remote();
        assert_eq!(remote.external_id, "tukui");
        let file = remote.latest_files.first().unwrap();
        assert_eq!(file.game_versions, vec!["11.1.7"]);
        assert_eq!(file.display_name, "20.463");
        assert!(flavor_compatible(&file.game_versions, "retail"));
        assert!(!flavor_compatible(&file.game_versions, "classic_era"));
    }

    #[test]
    fn maps_named_and_numeric_patches() {
        assert_eq!(map_patch_to_flavors("anniversary"), vec!["forever"]);
        assert_eq!(map_patch_to_flavors("titan_reforged"), vec!["classic_era"]);
        assert_eq!(map_patch_to_flavors("1.60.1"), vec!["forever"]);
        assert_eq!(map_patch_to_flavors("1.15.9"), vec!["classic_era"]);
        assert_eq!(map_patch_to_flavors("5.5.4"), vec!["classic"]);
        assert_eq!(map_patch_to_flavors("12.1.5"), vec!["retail"]);
        assert!(flavor_compatible(&["retail".to_string()], "beta"));
        assert!(flavor_compatible(&[], "classic"));
    }

    #[test]
    fn normalizes_legacy_numeric_ids() {
        assert_eq!(normalize_tukui_slug("-1").unwrap(), "tukui");
        assert_eq!(normalize_tukui_slug("-2").unwrap(), "elvui");
        assert_eq!(normalize_tukui_slug("ElvUI").unwrap(), "elvui");
        assert!(normalize_tukui_slug("  ").is_err());
    }

    #[test]
    fn parses_catalog_array_fixture() {
        let json = format!("[{ELVUI_FIXTURE},{TUKUI_FIXTURE}]");
        let parsed: Vec<TukUiAddon> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 2);
        let remotes: Vec<RemoteAddon> = parsed.into_iter().map(TukUiAddon::into_remote).collect();
        assert_eq!(remotes[0].external_id, "elvui");
        assert_eq!(remotes[1].external_id, "tukui");
    }
}
