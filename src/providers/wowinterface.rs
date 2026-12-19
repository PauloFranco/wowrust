//! WoWInterface MMOUI v4 API client with disk-cached catalog search and folder matching.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use regex::Regex;
use reqwest::Client;
use serde::Deserialize;

use crate::providers::curseforge::html_to_plain_text;
use crate::providers::{
    AddonScreenshot, ProviderError, ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile,
    deserialize_null_default, download_file_with_progress, parse_json_response, send_checked,
};

pub const WOWI_API_BASE_URL: &str = "https://api.mmoui.com/v4/game/WOW";
const API_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const FILELIST_TIMEOUT: Duration = Duration::from_secs(60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const CACHE_TTL: Duration = Duration::from_secs(1800);

static RE_BBCODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[/?[a-zA-Z0-9*]+(?:=[^\]]*)?\]").expect("bbcode regex"));

#[derive(Debug, Clone)]
pub struct WoWInterfaceClient {
    base_url: String,
    http: Client,
}

impl WoWInterfaceClient {
    pub fn new() -> Result<Self, ProviderError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .user_agent(concat!("WowRust/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|err| ProviderError::from_reqwest("initializing WoWI HTTP client", err))?;
        Ok(Self {
            base_url: WOWI_API_BASE_URL.to_owned(),
            http,
        })
    }

    pub async fn get_filelist(
        &self,
        cache_path: &Path,
    ) -> Result<Vec<WowiListEntry>, ProviderError> {
        if let Ok(meta) = std::fs::metadata(cache_path)
            && let Ok(modified) = meta.modified()
            && let Ok(age) = SystemTime::now().duration_since(modified)
            && age <= CACHE_TTL
            && let Ok(raw) = std::fs::read_to_string(cache_path)
            && let Ok(parsed) = serde_json::from_str::<Vec<WowiListEntry>>(&raw)
        {
            return Ok(parsed);
        }

        let url = format!("{}/filelist.json", self.base_url.trim_end_matches('/'));
        let response = send_checked(
            ProviderKind::WoWInterface,
            "GET WoWI /filelist.json",
            self.http
                .get(&url)
                .timeout(FILELIST_TIMEOUT)
                .header("Accept", "application/json"),
        )
        .await?;
        let text = response
            .text()
            .await
            .map_err(|e| ProviderError::from_reqwest("GET WoWI /filelist.json body", e))?;
        let entries: Vec<WowiListEntry> =
            serde_json::from_str(&text).map_err(|err| ProviderError::Parse {
                context: "GET WoWI /filelist.json".to_owned(),
                message: err.to_string(),
            })?;

        if let Some(parent) = cache_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = cache_path.with_extension("json.tmp");
        if std::fs::write(&tmp, text.as_bytes()).is_ok()
            && std::fs::rename(&tmp, cache_path).is_err()
        {
            let _ = std::fs::write(cache_path, text.as_bytes());
            let _ = std::fs::remove_file(&tmp);
        }

        Ok(entries)
    }

    pub async fn get_addon_with_detail(
        &self,
        external_id: &str,
    ) -> Result<(RemoteAddon, Option<String>, Option<String>), ProviderError> {
        let id = parse_wowi_id(external_id)?;
        let context = format!("GET WoWI /filedetails/{id}.json");
        let url = format!(
            "{}/filedetails/{id}.json",
            self.base_url.trim_end_matches('/')
        );
        let response = send_checked(
            ProviderKind::WoWInterface,
            &context,
            self.http
                .get(&url)
                .timeout(API_REQUEST_TIMEOUT)
                .header("Accept", "application/json"),
        )
        .await?;
        let mut details: Vec<WowiDetailEntry> = parse_json_response(response, &context).await?;
        let detail = details
            .drain(..)
            .next()
            .ok_or_else(|| ProviderError::NotFound(format!("WoWInterface addon #{id}")))?;
        Ok(detail.into_remote_with_detail())
    }

    pub async fn get_addon(&self, external_id: &str) -> Result<RemoteAddon, ProviderError> {
        Ok(self.get_addon_with_detail(external_id).await?.0)
    }

    pub async fn search(
        &self,
        cache_path: &Path,
        query: &str,
        sort_field: i32,
        limit: usize,
    ) -> Result<Vec<RemoteAddon>, ProviderError> {
        let entries = self.get_filelist(cache_path).await?;
        let needle = query.trim().to_ascii_lowercase();
        let mut filtered: Vec<WowiListEntry> = entries
            .into_iter()
            .filter(|e| {
                needle.is_empty()
                    || e.title.to_ascii_lowercase().contains(&needle)
                    || e.author.to_ascii_lowercase().contains(&needle)
                    || e.addons
                        .iter()
                        .any(|a| a.path.to_ascii_lowercase().contains(&needle))
            })
            .collect();

        match sort_field {
            3 => filtered.sort_by_key(|a| std::cmp::Reverse(a.last_update)),
            4 => filtered.sort_by(|a, b| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            }),
            _ => filtered.sort_by_key(|a| std::cmp::Reverse(a.downloads.unwrap_or(0))),
        }

        filtered.truncate(limit);
        Ok(filtered
            .into_iter()
            .map(WowiListEntry::into_remote)
            .collect())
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
            ProviderKind::WoWInterface,
            on_progress,
        )
        .await
    }
}

