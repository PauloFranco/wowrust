//! Wago Addons External API client (`https://addons.wago.io/api/external`).

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::providers::curseforge::html_to_plain_text;
use crate::providers::{
    AddonScreenshot, ProviderError, ReleaseChannel, RemoteAddon, RemoteFile, check_http_response,
    deserialize_null_default, download_file_with_progress, parse_json_response,
};

pub const WAGO_API_BASE_URL: &str = "https://addons.wago.io/api/external";
const API_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub struct WagoClient {
    api_key: String,
    base_url: String,
    http: Client,
}

impl fmt::Debug for WagoClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WagoClient")
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl WagoClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ProviderError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .user_agent("WowRust/0.6.0")
            .build()
            .map_err(|err| ProviderError::from_reqwest("initializing Wago HTTP client", err))?;
        Ok(Self {
            api_key: api_key.into(),
            base_url: WAGO_API_BASE_URL.to_owned(),
            http,
        })
    }

    fn ensure_api_key(&self) -> Result<&str, ProviderError> {
        let trimmed = self.api_key.trim();
        if trimmed.is_empty() {
            return Err(ProviderError::MissingWagoKey);
        }
        Ok(trimmed)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    fn apply_auth(
        &self,
        req: reqwest::RequestBuilder,
        key: &str,
    ) -> reqwest::RequestBuilder {
        req.bearer_auth(key).header("Accept", "application/json")
    }

    /// Tests connectivity and key validity using the popular addons endpoint.
    pub async fn test_connection(&self) -> Result<usize, ProviderError> {
        let key = self.ensure_api_key()?;
        let req = self.apply_auth(
            self.http
                .get(self.url("/addons/popular"))
                .query(&[("game_version", "retail")])
                .timeout(API_REQUEST_TIMEOUT),
            key,
        );
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::from_reqwest("testing Wago API key", e))?;
        let resp = check_http_response(resp).await?;
        let parsed: WagoSearchResponse = parse_json_response(resp, "Wago popular addons").await?;
        Ok(parsed.data.len())
    }

    /// Searches Wago Addons, or loads popular addons when `query` is blank.
    pub async fn search(
        &self,
        query: &str,
        flavor: &str,
        channel: ReleaseChannel,
        sort_field: i32,
    ) -> Result<Vec<RemoteAddon>, ProviderError> {
        let key = self.ensure_api_key()?;
        let gv = wago_game_version(flavor);
        let trimmed = query.trim();

        let req = if trimmed.is_empty() {
            self.apply_auth(
                self.http
                    .get(self.url("/addons/popular"))
                    .query(&[("game_version", gv)])
                    .timeout(API_REQUEST_TIMEOUT),
                key,
            )
        } else {
            let stab = wago_stability(channel);
            self.apply_auth(
                self.http
                    .get(self.url("/addons/_search"))
                    .query(&[
                        ("query", trimmed),
                        ("game_version", gv),
                        ("stability", stab),
                    ])
                    .timeout(API_REQUEST_TIMEOUT),
                key,
            )
        };

        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::from_reqwest("searching Wago addons", e))?;
        let resp = check_http_response(resp).await?;
        let parsed: WagoSearchResponse = parse_json_response(resp, "Wago search").await?;

        let mut results: Vec<RemoteAddon> = parsed
            .data
            .iter()
            .filter(|item| !item.id.trim().is_empty())
            .map(|item| search_item_to_remote(item, channel))
            .collect();

        match sort_field {
            6 => results.sort_by(|a, b| b.download_count.cmp(&a.download_count)),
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
            _ => {}
        }

        Ok(results)
    }

    /// Matches installed addon folders against Wago via fingerprint hash and TOC IDs.
    pub async fn match_addons(
        &self,
        flavor: &str,
        inputs: &[WagoMatchInput],
    ) -> Result<Vec<WagoScanAddon>, ProviderError> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let key = self.ensure_api_key()?;
        let body = WagoMatchRequest {
            game_version: wago_game_version(flavor),
            addons: inputs,
        };
        let req = self.apply_auth(
            self.http
                .post(self.url("/addons/_match"))
                .json(&body)
                .timeout(API_REQUEST_TIMEOUT),
            key,
        );
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::from_reqwest("matching Wago addons", e))?;
        let resp = check_http_response(resp).await?;
        let parsed: WagoScanResponse = parse_json_response(resp, "Wago _match").await?;
        Ok(parsed
            .addons
            .into_iter()
            .flatten()
            .filter(|a| !a.id.trim().is_empty())
            .collect())
    }

    /// Bulk-fetches latest releases for tracked Wago addon IDs.
    pub async fn get_recents(
        &self,
        flavor: &str,
        addon_ids: &[String],
    ) -> Result<HashMap<String, WagoScanAddon>, ProviderError> {
        if addon_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let key = self.ensure_api_key()?;
        let body = WagoRecentsRequest {
            game_version: wago_game_version(flavor),
            addons: addon_ids,
        };
        let req = self.apply_auth(
            self.http
                .post(self.url("/addons/_recents"))
                .json(&body)
                .timeout(API_REQUEST_TIMEOUT),
            key,
        );
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::from_reqwest("fetching Wago recent releases", e))?;
        let resp = check_http_response(resp).await?;
        let parsed: WagoRecentsResponse = parse_json_response(resp, "Wago _recents").await?;
        Ok(parsed.addons)
    }

    /// Fetches full details (`description`, `changelog`, `gallery`) for a Wago addon.
    ///
    /// When `flavor` is provided, also queries `_recents` for that exact flavor so flavor-specific
    /// release links (e.g. `forever`, `classic`, `mop`) win over the generic detail payload.
    pub async fn get_addon_with_detail(
        &self,
        external_id: &str,
        flavor: Option<&str>,
        channel: ReleaseChannel,
    ) -> Result<(RemoteAddon, Option<String>, Option<String>), ProviderError> {
        let key = self.ensure_api_key()?;
        let trimmed_id = external_id.trim();
        if trimmed_id.is_empty() {
            return Err(ProviderError::InvalidInput(
                "Wago addon ID cannot be empty.".to_owned(),
            ));
        }

        let detail_fut = async {
            let req = self.apply_auth(
                self.http
                    .get(self.url(&format!("/addons/{trimmed_id}")))
                    .timeout(API_REQUEST_TIMEOUT),
                key,
            );
            let resp = req
                .send()
                .await
                .map_err(|e| ProviderError::from_reqwest("fetching Wago addon details", e))?;
            let resp = check_http_response(resp).await?;
            parse_json_response::<WagoAddonDetail>(resp, "Wago addon detail").await
        };

        let recents_fut = async {
            match flavor {
                Some(fl) => self
                    .get_recents(fl, &[trimmed_id.to_owned()])
                    .await
                    .ok()
                    .and_then(|mut map| map.remove(trimmed_id)),
                None => None,
            }
        };

        let (detail_res, recent_scan) = tokio::join!(detail_fut, recents_fut);
        let detail = detail_res?;

        let detail_releases = detail
            .recent_releases
            .as_ref()
            .or(detail.recent_release.as_ref());

        let chosen_changelog = detail_releases
            .and_then(|map| select_release_for_channel(map, channel))
            .and_then(|(rel, _)| rel.changelog.as_deref())
            .and_then(format_wago_text);

        let mut remote = detail_to_remote(&detail, channel);

        if let Some(scan_addon) = recent_scan {
            let scan_remote = scan_addon_to_remote(&scan_addon, channel);
            if !scan_remote.latest_files.is_empty() {
                remote.latest_files = scan_remote.latest_files;
            }
            if remote.website_url.is_none() {
                remote.website_url = scan_remote.website_url;
            }
            if remote.thumbnail_url.is_none() {
                remote.thumbnail_url = scan_remote.thumbnail_url;
            }
        }

        let description = detail.description.as_deref().and_then(format_wago_text);

        Ok((remote, description, chosen_changelog))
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
        let key = self.ensure_api_key()?;
        let authed_url = append_token_query(url, key);
        download_file_with_progress(
            &self.http,
            &authed_url,
            dest_path,
            DOWNLOAD_TIMEOUT,
            None,
            on_progress,
        )
        .await
    }
}

