//! CurseForge Core API v1 client using `reqwest` (`native-tls` / Windows Schannel).

use std::fmt;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;

use crate::providers::{
    AddonScreenshot, FingerprintLookupResult, FingerprintMatch, GameVersionType, ProviderError,
    ProviderKind, ReleaseChannel, RemoteAddon, RemoteDependency, RemoteFile, RemoteFileModule,
    SearchQuery, deserialize_null_default, download_file_with_progress, parse_json_response,
    send_checked,
};

pub const WOW_GAME_ID: i64 = 1;
pub const WOW_ADDONS_CLASS_ID: i64 = 1;
pub const CURSEFORGE_API_BASE_URL: &str = "https://api.curseforge.com/v1";
const API_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

static RE_HTML_BR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").expect("br regex"));
static RE_HTML_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)</?(?:p|div|h[1-6]|ul|ol|tr|blockquote)[^>]*>").expect("block regex")
});
static RE_HTML_LI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<li[^>]*>").expect("li regex"));
static RE_HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("tag regex"));

#[derive(Clone)]
pub struct CurseForgeClient {
    api_key: String,
    base_url: String,
    http: Client,
}

impl fmt::Debug for CurseForgeClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CurseForgeClient")
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl CurseForgeClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ProviderError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .user_agent(concat!("WowRust/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|err| ProviderError::from_reqwest("initializing HTTP client", err))?;
        Ok(Self {
            api_key: api_key.into(),
            base_url: CURSEFORGE_API_BASE_URL.to_owned(),
            http,
        })
    }

    async fn parse_json<T: serde::de::DeserializeOwned>(
        response: reqwest::Response,
        context: &str,
    ) -> Result<T, ProviderError> {
        parse_json_response(response, context).await
    }

    fn ensure_api_key(&self) -> Result<(), ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::MissingApiKey);
        }
        Ok(())
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    async fn send(
        &self,
        context: impl Into<String>,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, ProviderError> {
        send_checked(ProviderKind::CurseForge, context, request).await
    }

    pub async fn test_connection(&self) -> Result<usize, ProviderError> {
        let types = self.get_version_types().await?;
        Ok(types.len())
    }

    pub async fn get_version_types(&self) -> Result<Vec<GameVersionType>, ProviderError> {
        self.ensure_api_key()?;
        let response = self
            .send(
                "GET /version-types",
                self.http
                    .get(self.url(&format!("/games/{WOW_GAME_ID}/version-types")))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json"),
            )
            .await?;
        let payload: CfDataResponse<Vec<CfGameVersionType>> =
            Self::parse_json(response, "GET /version-types").await?;
        Ok(payload
            .data
            .into_iter()
            .map(|vt| GameVersionType {
                id: vt.id,
                game_id: vt.game_id,
                name: vt.name,
                slug: vt.slug,
            })
            .collect())
    }

    pub async fn match_fingerprints(
        &self,
        fingerprints: &[u32],
    ) -> Result<FingerprintLookupResult, ProviderError> {
        if fingerprints.is_empty() {
            return Ok(FingerprintLookupResult::default());
        }
        self.ensure_api_key()?;

        let response = self
            .send(
                "POST /fingerprints",
                self.http
                    .post(self.url(&format!("/fingerprints/{WOW_GAME_ID}")))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json")
                    .json(&json!({ "fingerprints": fingerprints })),
            )
            .await?;
        let payload: CfDataResponse<CfFingerprintsResult> =
            Self::parse_json(response, "POST /fingerprints").await?;
        let data = payload.data;

        Ok(FingerprintLookupResult {
            exact_matches: data
                .exact_matches
                .into_iter()
                .map(|m| FingerprintMatch {
                    external_id: m.id.to_string(),
                    file: m.file.into_remote(Some(m.id)),
                })
                .collect(),
            partial_matches: data
                .partial_matches
                .into_iter()
                .map(|m| FingerprintMatch {
                    external_id: m.id.to_string(),
                    file: m.file.into_remote(Some(m.id)),
                })
                .collect(),
            installed_fingerprints: data
                .installed_fingerprints
                .into_iter()
                .filter_map(|v| u32::try_from(v).ok())
                .collect(),
            unmatched_fingerprints: data
                .unmatched_fingerprints
                .into_iter()
                .filter_map(|v| u32::try_from(v).ok())
                .collect(),
        })
    }

    pub async fn search(&self, query: &SearchQuery) -> Result<Vec<RemoteAddon>, ProviderError> {
        self.ensure_api_key()?;
        let mut params: Vec<(&str, String)> = vec![
            ("gameId", WOW_GAME_ID.to_string()),
            ("classId", WOW_ADDONS_CLASS_ID.to_string()),
        ];

        if let Some(vt) = query.game_version_type_id {
            params.push(("gameVersionTypeId", vt.to_string()));
        }
        if let Some(ref filter) = query.search_filter {
            let trimmed = filter.trim();
            if !trimmed.is_empty() {
                params.push(("searchFilter", trimmed.to_owned()));
            }
        }
        if let Some(sort_field) = query.sort_field {
            params.push(("sortField", sort_field.to_string()));
        }
        if let Some(ref sort_order) = query.sort_order {
            params.push(("sortOrder", sort_order.clone()));
        }
        if let Some(page_size) = query.page_size {
            params.push(("pageSize", page_size.to_string()));
        }
        if let Some(index) = query.index {
            params.push(("index", index.to_string()));
        }

        let response = self
            .send(
                "GET /mods/search",
                self.http
                    .get(self.url("/mods/search"))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json")
                    .query(&params),
            )
            .await?;
        let payload: CfDataResponse<Vec<CfMod>> =
            Self::parse_json(response, "GET /mods/search").await?;
        Ok(payload.data.into_iter().map(CfMod::into_remote).collect())
    }

    pub async fn get_addon(&self, external_id: &str) -> Result<RemoteAddon, ProviderError> {
        self.ensure_api_key()?;
        let mod_id = parse_mod_id(external_id)?;
        let context = format!("GET /mods/{mod_id}");

        let response = self
            .send(
                &context,
                self.http
                    .get(self.url(&format!("/mods/{mod_id}")))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json"),
            )
            .await?;
        let payload: CfDataResponse<CfMod> = Self::parse_json(response, &context).await?;
        Ok(payload.data.into_remote())
    }

    pub async fn get_addons_batch(
        &self,
        external_ids: &[String],
    ) -> Result<Vec<RemoteAddon>, ProviderError> {
        if external_ids.is_empty() {
            return Ok(Vec::new());
        }
        self.ensure_api_key()?;

        let mut mod_ids = Vec::with_capacity(external_ids.len());
        for id in external_ids {
            mod_ids.push(parse_mod_id(id)?);
        }

        let response = self
            .send(
                "POST /mods",
                self.http
                    .post(self.url("/mods"))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json")
                    .json(&json!({ "modIds": mod_ids })),
            )
            .await?;
        let payload: CfDataResponse<Vec<CfMod>> = Self::parse_json(response, "POST /mods").await?;
        Ok(payload.data.into_iter().map(CfMod::into_remote).collect())
    }

    pub async fn get_addon_files(
        &self,
        external_id: &str,
        game_version_type_id: Option<i64>,
    ) -> Result<Vec<RemoteFile>, ProviderError> {
        self.ensure_api_key()?;
        let mod_id = parse_mod_id(external_id)?;
        let context = format!("GET /mods/{mod_id}/files");

        let mut req = self
            .http
            .get(self.url(&format!("/mods/{mod_id}/files")))
            .timeout(API_REQUEST_TIMEOUT)
            .header("x-api-key", &self.api_key)
            .header("Accept", "application/json");
        if let Some(vt) = game_version_type_id {
            req = req.query(&[("gameVersionTypeId", vt.to_string())]);
        }

        let response = self.send(&context, req).await?;
        let payload: CfDataResponse<Vec<CfFile>> = Self::parse_json(response, &context).await?;
        Ok(payload
            .data
            .into_iter()
            .map(|f| f.into_remote(Some(mod_id)))
            .collect())
    }

    pub async fn get_description_text(&self, external_id: &str) -> Result<String, ProviderError> {
        self.ensure_api_key()?;
        let mod_id = parse_mod_id(external_id)?;
        let context = format!("GET /mods/{mod_id}/description");

        let response = self
            .send(
                &context,
                self.http
                    .get(self.url(&format!("/mods/{mod_id}/description")))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json"),
            )
            .await?;
        let payload: CfDataResponse<Option<String>> = Self::parse_json(response, &context).await?;
        Ok(html_to_plain_text(&payload.data.unwrap_or_default()))
    }

    pub async fn get_changelog_text(
        &self,
        external_id: &str,
        file_id: i64,
    ) -> Result<String, ProviderError> {
        self.ensure_api_key()?;
        let mod_id = parse_mod_id(external_id)?;
        let context = format!("GET /mods/{mod_id}/files/{file_id}/changelog");

        let response = self
            .send(
                &context,
                self.http
                    .get(self.url(&format!("/mods/{mod_id}/files/{file_id}/changelog")))
                    .timeout(API_REQUEST_TIMEOUT)
                    .header("x-api-key", &self.api_key)
                    .header("Accept", "application/json"),
            )
            .await?;
        let payload: CfDataResponse<Option<String>> = Self::parse_json(response, &context).await?;
        Ok(html_to_plain_text(&payload.data.unwrap_or_default()))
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
            ProviderKind::CurseForge,
            on_progress,
        )
        .await
    }
}

