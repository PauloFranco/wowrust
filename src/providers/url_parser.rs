//! Unified parser for addon URLs across GitHub, WoWInterface, CurseForge, and TukUI/ElvUI.

use std::sync::LazyLock;

use regex::Regex;

use crate::providers::ProviderKind;

static RE_WOWI_INFO_OR_DL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)/downloads/(?:info|download)(\d+)(?:-[^/?#]*)?(?:\.html)?")
        .expect("wowi info/dl regex")
});
static RE_WOWI_FILEINFO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[?&]id=(\d+)").expect("wowi fileinfo id regex"));
static RE_CF_ADDON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)/wow/addons/([a-z0-9][a-z0-9_-]*)(?:/|$)").expect("cf addon regex")
});
static RE_TUKUI_QUERY_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[?&](?:id|ui)=([^&#]+)").expect("tukui query regex"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAddonUrl {
    pub provider: ProviderKind,
    pub identifier: String,
    pub display_label: String,
    pub canonical_url: String,
}

/// Parses a user-supplied addon URL into its provider and normalized identifier.
///
/// Supported formats:
/// - **GitHub:** `https://github.com/owner/repo`, `/releases/...`, `.git`, `github.com/owner/repo`
/// - **WoWInterface:** `.../downloads/info12345-Name.html`, `.../downloads/download12345-...`, `.../downloads/fileinfo.php?id=12345`
/// - **CurseForge:** `https://www.curseforge.com/wow/addons/<slug>`, `/files/...`, `legacy.curseforge.com/wow/addons/<slug>`
/// - **TukUI / ElvUI:** `https://tukui.org/elvui`, `https://tukui.org/tukui`, `https://www.tukui.org/addons.php?id=...`, `.../addon/<slug>`
pub fn parse_addon_url(input: &str) -> Result<ParsedAddonUrl, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(
            "Enter an addon URL from GitHub, WoWInterface, CurseForge, or TukUI.".to_string(),
        );
    }

    if trimmed.contains(char::is_whitespace) {
        return Err("Addon URL cannot contain spaces.".to_string());
    }

    let without_scheme = if let Some(rest) = strip_http_scheme(trimmed) {
        rest
    } else if trimmed.contains("://") {
        return Err(
            "Unsupported URL scheme. Use https:// URLs from GitHub, WoWInterface, CurseForge, or TukUI."
                .to_string(),
        );
    } else {
        trimmed
    };

    let (raw_host, raw_rest) = match without_scheme.find(['/', '?', '#']) {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, ""),
    };
    let host = raw_host.trim().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);

    if host.is_empty() || !host.contains('.') {
        return Err(
            "Enter a valid addon URL (GitHub, WoWInterface, CurseForge, or TukUI).".to_string(),
        );
    }

    match host {
        "github.com" => parse_github_url(raw_rest),
        "wowinterface.com" => parse_wowinterface_url(raw_rest),
        "curseforge.com" | "legacy.curseforge.com" => parse_curseforge_url(raw_rest),
        "tukui.org" => parse_tukui_url(raw_rest),
        _ => Err(format!(
            "Unsupported host '{host}'. Supported: GitHub, WoWInterface, CurseForge, and TukUI/ElvUI."
        )),
    }
}

fn strip_http_scheme(s: &str) -> Option<&str> {
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("https://") {
        Some(&s[8..])
    } else if lower.starts_with("http://") {
        Some(&s[7..])
    } else {
        None
    }
}