pub fn parse_wowi_id(external_id: &str) -> Result<i64, ProviderError> {
    external_id.trim().parse::<i64>().map_err(|_| {
        ProviderError::InvalidInput(format!("invalid WoWInterface addon ID: {external_id}"))
    })
}

pub fn bbcode_to_plain_text(raw: &str) -> String {
    let cleaned = raw.replace("[br]", "\n").replace("[BR]", "\n");
    let stripped = RE_BBCODE.replace_all(&cleaned, "");
    html_to_plain_text(&stripped)
}

pub fn normalize_title(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn match_folder_in_filelist<'a>(
    entries: &'a [WowiListEntry],
    folder_name: &str,
    toc_title: Option<&str>,
    wowi_id: Option<&str>,
) -> Option<&'a WowiListEntry> {
    if let Some(id) = wowi_id.and_then(|s| s.trim().parse::<i64>().ok())
        && let Some(found) = entries.iter().find(|e| e.id == id)
    {
        return Some(found);
    }

    let norm_folder = normalize_title(folder_name);
    let norm_toc = toc_title.map(normalize_title).unwrap_or_default();

    entries
        .iter()
        .filter(|e| {
            let has_folder = e
                .addons
                .iter()
                .any(|a| a.path.eq_ignore_ascii_case(folder_name));
            if !has_folder {
                return false;
            }
            let norm_entry = normalize_title(&e.title);
            (!norm_toc.is_empty() && norm_entry == norm_toc)
                || (!norm_folder.is_empty() && norm_entry == norm_folder)
        })
        .max_by_key(|e| e.downloads.unwrap_or(0))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WowiListEntry {
    pub id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub version: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub last_update: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub author: String,
    #[serde(default)]
    pub file_info_uri: Option<String>,
    #[serde(default)]
    pub downloads: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub addons: Vec<WowiAddonEntry>,
}

