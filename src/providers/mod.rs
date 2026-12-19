//! Addon provider DTOs and errors.

pub mod curseforge;
pub mod github;
pub mod tukui;
pub mod url_parser;
pub mod wago;
pub mod wowinterface;

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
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
    TukUi,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CurseForge => "curseforge",
            Self::Wago => "wago",
            Self::WoWInterface => "wowinterface",
            Self::GitHub => "github",
            Self::TukUi => "tukui",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CurseForge => "CurseForge",
            Self::Wago => "Wago",
            Self::WoWInterface => "WoWInterface",
            Self::GitHub => "GitHub",
            Self::TukUi => "TukUI",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::CurseForge => "Curse",
            Self::Wago => "Wago",
            Self::WoWInterface => "WoWI",
            Self::GitHub => "GitHub",
            Self::TukUi => "TukUI",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "wago" | "wago_addons" => Self::Wago,
            "wowinterface" | "wowi" => Self::WoWInterface,
            "github" | "gh" => Self::GitHub,
            "tukui" | "elvui" | "tukui.org" => Self::TukUi,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RemoteDependency {
    pub external_id: String,
    pub name: Option<String>,
}

impl RemoteDependency {
    pub fn curseforge_mod(mod_id: i64) -> Self {
        Self {
            external_id: mod_id.to_string(),
            name: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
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
    #[serde(default)]
    pub required_dependencies: Vec<RemoteDependency>,
}

impl RemoteFile {
    pub fn required_curseforge_mod_ids(&self) -> Vec<i64> {
        self.required_dependencies
            .iter()
            .filter_map(|dep| dep.external_id.trim().parse::<i64>().ok())
            .filter(|id| *id > 0)
            .collect()
    }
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
    #[error("{message}")]
    RateLimited {
        provider: String,
        retry_after_secs: Option<u64>,
        message: String,
    },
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

pub const SHORT_RATE_LIMIT_RETRY_SECS: u64 = 5;
pub const MAX_RATE_LIMIT_RETRIES: u32 = 2;

pub fn format_wait_duration(secs: u64) -> String {
    if secs == 0 {
        "less than a second".to_string()
    } else if secs == 1 {
        "1 second".to_string()
    } else if secs < 60 {
        format!("{secs} seconds")
    } else if secs < 3600 {
        let mins = secs.div_ceil(60);
        if mins == 1 {
            "1 minute".to_string()
        } else {
            format!("{mins} minutes")
        }
    } else {
        let hours = secs.div_ceil(3600);
        if hours == 1 {
            "1 hour".to_string()
        } else {
            format!("{hours} hours")
        }
    }
}

pub fn format_rate_limit_message(provider: ProviderKind, retry_after_secs: Option<u64>) -> String {
    match retry_after_secs {
        Some(secs) if secs > 0 => format!(
            "{} API rate limit exceeded. Retry after {}.",
            provider.label(),
            format_wait_duration(secs)
        ),
        _ => format!(
            "{} API rate limit exceeded. Try again later.",
            provider.label()
        ),
    }
}

pub fn parse_retry_after(value: &str, now: DateTime<Utc>) -> Option<u64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(secs);
    }
    DateTime::parse_from_rfc2822(trimmed).ok().map(|dt| {
        let delta = dt.with_timezone(&Utc).signed_duration_since(now);
        delta.num_seconds().max(0) as u64
    })
}

pub fn github_retry_after_from_reset(
    remaining: Option<&str>,
    reset: Option<&str>,
    now_unix: i64,
) -> Option<u64> {
    let remaining = remaining.map(str::trim).filter(|s| !s.is_empty())?;
    if remaining != "0" {
        return None;
    }
    let reset: i64 = reset.map(str::trim)?.parse().ok()?;
    Some(reset.saturating_sub(now_unix).max(0) as u64)
}

pub fn detect_rate_limit(
    provider: ProviderKind,
    status: u16,
    retry_after_header: Option<&str>,
    github_remaining: Option<&str>,
    github_reset: Option<&str>,
    now: DateTime<Utc>,
) -> Option<ProviderError> {
    let retry_after = retry_after_header.and_then(|v| parse_retry_after(v, now));
    let github_wait = if provider == ProviderKind::GitHub {
        github_retry_after_from_reset(github_remaining, github_reset, now.timestamp())
    } else {
        None
    };
    let wait = retry_after.or(github_wait);
    let github_exhausted = provider == ProviderKind::GitHub
        && github_remaining.map(str::trim).is_some_and(|v| v == "0");

    match status {
        429 => Some(ProviderError::rate_limited(provider, wait)),
        403 if github_exhausted => Some(ProviderError::rate_limited(provider, wait)),
        _ => None,
    }
}

pub fn should_retry_rate_limit(retry_after_secs: Option<u64>, attempts: u32) -> bool {
    attempts < MAX_RATE_LIMIT_RETRIES
        && retry_after_secs.is_some_and(|secs| secs <= SHORT_RATE_LIMIT_RETRY_SECS)
}

impl ProviderError {
    pub fn rate_limited(provider: ProviderKind, retry_after_secs: Option<u64>) -> Self {
        Self::RateLimited {
            provider: provider.as_str().to_string(),
            retry_after_secs,
            message: format_rate_limit_message(provider, retry_after_secs),
        }
    }