fn is_valid_github_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn parse_github_url(rest: &str) -> Result<ParsedAddonUrl, String> {
    let path = rest
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/');
    let mut parts = path.split('/');
    let owner = parts.next().map(str::trim).unwrap_or("");
    let raw_repo = parts.next().map(str::trim).unwrap_or("");
    let repo = raw_repo.strip_suffix(".git").unwrap_or(raw_repo);

    if owner.is_empty() || repo.is_empty() {
        return Err(
            "GitHub URL must include owner and repository (e.g. https://github.com/owner/repo)."
                .to_string(),
        );
    }

    let owner_lower = owner.to_ascii_lowercase();
    if matches!(
        owner_lower.as_str(),
        "sponsors" | "orgs" | "topics" | "settings" | "features" | "about" | "explore" | "login"
    ) {
        return Err(format!(
            "'{owner}/{repo}' is not a valid GitHub addon repository URL."
        ));
    }

    if !is_valid_github_segment(owner) || !is_valid_github_segment(repo) {
        return Err("GitHub URL contains invalid owner or repository characters.".to_string());
    }

    let identifier = format!("{owner}/{repo}");
    Ok(ParsedAddonUrl {
        provider: ProviderKind::GitHub,
        display_label: format!("GitHub: {identifier}"),
        canonical_url: format!("https://github.com/{identifier}"),
        identifier,
    })
}

fn parse_wowinterface_url(rest: &str) -> Result<ParsedAddonUrl, String> {
    let clean_no_frag = rest.split('#').next().unwrap_or("");

    if let Some(caps) = RE_WOWI_INFO_OR_DL.captures(clean_no_frag)
        && let Some(m) = caps.get(1)
    {
        let id = m.as_str().to_string();
        return Ok(ParsedAddonUrl {
            provider: ProviderKind::WoWInterface,
            display_label: format!("WoWInterface: #{id}"),
            canonical_url: format!("https://www.wowinterface.com/downloads/info{id}.html"),
            identifier: id,
        });
    }

    let path_lower = clean_no_frag
        .split('?')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if (path_lower.contains("fileinfo.php") || path_lower.contains("download.php"))
        && let Some(caps) = RE_WOWI_FILEINFO.captures(clean_no_frag)
        && let Some(m) = caps.get(1)
    {
        let id = m.as_str().to_string();
        return Ok(ParsedAddonUrl {
            provider: ProviderKind::WoWInterface,
            display_label: format!("WoWInterface: #{id}"),
            canonical_url: format!("https://www.wowinterface.com/downloads/info{id}.html"),
            identifier: id,
        });
    }

    Err(
        "WoWInterface URL must point to an addon page (e.g. https://www.wowinterface.com/downloads/info12345-AddonName.html)."
            .to_string(),
    )
}

fn parse_curseforge_url(rest: &str) -> Result<ParsedAddonUrl, String> {
    let path = rest.split(['?', '#']).next().unwrap_or("");
    if let Some(caps) = RE_CF_ADDON.captures(path)
        && let Some(m) = caps.get(1)
    {
        let slug = m.as_str().to_ascii_lowercase();
        if matches!(slug.as_str(), "search" | "browse" | "categories") {
            return Err("CurseForge URL must point to a specific addon slug.".to_string());
        }
        return Ok(ParsedAddonUrl {
            provider: ProviderKind::CurseForge,
            display_label: format!("CurseForge: {slug}"),
            canonical_url: format!("https://www.curseforge.com/wow/addons/{slug}"),
            identifier: slug,
        });
    }

    Err("CurseForge URL must match https://www.curseforge.com/wow/addons/<slug>.".to_string())
}

fn normalize_tukui_identifier(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (id, label) = match lower.as_str() {
        "-2" | "elvui" => ("elvui".to_string(), "ElvUI".to_string()),
        "-1" | "tukui" => ("tukui".to_string(), "TukUI".to_string()),
        other => {
            if !other
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return None;
            }
            (other.to_string(), other.to_string())
        }
    };
    Some((id, label))
}

