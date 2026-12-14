//! Addon provider DTOs and errors.

pub mod curseforge;
pub mod github;
pub mod wago;
pub mod wowinterface;

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    #[default]
    CurseForge,
    Wago,
    WoWInterface,
    GitHub,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CurseForge => "curseforge",
            Self::Wago => "wago",
            Self::WoWInterface => "wowinterface",
            Self::GitHub => "github",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CurseForge => "CurseForge",
            Self::Wago => "Wago",
            Self::WoWInterface => "WoWInterface",
            Self::GitHub => "GitHub",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::CurseForge => "Curse",
            Self::Wago => "Wago",
            Self::WoWInterface => "WoWI",
            Self::GitHub => "GitHub",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "wago" | "wago_addons" => Self::Wago,
            "wowinterface" | "wowi" => Self::WoWInterface,
            "github" | "gh" => Self::GitHub,
            _ => Self::CurseForge,
        }
    }
}

pub(crate) fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseChannel {
    #[default]
    Release,
    Beta,
    Alpha,
}

impl ReleaseChannel {
    pub const ALL: [ReleaseChannel; 3] = [
        ReleaseChannel::Release,
        ReleaseChannel::Beta,
        ReleaseChannel::Alpha,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Beta => "beta",
            Self::Alpha => "alpha",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Release => "Release",
            Self::Beta => "Beta",
            Self::Alpha => "Alpha",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "beta" => Self::Beta,
            "alpha" => Self::Alpha,
            _ => Self::Release,
        }
    }

    pub fn from_curseforge_release_type(release_type: i32) -> Self {
        match release_type {
            2 => Self::Beta,
            3 => Self::Alpha,
            _ => Self::Release,
        }
    }

    pub fn allows(self, file_channel: Self) -> bool {
        match self {
            Self::Release => matches!(file_channel, Self::Release),
            Self::Beta => matches!(file_channel, Self::Release | Self::Beta),
            Self::Alpha => true,
        }
    }
}