pub fn wago_game_version(flavor: &str) -> &'static str {
    match flavor {
        "retail" | "xptr" | "beta" => "retail",
        "forever" => "forever",
        "classic_era" => "classic",
        "classic" => "mop",
        _ => "retail",
    }
}

pub fn wago_stability(channel: ReleaseChannel) -> &'static str {
    match channel {
        ReleaseChannel::Release => "stable",
        ReleaseChannel::Beta => "beta",
        ReleaseChannel::Alpha => "alpha",
    }
}

pub fn append_token_query(url: &str, token: &str) -> String {
    let trimmed_url = url.trim();
    let trimmed_token = token.trim();
    if trimmed_token.is_empty()
        || trimmed_url.contains("token=")
        || trimmed_url.is_empty()
    {
        return trimmed_url.to_owned();
    }
    let sep = if trimmed_url.contains('?') { '&' } else { '?' };
    format!("{trimmed_url}{sep}token={trimmed_token}")
}

#[derive(Debug, Serialize)]
pub struct WagoMatchInput {
    pub name: String,
    pub hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wago: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cf: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wowi: Option<String>,
}

#[derive(Debug, Serialize)]
struct WagoMatchRequest<'a> {
    game_version: &'a str,
    addons: &'a [WagoMatchInput],
}