fn parse_tukui_url(rest: &str) -> Result<ParsedAddonUrl, String> {
    let clean_no_frag = rest.split('#').next().unwrap_or("");
    let (raw_path, has_query) = match clean_no_frag.split_once('?') {
        Some((p, _)) => (p, true),
        None => (clean_no_frag, false),
    };
    let path = raw_path.trim_matches('/');
    let path_lower = path.to_ascii_lowercase();

    if has_query
        && (path_lower == "addons.php" || path_lower == "download.php" || path_lower.is_empty())
        && let Some(caps) = RE_TUKUI_QUERY_ID.captures(clean_no_frag)
        && let Some(m) = caps.get(1)
        && let Some((id, label)) = normalize_tukui_identifier(m.as_str())
    {
        return Ok(ParsedAddonUrl {
            provider: ProviderKind::TukUi,
            display_label: format!("TukUI: {label}"),
            canonical_url: format!("https://tukui.org/{id}"),
            identifier: id,
        });
    }

    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match segments.as_slice() {
        [first] => {
            let first_lower = first.to_ascii_lowercase();
            if matches!(
                first_lower.as_str(),
                "addons.php"
                    | "download.php"
                    | "about.php"
                    | "community"
                    | "forum"
                    | "forums"
                    | "support"
                    | "login"
                    | "register"
            ) {
                return Err(
                    "TukUI URL must point to a specific addon (e.g. https://tukui.org/elvui or https://www.tukui.org/addons.php?id=123)."
                        .to_string(),
                );
            }
            if let Some((id, label)) = normalize_tukui_identifier(first) {
                return Ok(ParsedAddonUrl {
                    provider: ProviderKind::TukUi,
                    display_label: format!("TukUI: {label}"),
                    canonical_url: format!("https://tukui.org/{id}"),
                    identifier: id,
                });
            }
        }
        [prefix, slug, ..]
            if prefix.eq_ignore_ascii_case("addon") || prefix.eq_ignore_ascii_case("addons") =>
        {
            if let Some((id, label)) = normalize_tukui_identifier(slug) {
                return Ok(ParsedAddonUrl {
                    provider: ProviderKind::TukUi,
                    display_label: format!("TukUI: {label}"),
                    canonical_url: format!("https://tukui.org/{id}"),
                    identifier: id,
                });
            }
        }
        _ => {}
    }

    Err(
        "TukUI URL must point to ElvUI, TukUI, or a specific addon (e.g. https://tukui.org/elvui or https://www.tukui.org/addons.php?id=123)."
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_url_variants() {
        let std = parse_addon_url("https://github.com/owner/MyAddon").unwrap();
        assert_eq!(std.provider, ProviderKind::GitHub);
        assert_eq!(std.identifier, "owner/MyAddon");
        assert_eq!(std.display_label, "GitHub: owner/MyAddon");
        assert_eq!(std.canonical_url, "https://github.com/owner/MyAddon");

        let rel = parse_addon_url("https://github.com/owner/MyAddon/releases/tag/v1.2.3").unwrap();
        assert_eq!(rel.provider, ProviderKind::GitHub);
        assert_eq!(rel.identifier, "owner/MyAddon");

        let git = parse_addon_url("https://github.com/funkydude/BugSack.git").unwrap();
        assert_eq!(git.provider, ProviderKind::GitHub);
        assert_eq!(git.identifier, "funkydude/BugSack");

        let bare = parse_addon_url("github.com/owner/repo/").unwrap();
        assert_eq!(bare.provider, ProviderKind::GitHub);
        assert_eq!(bare.identifier, "owner/repo");

        let www = parse_addon_url("http://www.github.com/fitzforge/polestar?tab=readme").unwrap();
        assert_eq!(www.provider, ProviderKind::GitHub);
        assert_eq!(www.identifier, "fitzforge/polestar");
    }

    #[test]
    fn parses_wowinterface_url_variants() {
        let info =
            parse_addon_url("https://www.wowinterface.com/downloads/info12345-AddonName.html")
                .unwrap();
        assert_eq!(info.provider, ProviderKind::WoWInterface);
        assert_eq!(info.identifier, "12345");
        assert_eq!(info.display_label, "WoWInterface: #12345");

        let dl =
            parse_addon_url("https://www.wowinterface.com/downloads/download12345-AddonName.html")
                .unwrap();
        assert_eq!(dl.provider, ProviderKind::WoWInterface);
        assert_eq!(dl.identifier, "12345");

        let php = parse_addon_url("https://www.wowinterface.com/downloads/fileinfo.php?id=12345")
            .unwrap();
        assert_eq!(php.provider, ProviderKind::WoWInterface);
        assert_eq!(php.identifier, "12345");

        let extra_q =
            parse_addon_url("http://wowinterface.com/downloads/fileinfo.php?so=1&id=98765#info")
                .unwrap();
        assert_eq!(extra_q.provider, ProviderKind::WoWInterface);
        assert_eq!(extra_q.identifier, "98765");
    }

    #[test]
    fn parses_curseforge_url_variants() {
        let base =
            parse_addon_url("https://www.curseforge.com/wow/addons/deadly-boss-mods").unwrap();
        assert_eq!(base.provider, ProviderKind::CurseForge);
        assert_eq!(base.identifier, "deadly-boss-mods");
        assert_eq!(base.display_label, "CurseForge: deadly-boss-mods");

        let files =
            parse_addon_url("https://www.curseforge.com/wow/addons/BigWigs/files/5551234").unwrap();
        assert_eq!(files.provider, ProviderKind::CurseForge);
        assert_eq!(files.identifier, "bigwigs");

        let legacy = parse_addon_url("https://legacy.curseforge.com/wow/addons/bugsack/").unwrap();
        assert_eq!(legacy.provider, ProviderKind::CurseForge);
        assert_eq!(legacy.identifier, "bugsack");
    }

    #[test]
    fn parses_tukui_and_elvui_url_variants() {
        let elvui = parse_addon_url("https://tukui.org/elvui").unwrap();
        assert_eq!(elvui.provider, ProviderKind::TukUi);
        assert_eq!(elvui.identifier, "elvui");
        assert_eq!(elvui.display_label, "TukUI: ElvUI");

        let tukui = parse_addon_url("https://www.tukui.org/tukui/").unwrap();
        assert_eq!(tukui.provider, ProviderKind::TukUi);
        assert_eq!(tukui.identifier, "tukui");
        assert_eq!(tukui.display_label, "TukUI: TukUI");

        let addon_id = parse_addon_url("https://www.tukui.org/addons.php?id=42").unwrap();
        assert_eq!(addon_id.provider, ProviderKind::TukUi);
        assert_eq!(addon_id.identifier, "42");

        let elvui_neg = parse_addon_url("https://www.tukui.org/addons.php?id=-2").unwrap();
        assert_eq!(elvui_neg.provider, ProviderKind::TukUi);
        assert_eq!(elvui_neg.identifier, "elvui");

        let dl_ui = parse_addon_url("https://www.tukui.org/download.php?ui=elvui").unwrap();
        assert_eq!(dl_ui.provider, ProviderKind::TukUi);
        assert_eq!(dl_ui.identifier, "elvui");
    }

    #[test]
    fn rejects_invalid_and_unsupported_urls() {
        assert!(parse_addon_url("").is_err());
        assert!(parse_addon_url("   ").is_err());
        assert!(parse_addon_url("not a url").is_err());
        assert!(parse_addon_url("not-a-url").is_err());
        assert!(parse_addon_url("ftp://github.com/owner/repo").is_err());
        assert!(parse_addon_url("https://example.com/wow/addons/foo").is_err());
        assert!(parse_addon_url("https://github.com/onlyowner").is_err());
        assert!(parse_addon_url("https://github.com/sponsors/somebody").is_err());
        assert!(parse_addon_url("https://www.wowinterface.com/downloads/").is_err());
        assert!(parse_addon_url("https://www.wowinterface.com/downloads/fileinfo.php").is_err());
        assert!(parse_addon_url("https://www.curseforge.com/minecraft/mc-mods/jei").is_err());
        assert!(parse_addon_url("https://www.curseforge.com/wow/addons/").is_err());
        assert!(parse_addon_url("https://www.tukui.org/addons.php").is_err());
        assert!(parse_addon_url("https://www.tukui.org/forum").is_err());
        assert!(parse_addon_url("owner/repo").is_err());
    }
}