    pub fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited { .. })
    }

    pub fn rate_limit_retry_after_secs(&self) -> Option<u64> {
        match self {
            Self::RateLimited {
                retry_after_secs, ..
            } => *retry_after_secs,
            _ => None,
        }
    }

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

fn header_str<'a>(headers: &'a reqwest::header::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

pub(crate) async fn check_http_response(
    response: reqwest::Response,
    provider: ProviderKind,
) -> Result<reqwest::Response, ProviderError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }

    let code = status.as_u16();
    let headers = response.headers();
    let retry_after = header_str(headers, "retry-after").map(ToOwned::to_owned);
    let github_remaining = header_str(headers, "x-ratelimit-remaining").map(ToOwned::to_owned);
    let github_reset = header_str(headers, "x-ratelimit-reset").map(ToOwned::to_owned);

    if let Some(err) = detect_rate_limit(
        provider,
        code,
        retry_after.as_deref(),
        github_remaining.as_deref(),
        github_reset.as_deref(),
        Utc::now(),
    ) {
        let _ = response.text().await;
        return Err(err);
    }

    let body = response.text().await.unwrap_or_default();
    match code {
        401 | 403 => Err(ProviderError::Unauthorized),
        404 => Err(ProviderError::NotFound(
            "Provider resource not found".to_owned(),
        )),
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

pub(crate) async fn send_checked(
    provider: ProviderKind,
    context: impl Into<String>,
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, ProviderError> {
    let context = context.into();
    let mut attempts = 0u32;
    loop {
        let cloned = request.try_clone().ok_or_else(|| ProviderError::Network {
            context: context.clone(),
            message: "request body cannot be retried".to_string(),
        })?;
        let response = cloned
            .send()
            .await
            .map_err(|e| ProviderError::from_reqwest(&context, e))?;
        match check_http_response(response, provider).await {
            Ok(ok) => return Ok(ok),
            Err(err)
                if err.is_rate_limited()
                    && should_retry_rate_limit(err.rate_limit_retry_after_secs(), attempts) =>
            {
                let wait = err.rate_limit_retry_after_secs().unwrap_or(1).max(1);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                attempts = attempts.saturating_add(1);
            }
            Err(err) => return Err(err),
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
    provider: ProviderKind,
    mut on_progress: F,
) -> Result<(), ProviderError>
where
    F: FnMut(u64, Option<u64>),
{
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let normalized_url = url.trim().replace(' ', "%20");
    let mut attempts = 0u32;
    loop {
        match download_file_once(
            http,
            &normalized_url,
            dest_path,
            timeout,
            auth_header,
            provider,
            &mut on_progress,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(ProviderError::Network { .. }) if attempts == 0 => {
                tokio::time::sleep(Duration::from_millis(500)).await;
                attempts = attempts.saturating_add(1);
            }
            Err(err)
                if err.is_rate_limited()
                    && should_retry_rate_limit(err.rate_limit_retry_after_secs(), attempts) =>
            {
                let wait = err.rate_limit_retry_after_secs().unwrap_or(1).max(1);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                attempts = attempts.saturating_add(1);
            }
            Err(err) => return Err(err),
        }
    }
}

async fn download_file_once<F>(
    http: &reqwest::Client,
    url: &str,
    dest_path: &Path,
    timeout: Duration,
    auth_header: Option<(&str, &str)>,
    provider: ProviderKind,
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
        let mut response = send_checked(provider, "downloading addon archive", req).await?;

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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_retry_after_delta_seconds() {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(parse_retry_after("5", now), Some(5));
        assert_eq!(parse_retry_after("120", now), Some(120));
        assert_eq!(parse_retry_after("0", now), Some(0));
    }

    #[test]
    fn parses_retry_after_http_date() {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(
            parse_retry_after("Thu, 01 Jan 2026 00:00:30 GMT", now),
            Some(30)
        );
        assert_eq!(
            parse_retry_after("Wed, 31 Dec 2025 23:59:59 GMT", now),
            Some(0)
        );
    }

    #[test]
    fn ignores_missing_and_malformed_retry_after() {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(parse_retry_after("", now), None);
        assert_eq!(parse_retry_after("   ", now), None);
        assert_eq!(parse_retry_after("not-a-date", now), None);
        assert_eq!(parse_retry_after("-3", now), None);
    }

    #[test]
    fn formats_rate_limit_errors_with_wait_duration() {
        let short = ProviderError::rate_limited(ProviderKind::TukUi, Some(8));
        assert!(short.to_string().contains("TukUI"));
        assert!(short.to_string().contains("8 seconds"));
        assert!(short.is_rate_limited());

        let minutes = format_rate_limit_message(ProviderKind::GitHub, Some(90));
        assert!(minutes.contains("GitHub"));
        assert!(minutes.contains("2 minutes"));

        let missing = format_rate_limit_message(ProviderKind::CurseForge, None);
        assert!(missing.contains("Try again later"));
    }

    #[test]
    fn detects_http_429_and_github_remaining_zero() {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let limited =
            detect_rate_limit(ProviderKind::WoWInterface, 429, Some("4"), None, None, now)
                .expect("429 should be rate limited");
        assert!(limited.is_rate_limited());
        assert_eq!(limited.rate_limit_retry_after_secs(), Some(4));

        let github = detect_rate_limit(
            ProviderKind::GitHub,
            403,
            None,
            Some("0"),
            Some(&(now.timestamp() + 12).to_string()),
            now,
        )
        .expect("GitHub remaining=0 on 403 should be rate limited");
        assert_eq!(github.rate_limit_retry_after_secs(), Some(12));

        assert!(
            detect_rate_limit(ProviderKind::GitHub, 403, None, Some("10"), None, now).is_none()
        );
        assert!(detect_rate_limit(ProviderKind::Wago, 403, None, Some("0"), None, now).is_none());
    }

    #[test]
    fn retries_only_short_rate_limits() {
        assert!(should_retry_rate_limit(Some(5), 0));
        assert!(should_retry_rate_limit(Some(1), 1));
        assert!(!should_retry_rate_limit(Some(5), 2));
        assert!(!should_retry_rate_limit(Some(6), 0));
        assert!(!should_retry_rate_limit(None, 0));
    }

    #[test]
    fn tukui_provider_kind_round_trips() {
        assert_eq!(ProviderKind::from_str_lossy("tukui"), ProviderKind::TukUi);
        assert_eq!(ProviderKind::from_str_lossy("ElvUI"), ProviderKind::TukUi);
        assert_eq!(ProviderKind::TukUi.as_str(), "tukui");
        assert_eq!(ProviderKind::TukUi.label(), "TukUI");
        assert_eq!(ProviderKind::TukUi.short_label(), "TukUI");
    }
}