#[derive(Debug, Serialize)]
struct WagoRecentsRequest<'a> {
    game_version: &'a str,
    addons: &'a [String],
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct WagoScanModule {
    #[serde(default)]
    pub hash: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct WagoScanRelease {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub patch: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub supported_patches: Vec<String>,
    #[serde(default, alias = "download_link")]
    pub link: Option<String>,
    #[serde(default)]
    pub changelog: Option<String>,
    #[serde(default)]
    pub logical_timestamp: Option<i64>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct WagoReleaseMap {
    #[serde(default)]
    pub stable: Option<WagoScanRelease>,
    #[serde(default)]
    pub beta: Option<WagoScanRelease>,
    #[serde(default)]
    pub alpha: Option<WagoScanRelease>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct WagoScanAddon {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub name: String,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub website_url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub authors: Vec<String>,
    #[serde(default)]
    pub cf: Option<String>,
    #[serde(default)]
    pub wago: Option<String>,
    #[serde(default)]
    pub wowi: Option<String>,
    #[serde(default)]
    pub matched_release: Option<WagoScanRelease>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub modules: HashMap<String, WagoScanModule>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub recent_releases: WagoReleaseMap,
}

#[derive(Debug, Default, Deserialize)]
struct WagoScanResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    addons: Vec<Option<WagoScanAddon>>,
}

#[derive(Debug, Default, Deserialize)]
struct WagoRecentsResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    addons: HashMap<String, WagoScanAddon>,
}

#[derive(Debug, Default, Deserialize)]
struct WagoSearchResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    data: Vec<WagoSearchItem>,
}

#[derive(Debug, Default, Deserialize)]
struct WagoSearchItem {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    display_name: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    thumbnail_image: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    authors: Vec<String>,
    #[serde(default)]
    download_count: Option<u64>,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    releases: WagoReleaseMap,
}

#[derive(Debug, Default, Deserialize)]
struct WagoAddonDetail {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    display_name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    authors: Vec<String>,
    #[serde(default)]
    download_count: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    gallery: Vec<String>,
    #[serde(default)]
    thumbnail_image: Option<String>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    recent_releases: Option<WagoReleaseMap>,
    #[serde(default)]
    recent_release: Option<WagoReleaseMap>,
}

fn fnv1a_positive_i64(input: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    ((hash & 0x7fff_ffff_ffff_ffff) as i64).max(1)
}