impl WowiListEntry {
    pub fn into_remote(self) -> RemoteAddon {
        let id_str = self.id.to_string();
        let website_url = self
            .file_info_uri
            .filter(|u| !u.trim().is_empty())
            .or_else(|| {
                Some(format!(
                    "https://www.wowinterface.com/downloads/info{id_str}.html"
                ))
            });
        let ver = if self.version.trim().is_empty() {
            "Latest".to_string()
        } else {
            self.version
        };
        let file = RemoteFile {
            id: self.last_update.max(self.id),
            addon_id: self.id,
            display_name: ver,
            file_name: format!("wowi-{id_str}.zip"),
            release_channel: ReleaseChannel::Release,
            file_date: None,
            file_length: None,
            download_url: None,
            game_versions: Vec::new(),
            game_version_type_ids: Vec::new(),
            modules: Vec::new(),
            is_available: true,
            required_dependencies: Vec::new(),
        };
        RemoteAddon {
            provider: "wowinterface".to_string(),
            external_id: id_str,
            name: self.title,
            slug: None,
            summary: None,
            author: (!self.author.trim().is_empty()).then_some(self.author),
            website_url,
            source_url: None,
            thumbnail_url: None,
            screenshots: Vec::new(),
            download_count: self.downloads,
            allow_distribution: true,
            latest_files: vec![file],
            categories: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WowiAddonEntry {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WowiDetailEntry {
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    version: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    last_update: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    file_name: String,
    #[serde(default)]
    download_uri: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    author: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    change_log: Option<String>,
    #[serde(default)]
    downloads: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WowiImage>,
}

impl WowiDetailEntry {
    fn into_remote_with_detail(self) -> (RemoteAddon, Option<String>, Option<String>) {
        let id_str = self.id.to_string();
        let screenshots: Vec<AddonScreenshot> = self
            .images
            .into_iter()
            .enumerate()
            .filter_map(|(idx, img)| {
                let url = img.image_url.unwrap_or_default().trim().to_string();
                if url.is_empty() {
                    return None;
                }
                let thumb = img.thumb_url.filter(|u| !u.trim().is_empty());
                let desc = img.description.unwrap_or_default();
                Some(AddonScreenshot {
                    id: (idx + 1) as i64,
                    title: if desc.trim().is_empty() {
                        format!("Preview {}", idx + 1)
                    } else {
                        desc.clone()
                    },
                    description: desc,
                    thumbnail_url: thumb,
                    url,
                })
            })
            .collect();

        let thumbnail_url = screenshots
            .first()
            .and_then(|s| s.thumbnail_url.clone().or_else(|| Some(s.url.clone())));
        let ver = if self.version.trim().is_empty() {
            "Latest".to_string()
        } else {
            self.version
        };
        let file_name = if self.file_name.trim().is_empty() {
            format!("wowi-{id_str}.zip")
        } else {
            self.file_name
        };

        let file = RemoteFile {
            id: self.last_update.max(self.id),
            addon_id: self.id,
            display_name: ver,
            file_name,
            release_channel: ReleaseChannel::Release,
            file_date: None,
            file_length: None,
            download_url: self.download_uri,
            game_versions: Vec::new(),
            game_version_type_ids: Vec::new(),
            modules: Vec::new(),
            is_available: true,
            required_dependencies: Vec::new(),
        };

        let desc = self
            .description
            .as_deref()
            .map(bbcode_to_plain_text)
            .filter(|s| !s.is_empty());
        let changelog = self
            .change_log
            .as_deref()
            .map(bbcode_to_plain_text)
            .filter(|s| !s.is_empty());

        let remote = RemoteAddon {
            provider: "wowinterface".to_string(),
            external_id: id_str.clone(),
            name: self.title,
            slug: None,
            summary: desc
                .as_deref()
                .and_then(|d| d.lines().next())
                .map(|l| l.chars().take(180).collect()),
            author: (!self.author.trim().is_empty()).then_some(self.author),
            website_url: Some(format!(
                "https://www.wowinterface.com/downloads/info{id_str}.html"
            )),
            source_url: None,
            thumbnail_url,
            screenshots,
            download_count: self.downloads,
            allow_distribution: true,
            latest_files: vec![file],
            categories: Vec::new(),
        };

        (remote, desc, changelog)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WowiImage {
    #[serde(default)]
    thumb_url: Option<String>,
    #[serde(default)]
    image_url: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wowi_filelist_and_matches_strictly() {
        let json_str = r#"[
            {
                "id": 27067,
                "version": "v177",
                "lastUpdate": 1760000000000,
                "title": "HandyNotes: Midnight",
                "author": "Zarillion",
                "downloads": 3683,
                "addons": [{"path": "HandyNotes_Midnight"}]
            },
            {
                "id": 24958,
                "version": "100.0.4",
                "lastUpdate": 1750000000000,
                "title": "Auctionator ClassicFix",
                "author": "Other",
                "downloads": 795087,
                "addons": [{"path": "Auctionator"}]
            }
        ]"#;
        let entries: Vec<WowiListEntry> = serde_json::from_str(json_str).unwrap();
        let hn = match_folder_in_filelist(
            &entries,
            "HandyNotes_Midnight",
            Some("HandyNotes: Midnight"),
            None,
        )
        .unwrap();
        assert_eq!(hn.id, 27067);

        let auct = match_folder_in_filelist(&entries, "Auctionator", Some("Auctionator"), None);
        assert!(auct.is_none());
    }

    #[test]
    fn parses_wowi_filedetails_array() {
        let json_str = r#"[{
            "id": 15716,
            "version": "v1.6.32",
            "lastUpdate": 1793682215000,
            "fileName": "HandyNotes-v1.6.32.zip",
            "downloadUri": "https://cdn.wowinterface.com/downloads/getfile.php?id=15716",
            "title": "HandyNotes",
            "author": "Xinhuan",
            "description": "[B]Notes[/B] on your map",
            "changeLog": null,
            "downloads": 230989,
            "images": [{"thumbUrl": "https://cdn/t.jpg", "imageUrl": "https://cdn/i.jpg", "description": "Map"}]
        }]"#;
        let details: Vec<WowiDetailEntry> = serde_json::from_str(json_str).unwrap();
        let (remote, desc, chg) = details
            .into_iter()
            .next()
            .unwrap()
            .into_remote_with_detail();
        assert_eq!(remote.provider, "wowinterface");
        assert_eq!(remote.screenshots.len(), 1);
        assert_eq!(desc.as_deref(), Some("Notes on your map"));
        assert!(chg.is_none());
    }
}
