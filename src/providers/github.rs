//! GitHub Releases API client for installing and updating WoW addons directly from repositories.

use std::path::Path;
use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;

use crate::providers::{
    ProviderError, ProviderKind, ReleaseChannel, RemoteAddon, RemoteFile, deserialize_null_default,
    download_file_with_progress, parse_json_response, send_checked,
};
use crate::wow::toc;

pub const GITHUB_API_BASE_URL: &str = "https://api.github.com";
const API_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
pub struct GitHubClient {
    base_url: String,
    token: Option<String>,
    http: Client,
}

impl GitHubClient {
    pub fn new(token: Option<String>) -> Result<Self, ProviderError> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .user_agent(concat!("WowRust/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|err| ProviderError::from_reqwest("initializing GitHub HTTP client", err))?;
        let cleaned_token = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        Ok(Self {
            base_url: GITHUB_API_BASE_URL.to_owned(),
            token: cleaned_token,
            http,
        })
    }

    pub fn parse_repo_slug(input: &str) -> Option<String> {
        toc::extract_github_repo(input)
    }

    fn apply_headers(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req = req.header("Accept", "application/vnd.github+json");
        if let Some(ref token) = self.token {
            req = req.bearer_auth(token);
        }
        req
    }

    pub async fn get_addon_with_detail(
        &self,
        repo_input: &str,
        flavor: &str,
        channel: ReleaseChannel,
    ) -> Result<(RemoteAddon, Option<String>, Option<String>), ProviderError> {
        let slug = Self::parse_repo_slug(repo_input).ok_or_else(|| {
            ProviderError::InvalidInput(format!("invalid GitHub repository: {repo_input}"))
        })?;

        let releases_url = format!(
            "{}/repos/{slug}/releases?per_page=8",
            self.base_url.trim_end_matches('/')
        );
        let repo_url = format!("{}/repos/{slug}", self.base_url.trim_end_matches('/'));

        let rel_req = self.apply_headers(self.http.get(&releases_url).timeout(API_REQUEST_TIMEOUT));
        let repo_req = self.apply_headers(self.http.get(&repo_url).timeout(API_REQUEST_TIMEOUT));

        let rel_fut = send_checked(
            ProviderKind::GitHub,
            format!("GET /repos/{slug}/releases"),
            rel_req,
        );
        let repo_fut = repo_req.send();
        let (rel_res, repo_res) = tokio::join!(rel_fut, repo_fut);

        let rel_resp = rel_res?;
        let releases: Vec<GhRelease> =
            parse_json_response(rel_resp, &format!("GET /repos/{slug}/releases")).await?;

        let repo_meta: Option<GhRepo> = if let Ok(r) = repo_res
            && r.status().is_success()
        {
            parse_json_response(r, &format!("GET /repos/{slug}"))
                .await
                .ok()
        } else {
            None
        };

        let non_draft: Vec<&GhRelease> = releases.iter().filter(|r| !r.draft).collect();
        let chosen_release = match channel {
            ReleaseChannel::Release => non_draft
                .iter()
                .copied()
                .find(|r| !r.prerelease && select_github_zip_asset(&r.assets, flavor).is_some())
                .or_else(|| {
                    non_draft
                        .iter()
                        .copied()
                        .find(|r| select_github_zip_asset(&r.assets, flavor).is_some())
                }),
            ReleaseChannel::Beta | ReleaseChannel::Alpha => non_draft
                .iter()
                .copied()
                .find(|r| select_github_zip_asset(&r.assets, flavor).is_some()),
        }
        .ok_or_else(|| {
            ProviderError::NotFound(format!(
                "No downloadable .zip release asset found for {slug}"
            ))
        })?;

        let asset = select_github_zip_asset(&chosen_release.assets, flavor).ok_or_else(|| {
            ProviderError::NotFound(format!(
                "No .zip asset in release {}",
                chosen_release.tag_name
            ))
        })?;

        let (owner_fallback, name_fallback) = slug.split_once('/').unwrap_or(("", &slug));
        let name = repo_meta
            .as_ref()
            .map(|r| r.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| name_fallback.to_string());
        let author = repo_meta
            .as_ref()
            .and_then(|r| r.owner.as_ref())
            .map(|o| o.login.clone())
            .filter(|a| !a.trim().is_empty())
            .or_else(|| Some(owner_fallback.to_string()));
        let thumbnail_url = repo_meta
            .as_ref()
            .and_then(|r| r.owner.as_ref())
            .and_then(|o| o.avatar_url.clone());
        let website_url = repo_meta
            .as_ref()
            .and_then(|r| r.html_url.clone())
            .or_else(|| Some(format!("https://github.com/{slug}")));
        let summary = repo_meta.as_ref().and_then(|r| r.description.clone());
        let stars = repo_meta.as_ref().and_then(|r| r.stargazers_count);

        let version_label = if chosen_release.tag_name.trim().is_empty() {
            asset.name.clone()
        } else {
            chosen_release.tag_name.clone()
        };

        let remote_file = RemoteFile {
            id: asset.id,
            addon_id: chosen_release.id,
            display_name: version_label,
            file_name: asset.name.clone(),
            release_channel: if chosen_release.prerelease {
                ReleaseChannel::Beta
            } else {
                ReleaseChannel::Release
            },
            file_date: chosen_release.published_at.clone(),
            file_length: asset.size,
            download_url: Some(asset.browser_download_url.clone()),
            game_versions: Vec::new(),
            game_version_type_ids: Vec::new(),
            modules: Vec::new(),
            is_available: true,
            required_dependencies: Vec::new(),
        };

        let changelog = chosen_release
            .body
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let remote = RemoteAddon {
            provider: "github".to_string(),
            external_id: slug.clone(),
            name,
            slug: Some(slug),
            summary: summary.clone(),
            author,
            website_url: website_url.clone(),
            source_url: website_url,
            thumbnail_url,
            screenshots: Vec::new(),
            download_count: stars,
            allow_distribution: true,
            latest_files: vec![remote_file],
            categories: Vec::new(),
        };

        Ok((remote, summary, changelog))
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
        let auth = self
            .token
            .as_deref()
            .map(|t| ("Authorization", t))
            .map(|(k, t)| (k, format!("Bearer {t}")));
        let auth_ref = auth.as_ref().map(|(k, v)| (*k, v.as_str()));
        download_file_with_progress(
            &self.http,
            url,
            dest_path,
            DOWNLOAD_TIMEOUT,
            auth_ref,
            ProviderKind::GitHub,
            on_progress,
        )
        .await
    }
}

pub fn select_github_zip_asset<'a>(assets: &'a [GhAsset], flavor: &str) -> Option<&'a GhAsset> {
    assets
        .iter()
        .filter(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".zip") && !a.browser_download_url.trim().is_empty()
        })
        .max_by_key(|a| {
            let lower = a.name.to_ascii_lowercase();
            let mut score: i32 = 0;

            if lower.contains("nolib")
                || lower.contains("_recorder")
                || lower.contains("-recorder")
                || lower.contains("source")
            {
                score -= 100;
            }

            match flavor {
                "forever" => {
                    if lower.contains("forever") {
                        score += 40;
                    } else if lower.contains("retail")
                        || lower.contains("wrath")
                        || lower.contains("cata")
                        || lower.contains("mists")
                    {
                        score -= 30;
                    }
                }
                "classic_era" => {
                    if lower.contains("classic")
                        || lower.contains("vanilla")
                        || lower.contains("era")
                    {
                        score += 40;
                    } else if lower.contains("retail")
                        || lower.contains("wrath")
                        || lower.contains("cata")
                        || lower.contains("mists")
                    {
                        score -= 30;
                    }
                }
                "classic" => {
                    if lower.contains("mists")
                        || lower.contains("cata")
                        || lower.contains("classic")
                    {
                        score += 40;
                    }
                }
                _ => {
                    if lower.contains("retail") || lower.contains("mainline") {
                        score += 40;
                    } else if lower.contains("forever")
                        || lower.contains("vanilla")
                        || lower.contains("classic")
                        || lower.contains("tbc")
                        || lower.contains("bcc")
                    {
                        score -= 20;
                    }
                }
            }

            (score, -(a.name.len() as i32))
        })
}