fn parse_mod_id(external_id: &str) -> Result<i64, ProviderError> {
    external_id.trim().parse::<i64>().map_err(|_| {
        ProviderError::InvalidInput(format!("invalid CurseForge mod ID: {external_id}"))
    })
}

pub fn html_to_plain_text(html: &str) -> String {
    let s = RE_HTML_BR.replace_all(html, "\n");
    let s = RE_HTML_LI.replace_all(&s, "\n• ");
    let s = RE_HTML_BLOCK.replace_all(&s, "\n");
    let s = RE_HTML_TAG.replace_all(&s, "");
    let s = s
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");

    let mut lines = Vec::new();
    for line in s.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed);
        }
    }
    lines.join("\n")
}

#[derive(Debug, Deserialize)]
struct CfDataResponse<T> {
    data: T,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfGameVersionType {
    id: i64,
    game_id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    slug: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintsResult {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    exact_matches: Vec<CfFingerprintMatch>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    partial_matches: Vec<CfFingerprintMatch>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    installed_fingerprints: Vec<u64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    unmatched_fingerprints: Vec<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintMatch {
    id: i64,
    file: CfFile,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfMod {
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    download_count: Option<f64>,
    #[serde(default)]
    allow_mod_distribution: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    authors: Vec<CfAuthor>,
    #[serde(default)]
    links: Option<CfLinks>,
    #[serde(default)]
    logo: Option<CfLogo>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    screenshots: Vec<CfScreenshot>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    categories: Vec<CfCategory>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    latest_files: Vec<CfFile>,
}

impl CfMod {
    fn into_remote(self) -> RemoteAddon {
        let authors: Vec<String> = self
            .authors
            .into_iter()
            .map(|a| a.name.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        let author = if authors.is_empty() {
            None
        } else {
            Some(authors.join(", "))
        };
        let allow_distribution = self.allow_mod_distribution.unwrap_or(true);
        let download_count = self.download_count.and_then(|v| {
            if v >= 0.0 {
                Some(v.round() as u64)
            } else {
                None
            }
        });
        let mod_id = self.id;
        let screenshots = self
            .screenshots
            .into_iter()
            .filter_map(|s| {
                let url = s.url.unwrap_or_default().trim().to_string();
                if url.is_empty() {
                    return None;
                }
                let thumb = s.thumbnail_url.filter(|u| !u.trim().is_empty());
                Some(AddonScreenshot {
                    id: s.id,
                    title: s.title.unwrap_or_default(),
                    description: s.description.unwrap_or_default(),
                    thumbnail_url: thumb,
                    url,
                })
            })
            .collect();

        let website_url = self.links.as_ref().and_then(|l| l.website_url.clone());
        let source_url = self.links.and_then(|l| l.source_url);

        RemoteAddon {
            provider: "curseforge".to_string(),
            external_id: mod_id.to_string(),
            name: self.name,
            slug: self.slug,
            summary: self.summary,
            author,
            website_url,
            source_url,
            thumbnail_url: self.logo.and_then(|l| l.thumbnail_url.or(l.url)),
            screenshots,
            download_count,
            allow_distribution,
            latest_files: self
                .latest_files
                .into_iter()
                .map(|f| f.into_remote(Some(mod_id)))
                .collect(),
            categories: self
                .categories
                .into_iter()
                .map(|c| c.name.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct CfAuthor {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLinks {
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLogo {
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfScreenshot {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: i64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CfCategory {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFile {
    id: i64,
    #[serde(default)]
    mod_id: Option<i64>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    file_name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    release_type: i32,
    #[serde(default)]
    file_date: Option<String>,
    #[serde(default)]
    file_length: Option<i64>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    is_available: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    game_versions: Vec<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    sortable_game_versions: Vec<CfSortableGameVersion>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    modules: Vec<CfModule>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    dependencies: Vec<CfFileDependency>,
}

const CF_REQUIRED_DEPENDENCY: i32 = 3;

impl CfFile {
    fn into_remote(self, fallback_mod_id: Option<i64>) -> RemoteFile {
        let game_version_type_ids = self
            .sortable_game_versions
            .into_iter()
            .filter_map(|s| s.game_version_type_id)
            .collect();
        let required_dependencies = self
            .dependencies
            .into_iter()
            .filter(|d| d.relation_type == CF_REQUIRED_DEPENDENCY)
            .filter_map(|d| {
                d.mod_id
                    .filter(|id| *id > 0)
                    .map(RemoteDependency::curseforge_mod)
            })
            .collect();

        RemoteFile {
            id: self.id,
            addon_id: self.mod_id.or(fallback_mod_id).unwrap_or(0),
            display_name: self.display_name.unwrap_or_else(|| self.file_name.clone()),
            file_name: self.file_name,
            release_channel: ReleaseChannel::from_curseforge_release_type(self.release_type),
            file_date: self.file_date,
            file_length: self.file_length,
            download_url: self.download_url,
            game_versions: self.game_versions.into_iter().flatten().collect(),
            game_version_type_ids,
            modules: self
                .modules
                .into_iter()
                .filter_map(|m| {
                    u32::try_from(m.fingerprint)
                        .ok()
                        .map(|fingerprint| RemoteFileModule {
                            name: m.name,
                            fingerprint,
                        })
                })
                .collect(),
            is_available: self.is_available.unwrap_or(true),
            required_dependencies,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFileDependency {
    #[serde(default)]
    mod_id: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    relation_type: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfSortableGameVersion {
    #[serde(default)]
    game_version_type_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct CfModule {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    fingerprint: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_null_unmatched_fingerprints_and_redacts_debug() {
        let json_str = r#"{
            "data": {
                "exactMatches": [
                    {
                        "id": 6273,
                        "file": {
                            "id": 10216370,
                            "modId": 6273,
                            "displayName": "BugSack-v12.1.12.zip",
                            "fileName": "BugSack-v12.1.12.zip",
                            "releaseType": 1,
                            "downloadUrl": null,
                            "modules": [{"name": "BugSack", "fingerprint": 215488954}]
                        }
                    }
                ],
                "partialMatches": null,
                "installedFingerprints": [215488954],
                "unmatchedFingerprints": null
            }
        }"#;
        let parsed: CfDataResponse<CfFingerprintsResult> = serde_json::from_str(json_str).unwrap();
        assert_eq!(parsed.data.exact_matches.len(), 1);
        assert!(parsed.data.unmatched_fingerprints.is_empty());

        let client = CurseForgeClient::new("super-secret-key").unwrap();
        let dbg = format!("{client:?}");
        assert!(!dbg.contains("super-secret-key"));
        assert!(dbg.contains("[REDACTED]"));
    }

    #[test]
    fn parses_mod_logo_and_screenshots() {
        let json_str = r#"{
            "data": {
                "id": 100,
                "name": "AdvancedInterfaceOptions",
                "downloadCount": 10234567.0,
                "links": {
                    "websiteUrl": "https://www.curseforge.com/wow/addons/advancedinterfaceoptions",
                    "sourceUrl": "https://github.com/Stanzilla/AdvancedInterfaceOptions"
                },
                "logo": {
                    "thumbnailUrl": "https://media.forgecdn.net/avatars/thumbnails/1.png",
                    "url": "https://media.forgecdn.net/avatars/1.png"
                },
                "screenshots": [
                    {
                        "id": 1,
                        "title": "Main Panel",
                        "description": "Settings overview",
                        "thumbnailUrl": "https://media.forgecdn.net/attachments/thumbnails/s1.jpg",
                        "url": "https://media.forgecdn.net/attachments/s1.jpg"
                    },
                    {
                        "id": 2,
                        "title": null,
                        "description": null,
                        "thumbnailUrl": null,
                        "url": ""
                    }
                ],
                "latestFiles": []
            }
        }"#;
        let parsed: CfDataResponse<CfMod> = serde_json::from_str(json_str).unwrap();
        let remote = parsed.data.into_remote();
        assert_eq!(
            remote.thumbnail_url.as_deref(),
            Some("https://media.forgecdn.net/avatars/thumbnails/1.png")
        );
        assert_eq!(remote.screenshots.len(), 1);
        assert_eq!(remote.screenshots[0].title, "Main Panel");
        assert_eq!(remote.download_count, Some(10_234_567));
        assert_eq!(
            remote.source_url.as_deref(),
            Some("https://github.com/Stanzilla/AdvancedInterfaceOptions")
        );
    }

    #[test]
    fn converts_html_changelog_to_clean_text() {
        let html = "<h1>BugSack</h1><ul><li>Fix <code>search</code> &amp; sort</li><li>Add feature</li></ul>";
        let text = html_to_plain_text(html);
        assert!(text.contains("BugSack"));
        assert!(text.contains("• Fix search & sort"));
        assert!(text.contains("• Add feature"));
    }

    #[test]
    fn handles_null_fields_and_large_fingerprints() {
        let json_str = r#"{
            "data": {
                "id": 999,
                "name": null,
                "authors": [{"name": null}, {"name": "AuthorOne"}],
                "screenshots": [{"id": null, "url": "https://media.forgecdn.net/s.png"}],
                "categories": [{"name": null}],
                "latestFiles": [
                    {
                        "id": 55,
                        "fileName": null,
                        "releaseType": null,
                        "gameVersions": ["11.1.0", null],
                        "modules": [
                            {"name": "Main", "fingerprint": 215488954},
                            {"name": "NullFp", "fingerprint": null},
                            {"name": "HugeFp", "fingerprint": 9999999999}
                        ]
                    }
                ]
            }
        }"#;
        let parsed: CfDataResponse<CfMod> = serde_json::from_str(json_str).unwrap();
        let remote = parsed.data.into_remote();
        assert_eq!(remote.author.as_deref(), Some("AuthorOne"));
        assert_eq!(remote.screenshots.len(), 1);
        assert!(remote.categories.is_empty());
        assert_eq!(remote.latest_files[0].game_versions, vec!["11.1.0"]);
        assert_eq!(remote.latest_files[0].modules.len(), 2);

        let null_text: CfDataResponse<Option<String>> =
            serde_json::from_str(r#"{"data": null}"#).unwrap();
        assert!(null_text.data.is_none());
    }

    #[test]
    fn extracts_required_curseforge_dependencies() {
        let json_str = r#"{
            "id": 55,
            "modId": 100,
            "fileName": "Main-1.0.zip",
            "releaseType": 1,
            "dependencies": [
                {"modId": 6273, "relationType": 3},
                {"modId": 12, "relationType": 2},
                {"modId": 99, "relationType": 1},
                {"modId": null, "relationType": 3},
                {"modId": 0, "relationType": 3}
            ]
        }"#;
        let parsed: CfFile = serde_json::from_str(json_str).unwrap();
        let remote = parsed.into_remote(Some(100));
        assert_eq!(remote.required_curseforge_mod_ids(), vec![6273]);
    }
}