impl std::fmt::Display for ReleaseChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameVersionType {
    pub id: i64,
    pub game_id: i64,
    pub name: String,
    pub slug: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFileModule {
    pub name: String,
    pub fingerprint: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    pub id: i64,
    pub addon_id: i64,
    pub display_name: String,
    pub file_name: String,
    pub release_channel: ReleaseChannel,
    pub file_date: Option<String>,
    pub file_length: Option<i64>,
    pub download_url: Option<String>,
    pub game_versions: Vec<String>,
    pub game_version_type_ids: Vec<i64>,
    pub modules: Vec<RemoteFileModule>,
    pub is_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonScreenshot {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub thumbnail_url: Option<String>,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteAddon {
    pub provider: String,
    pub external_id: String,
    pub name: String,
    pub slug: Option<String>,
    pub summary: Option<String>,
    pub author: Option<String>,
    pub website_url: Option<String>,
    pub source_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub screenshots: Vec<AddonScreenshot>,
    pub download_count: Option<u64>,
    pub allow_distribution: bool,
    pub latest_files: Vec<RemoteFile>,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FingerprintMatch {
    pub external_id: String,
    pub file: RemoteFile,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FingerprintLookupResult {
    pub exact_matches: Vec<FingerprintMatch>,
    pub partial_matches: Vec<FingerprintMatch>,
    pub installed_fingerprints: Vec<u32>,
    pub unmatched_fingerprints: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub search_filter: Option<String>,
    pub game_version_type_id: Option<i64>,
    pub sort_field: Option<i32>,
    pub sort_order: Option<String>,
    pub page_size: Option<usize>,
    pub index: Option<usize>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("CurseForge API key is missing. Add it in Settings.")]
    MissingApiKey,
    #[error("Wago Access Key is missing. Add it in Settings.")]
    MissingWagoKey,
    #[error("Provider API key or authentication was rejected (HTTP 401/403).")]
    Unauthorized,
    #[error("Provider API rate limit exceeded (retry after {retry_after_secs:?}s).")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("Resource not found: {0}")]
    NotFound(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Provider API returned HTTP {status}: {message}")]
    HttpStatus { status: u16, message: String },
    #[error("Network error ({context}): {message}")]
    Network { context: String, message: String },
    #[error("Invalid provider response ({context}): {message}")]
    Parse { context: String, message: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl ProviderError {
    pub fn from_reqwest(context: impl Into<String>, err: reqwest::Error) -> Self {
        let mut parts = vec![err.to_string()];
        let mut cur: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(&err);
        while let Some(source) = cur {
            let msg = source.to_string();
            if !msg.is_empty() && parts.last().is_none_or(|prev| prev != &msg) {
                parts.push(msg);
            }
            cur = source.source();
        }
        Self::Network {
            context: context.into(),
            message: parts.join(": "),
        }
    }
}

pub(crate) async fn check_http_response(
    response: reqwest::Response,
) -> Result<reqwest::Response, ProviderError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }

    let code = status.as_u16();
    let retry_after_secs = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let body = response.text().await.unwrap_or_default();

    match code {
        401 | 403 => Err(ProviderError::Unauthorized),
        404 => Err(ProviderError::NotFound(
            "Provider resource not found".to_owned(),
        )),
        429 => Err(ProviderError::RateLimited { retry_after_secs }),
        _ => {
            let snippet: String = body.chars().take(200).collect();
            Err(ProviderError::HttpStatus {
                status: code,
                message: if snippet.is_empty() {
                    format!("HTTP {code}")
                } else {
                    snippet
                },
            })
        }
    }
}

pub(crate) async fn parse_json_response<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
    context: &str,
) -> Result<T, ProviderError> {
    let text = response
        .text()
        .await
        .map_err(|e| ProviderError::from_reqwest(format!("{context} body"), e))?;
    serde_json::from_str(&text).map_err(|err| ProviderError::Parse {
        context: context.to_owned(),
        message: err.to_string(),
    })
}

pub async fn download_file_with_progress<F>(
    http: &reqwest::Client,
    url: &str,
    dest_path: &Path,
    timeout: Duration,
    auth_header: Option<(&str, &str)>,
    mut on_progress: F,
) -> Result<(), ProviderError>
where
    F: FnMut(u64, Option<u64>),
{
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let normalized_url = url.trim().replace(' ', "%20");
    match download_file_once(
        http,
        &normalized_url,
        dest_path,
        timeout,
        auth_header,
        &mut on_progress,
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(ProviderError::Network { .. }) => {
            tokio::time::sleep(Duration::from_millis(500)).await;
            download_file_once(
                http,
                &normalized_url,
                dest_path,
                timeout,
                auth_header,
                &mut on_progress,
            )
            .await
        }
        Err(err) => Err(err),
    }
}

async fn download_file_once<F>(
    http: &reqwest::Client,
    url: &str,
    dest_path: &Path,
    timeout: Duration,
    auth_header: Option<(&str, &str)>,
    on_progress: &mut F,
) -> Result<(), ProviderError>
where
    F: FnMut(u64, Option<u64>),
{
    let part_path = PathBuf::from(format!("{}.part", dest_path.display()));
    let _ = std::fs::remove_file(&part_path);

    let result = async {
        let mut req = http.get(url).timeout(timeout);
        if let Some((name, val)) = auth_header {
            req = req.header(name, val);
        }
        let response = req
            .send()
            .await
            .map_err(|e| ProviderError::from_reqwest("downloading addon archive", e))?;
        let mut response = check_http_response(response).await?;

        let total = response.content_length();
        on_progress(0, total);
        let mut downloaded = 0u64;
        let mut last_emit = Instant::now();

        let file = std::fs::File::create(&part_path)?;
        let mut writer = BufWriter::new(file);
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| ProviderError::from_reqwest("streaming addon archive body", e))?
        {
            writer.write_all(&chunk)?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if last_emit.elapsed() >= Duration::from_millis(60)
                || total.is_some_and(|t| downloaded >= t)
            {
                on_progress(downloaded, total);
                last_emit = Instant::now();
            }
        }
        on_progress(downloaded, total.or(Some(downloaded)));
        writer.flush()?;
        drop(writer);

        if dest_path.exists() {
            let _ = std::fs::remove_file(dest_path);
        }
        std::fs::rename(&part_path, dest_path)?;
        Ok(())
    }
    .await;

    if result.is_err() {
        let _ = std::fs::remove_file(&part_path);
    }
    result
}