#[derive(Debug, Clone, Deserialize)]
struct GhRepo {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    stargazers_count: Option<u64>,
    #[serde(default)]
    owner: Option<GhOwner>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhOwner {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    login: String,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhRelease {
    #[serde(default)]
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GhAsset {
    #[serde(default)]
    pub id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub name: String,
    #[serde(default)]
    pub size: Option<i64>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub browser_download_url: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_urls_and_slugs() {
        assert_eq!(
            GitHubClient::parse_repo_slug("https://github.com/fitzforge/polestar"),
            Some("fitzforge/polestar".to_string())
        );
        assert_eq!(
            GitHubClient::parse_repo_slug("https://github.com/funkydude/BugSack.git"),
            Some("funkydude/BugSack".to_string())
        );
        assert_eq!(
            GitHubClient::parse_repo_slug("Polestar-Guides/polestar"),
            Some("Polestar-Guides/polestar".to_string())
        );
        assert!(
            GitHubClient::parse_repo_slug("https://www.curseforge.com/wow/addons/foo").is_none()
        );
    }

    #[test]
    fn picks_main_addon_zip_asset_over_recorder_and_nolib() {
        let assets = vec![
            GhAsset {
                id: 1,
                name: "Polestar_Recorder-0.4.5.2.zip".to_string(),
                size: Some(100),
                browser_download_url: "https://github.com/a/b/recorder.zip".to_string(),
            },
            GhAsset {
                id: 2,
                name: "Polestar-0.4.5.2-nolib.zip".to_string(),
                size: Some(200),
                browser_download_url: "https://github.com/a/b/nolib.zip".to_string(),
            },
            GhAsset {
                id: 3,
                name: "Polestar-0.4.5.2.zip".to_string(),
                size: Some(300),
                browser_download_url: "https://github.com/a/b/main.zip".to_string(),
            },
        ];
        let picked = select_github_zip_asset(&assets, "forever").unwrap();
        assert_eq!(picked.id, 3);
    }
}