fn release_to_id(r: &WagoScanRelease) -> i64 {
    if let Some(ref ts) = r.created_at
        && let Ok(dt) = chrono::DateTime::parse_from_rfc3339(ts.trim())
    {
        return dt.timestamp_millis();
    }
    if let Some(logical) = r.logical_timestamp
        && logical > 0
    {
        return logical;
    }
    if let Some(ref id) = r.id
        && !id.trim().is_empty()
    {
        return fnv1a_positive_i64(id.trim());
    }
    if let Some(ref label) = r.label
        && !label.trim().is_empty()
    {
        return fnv1a_positive_i64(label.trim());
    }
    1
}

fn release_to_remote_file(
    addon_id_hash: i64,
    r: &WagoScanRelease,
    ch: ReleaseChannel,
) -> RemoteFile {
    let label = r
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| r.id.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("latest")
        .to_owned();
    let mut game_versions = r.supported_patches.clone();
    if game_versions.is_empty()
        && let Some(ref patch) = r.patch
        && !patch.trim().is_empty()
    {
        game_versions.push(patch.trim().to_owned());
    }

    RemoteFile {
        id: release_to_id(r),
        addon_id: addon_id_hash,
        display_name: label.clone(),
        file_name: format!("{label}.zip"),
        release_channel: ch,
        file_date: r.created_at.clone(),
        file_length: None,
        download_url: r
            .link
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        game_versions,
        game_version_type_ids: Vec::new(),
        modules: Vec::new(),
        is_available: true,
    }
}

pub fn select_release_for_channel(
    map: &WagoReleaseMap,
    channel: ReleaseChannel,
) -> Option<(&WagoScanRelease, ReleaseChannel)> {
    let mut entries: Vec<(&WagoScanRelease, ReleaseChannel, i64)> = Vec::new();
    if let Some(ref rel) = map.stable {
        entries.push((rel, ReleaseChannel::Release, release_to_id(rel)));
    }
    if let Some(ref rel) = map.beta {
        entries.push((rel, ReleaseChannel::Beta, release_to_id(rel)));
    }
    if let Some(ref rel) = map.alpha {
        entries.push((rel, ReleaseChannel::Alpha, release_to_id(rel)));
    }
    entries.sort_by(|a, b| b.2.cmp(&a.2));

    entries
        .iter()
        .find(|(_, ch, _)| channel.allows(*ch))
        .or_else(|| entries.first())
        .map(|(rel, ch, _)| (*rel, *ch))
}

fn collect_ordered_files(
    addon_id: &str,
    map: &WagoReleaseMap,
    channel: ReleaseChannel,
) -> Vec<RemoteFile> {
    let addon_hash = fnv1a_positive_i64(addon_id);
    let mut pairs: Vec<(&WagoScanRelease, ReleaseChannel)> = Vec::new();
    if let Some(ref rel) = map.stable {
        pairs.push((rel, ReleaseChannel::Release));
    }
    if let Some(ref rel) = map.beta {
        pairs.push((rel, ReleaseChannel::Beta));
    }
    if let Some(ref rel) = map.alpha {
        pairs.push((rel, ReleaseChannel::Alpha));
    }
    pairs.sort_by(|a, b| release_to_id(b.0).cmp(&release_to_id(a.0)));

    let preferred_ch = select_release_for_channel(map, channel).map(|(_, ch)| ch);
    let mut files = Vec::new();
    if let Some((best, best_ch)) = select_release_for_channel(map, channel) {
        files.push(release_to_remote_file(addon_hash, best, best_ch));
    }
    for (rel, ch) in pairs {
        if preferred_ch == Some(ch) {
            continue;
        }
        files.push(release_to_remote_file(addon_hash, rel, ch));
    }
    files
}

fn non_empty_string(opt: &Option<String>) -> Option<String> {
    opt.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn default_website_url(id: &str, explicit: &Option<String>) -> Option<String> {
    non_empty_string(explicit).or_else(|| {
        let trimmed = id.trim();
        (!trimmed.is_empty()).then(|| format!("https://addons.wago.io/addons/{trimmed}"))
    })
}

fn format_author_list(authors: &[String]) -> Option<String> {
    let list: Vec<&str> = authors
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    (!list.is_empty()).then(|| list.join(", "))
}

pub fn scan_addon_to_remote(addon: &WagoScanAddon, channel: ReleaseChannel) -> RemoteAddon {
    let latest_files = collect_ordered_files(&addon.id, &addon.recent_releases, channel);
    RemoteAddon {
        provider: "wago".to_owned(),
        external_id: addon.id.clone(),
        name: if addon.name.trim().is_empty() {
            addon.id.clone()
        } else {
            addon.name.clone()
        },
        slug: None,
        summary: None,
        author: format_author_list(&addon.authors),
        website_url: default_website_url(&addon.id, &addon.website_url),
        source_url: None,
        thumbnail_url: non_empty_string(&addon.thumbnail),
        screenshots: Vec::new(),
        download_count: None,
        allow_distribution: true,
        latest_files,
        categories: Vec::new(),
    }
}

pub fn scan_matched_file(addon: &WagoScanAddon) -> Option<RemoteFile> {
    addon.matched_release.as_ref().map(|rel| {
        release_to_remote_file(
            fnv1a_positive_i64(&addon.id),
            rel,
            ReleaseChannel::Release,
        )
    })
}

fn search_item_to_remote(item: &WagoSearchItem, channel: ReleaseChannel) -> RemoteAddon {
    RemoteAddon {
        provider: "wago".to_owned(),
        external_id: item.id.clone(),
        name: if item.display_name.trim().is_empty() {
            item.id.clone()
        } else {
            item.display_name.clone()
        },
        slug: None,
        summary: non_empty_string(&item.summary),
        author: format_author_list(&item.authors),
        website_url: default_website_url(&item.id, &item.website_url),
        source_url: None,
        thumbnail_url: non_empty_string(&item.thumbnail_image),
        screenshots: Vec::new(),
        download_count: item.download_count,
        allow_distribution: true,
        latest_files: collect_ordered_files(&item.id, &item.releases, channel),
        categories: Vec::new(),
    }
}

fn detail_to_remote(detail: &WagoAddonDetail, channel: ReleaseChannel) -> RemoteAddon {
    let release_map = detail
        .recent_releases
        .as_ref()
        .or(detail.recent_release.as_ref())
        .cloned()
        .unwrap_or_default();

    let screenshots = detail
        .gallery
        .iter()
        .enumerate()
        .filter_map(|(idx, raw)| {
            let url = raw.trim();
            (!url.is_empty()).then(|| AddonScreenshot {
                id: (idx + 1) as i64,
                title: format!("Preview {}", idx + 1),
                description: String::new(),
                thumbnail_url: Some(url.to_owned()),
                url: url.to_owned(),
            })
        })
        .collect();

    RemoteAddon {
        provider: "wago".to_owned(),
        external_id: detail.id.clone(),
        name: if detail.display_name.trim().is_empty() {
            detail.id.clone()
        } else {
            detail.display_name.clone()
        },
        slug: non_empty_string(&detail.slug),
        summary: non_empty_string(&detail.summary),
        author: format_author_list(&detail.authors),
        website_url: default_website_url(&detail.id, &detail.website_url)
            .or_else(|| non_empty_string(&detail.website)),
        source_url: None,
        thumbnail_url: non_empty_string(&detail.thumbnail_image),
        screenshots,
        download_count: detail.download_count,
        allow_distribution: true,
        latest_files: collect_ordered_files(&detail.id, &release_map, channel),
        categories: Vec::new(),
    }
}

fn format_wago_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let cleaned = if lower.contains("<p")
        || lower.contains("<br")
        || lower.contains("<div")
        || lower.contains("<ul")
    {
        html_to_plain_text(trimmed)
    } else {
        trimmed.to_owned()
    };
    let final_str = cleaned.trim().to_owned();
    (!final_str.is_empty()).then_some(final_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wago_detail_scan_with_nulls_and_selects_channel() {
        let scan_json = r#"{
            "addons": [
                null,
                {
                    "id": "qv633o6b",
                    "name": "Deadly Boss Mods (DBM)",
                    "authors": ["MysticalOS"],
                    "cf": "3358",
                    "wago": "qv633o6b",
                    "matched_release": {
                        "id": "rel-old",
                        "label": "12.1.5",
                        "created_at": "2026-12-01T10:00:00Z",
                        "supported_patches": ["12.1.7"]
                    },
                    "modules": {
                        "DBM-Core": { "hash": "123456" },
                        "DBM-StatusBarTimers": { "hash": null }
                    },
                    "recent_releases": {
                        "stable": {
                            "id": "rel-stable",
                            "label": "12.1.6",
                            "created_at": "2026-12-10T10:00:00Z",
                            "link": "https://addons.wago.io/api/external/downloads/dbm-stable.zip"
                        },
                        "alpha": {
                            "id": "rel-alpha",
                            "label": "12.1.7-alpha",
                            "created_at": "2026-12-12T10:00:00Z",
                            "link": "https://addons.wago.io/api/external/downloads/dbm-alpha.zip"
                        }
                    }
                }
            ]
        }"#;
        let scan: WagoScanResponse = serde_json::from_str(scan_json).unwrap();
        let addons: Vec<WagoScanAddon> = scan.addons.into_iter().flatten().collect();
        assert_eq!(addons.len(), 1);
        let remote_release = scan_addon_to_remote(&addons[0], ReleaseChannel::Release);
        assert_eq!(remote_release.latest_files[0].display_name, "12.1.6");
        let remote_alpha = scan_addon_to_remote(&addons[0], ReleaseChannel::Alpha);
        assert_eq!(remote_alpha.latest_files[0].display_name, "12.1.7-alpha");
        let matched = scan_matched_file(&addons[0]).unwrap();
        assert!(remote_release.latest_files[0].id > matched.id);

        let detail_json = r#"{
            "id": "qv633o6b",
            "display_name": "Deadly Boss Mods (DBM)",
            "summary": "Boss timers",
            "description": "<p>Full boss mod suite.</p>",
            "authors": ["MysticalOS"],
            "download_count": 4500000,
            "gallery": ["https://media.wago.io/img1.png", ""],
            "thumbnail_image": "https://media.wago.io/thumb.png",
            "recent_release": {
                "stable": {
                    "label": "12.1.6",
                    "changelog": "- Updated Midnight bosses",
                    "created_at": "2026-12-10T10:00:00Z",
                    "download_link": "https://addons.wago.io/dl/1"
                }
            }
        }"#;
        let detail: WagoAddonDetail = serde_json::from_str(detail_json).unwrap();
        let detail_remote = detail_to_remote(&detail, ReleaseChannel::Release);
        assert_eq!(detail_remote.screenshots.len(), 1);
        assert_eq!(detail_remote.screenshots[0].url, "https://media.wago.io/img1.png");
        assert_eq!(detail_remote.latest_files[0].display_name, "12.1.6");
        assert_eq!(
            format_wago_text(detail.description.as_deref().unwrap()).as_deref(),
            Some("Full boss mod suite.")
        );
    }

    #[test]
    fn appends_token_query_param_cleanly() {
        assert_eq!(
            append_token_query("https://addons.wago.io/dl/abc", "secret"),
            "https://addons.wago.io/dl/abc?token=secret"
        );
        assert_eq!(
            append_token_query("https://addons.wago.io/dl/abc?foo=1", "secret"),
            "https://addons.wago.io/dl/abc?foo=1&token=secret"
        );
        assert_eq!(
            append_token_query("https://addons.wago.io/dl/abc?token=existing", "secret"),
            "https://addons.wago.io/dl/abc?token=existing"
        );
    }
}
