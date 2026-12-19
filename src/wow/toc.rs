//! Parser for World of Warcraft `.toc` addon metadata files.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::Result;

pub const FLAVOR_TOC_SUFFIXES: &[&str] = &[
    "",
    "_Mainline",
    "-Mainline",
    "_Camelot",
    "-Camelot",
    "_Forever",
    "-Forever",
    "_Vanilla",
    "-Vanilla",
    "_Cata",
    "-Cata",
    "_Mists",
    "-Mists",
    "_Wrath",
    "-Wrath",
    "_TBC",
    "-TBC",
    "_BCC",
    "-BCC",
    "_Standard",
    "-Standard",
    "_Classic",
    "-Classic",
];

static RE_COLOR_HEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\|c[0-9a-f]{8}").expect("valid hex regex"));
static RE_COLOR_NAMED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\|cn[^:]+:").expect("valid named color regex"));
static RE_TEXTURE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\|T[^|]*\|t").expect("valid texture regex"));
static RE_ATLAS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\|A[^|]*\|a").expect("valid atlas regex"));
static RE_HYPERLINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\|H[^|]*\|h(.*?)\|h").expect("valid hyperlink regex"));

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TocMetadata {
    pub file_name: String,
    pub title: Option<String>,
    pub clean_title: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub notes: Option<String>,
    pub clean_notes: Option<String>,
    pub interface: Option<String>,
    pub interface_versions: Vec<String>,
    pub dependencies: Vec<String>,
    pub optional_deps: Vec<String>,
    pub curse_project_id: Option<String>,
    pub wago_id: Option<String>,
    pub wowi_id: Option<String>,
    pub github_repo: Option<String>,
    pub part_of: Option<String>,
    pub icon_texture: Option<String>,
    pub files: Vec<String>,
    pub headers: HashMap<String, String>,
}

pub fn strip_wow_escape_codes(input: &str) -> String {
    let s = RE_TEXTURE.replace_all(input, "");
    let s = RE_ATLAS.replace_all(&s, "");
    let s = RE_HYPERLINK.replace_all(&s, "$1");
    let s = RE_COLOR_NAMED.replace_all(&s, "");
    let s = RE_COLOR_HEX.replace_all(&s, "");
    let s = s.replace("|r", "").replace("|R", "");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn split_csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn find_toc_files(addon_dir: &Path) -> Result<Vec<PathBuf>> {
    if !addon_dir.is_dir() {
        return Ok(Vec::new());
    }

    let folder_name = addon_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();

    let mut disk_tocs: Vec<(String, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(addon_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.to_ascii_lowercase().ends_with(".toc")
        {
            disk_tocs.push((name.to_string(), path));
        }
    }

    if disk_tocs.is_empty() {
        return Ok(Vec::new());
    }

    let mut ordered = Vec::new();
    let mut seen = HashSet::new();

    for suffix in FLAVOR_TOC_SUFFIXES {
        let target = format!("{folder_name}{suffix}.toc");
        if let Some((_, path)) = disk_tocs
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&target))
            && seen.insert(path.clone())
        {
            ordered.push(path.clone());
        }
    }

    disk_tocs.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    for (_, path) in disk_tocs {
        if seen.insert(path.clone()) {
            ordered.push(path);
        }
    }

    Ok(ordered)
}

pub fn parse_toc_str(file_name: impl Into<String>, content: &str) -> TocMetadata {
    let mut meta = TocMetadata {
        file_name: file_name.into(),
        ..Default::default()
    };

    let cleaned = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut seen_files = HashSet::new();

    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(header_line) = line.strip_prefix("##") {
            let header_line = header_line.trim();
            if let Some((raw_key, raw_val)) = header_line.split_once(':') {
                let key = raw_key.trim();
                let val = raw_val.trim();
                if key.is_empty() || val.is_empty() {
                    continue;
                }
                meta.headers.insert(key.to_string(), val.to_string());

                match key.to_ascii_lowercase().as_str() {
                    "title" => {
                        meta.title = Some(val.to_string());
                        let clean = strip_wow_escape_codes(val);
                        if !clean.is_empty() {
                            meta.clean_title = Some(clean);
                        }
                    }
                    "version" => {
                        meta.version = Some(val.to_string());
                    }
                    "author" => {
                        meta.author = Some(val.to_string());
                    }
                    "notes" => {
                        meta.notes = Some(val.to_string());
                        let clean = strip_wow_escape_codes(val);
                        if !clean.is_empty() {
                            meta.clean_notes = Some(clean);
                        }
                    }
                    "interface" => {
                        meta.interface = Some(val.to_string());
                        meta.interface_versions = split_csv(val);
                    }
                    "dependencies" | "dependency" | "requireddeps" | "requireddep" | "dep" => {
                        for dep in split_csv(val) {
                            if !meta.dependencies.contains(&dep) {
                                meta.dependencies.push(dep);
                            }
                        }
                    }
                    "optionaldeps" => {
                        for dep in split_csv(val) {
                            if !meta.optional_deps.contains(&dep) {
                                meta.optional_deps.push(dep);
                            }
                        }
                    }
                    "x-curse-project-id" => {
                        meta.curse_project_id = Some(val.to_string());
                    }
                    "x-wago-id" => {
                        meta.wago_id = Some(val.to_string());
                    }
                    "x-wowi-id" => {
                        meta.wowi_id = Some(val.to_string());
                    }
                    "x-github" => {
                        if let Some(repo) = extract_github_repo(val) {
                            meta.github_repo = Some(repo);
                        }
                    }
                    "x-website" => {
                        if meta.github_repo.is_none()
                            && let Some(repo) = extract_github_repo_from_url(val)
                        {
                            meta.github_repo = Some(repo);
                        }
                    }
                    "x-part-of" => {
                        meta.part_of = Some(val.to_string());
                    }
                    "icontexture" => {
                        meta.icon_texture = Some(val.replace('\\', "/"));
                    }
                    _ => {}
                }
            }
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        // Preserve `[AllowLoadGameType ...]` directives so conditional lines do not
        // match `.lua`/`.xml`, matching CurseForge's fingerprinter identically.
        let normalized = line.replace('\\', "/");
        if normalized.is_empty() {
            continue;
        }

        let lower = normalized.to_ascii_lowercase();
        if (lower.ends_with(".lua") || lower.ends_with(".xml"))
            && seen_files.insert(normalized.clone())
        {
            meta.files.push(normalized);
        }
    }

    meta
}

pub fn parse_toc_file(path: &Path) -> Result<TocMetadata> {
    let bytes = std::fs::read(path)?;
    let content = String::from_utf8_lossy(&bytes);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    Ok(parse_toc_str(file_name, &content))
}

pub fn parse_addon_tocs(addon_dir: &Path) -> Result<Vec<TocMetadata>> {
    let toc_paths = find_toc_files(addon_dir)?;
    let mut parsed = Vec::with_capacity(toc_paths.len());
    for path in toc_paths {
        parsed.push(parse_toc_file(&path)?);
    }
    Ok(parsed)
}

fn is_valid_github_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn extract_github_repo_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let idx = lower.find("github.com/")?;
    let after = &trimmed[idx + "github.com/".len()..];
    extract_github_owner_repo(after)
}

pub fn extract_github_repo(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.to_ascii_lowercase().contains("github.com/") {
        extract_github_repo_from_url(trimmed)
    } else {
        extract_github_owner_repo(trimmed)
    }
}

fn extract_github_owner_repo(after: &str) -> Option<String> {
    let clean = after
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_matches('/');
    let mut parts = clean.split('/');
    let owner = parts.next()?.trim();
    let raw_repo = parts.next()?.trim();
    let repo = raw_repo.strip_suffix(".git").unwrap_or(raw_repo);

    if !is_valid_github_segment(owner) || !is_valid_github_segment(repo) {
        return None;
    }

    let owner_lower = owner.to_ascii_lowercase();
    if matches!(
        owner_lower.as_str(),
        "sponsors" | "orgs" | "topics" | "settings" | "features" | "about"
    ) {
        return None;
    }

    Some(format!("{owner}/{repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bom_headers_escape_codes_and_files() {
        let toc_content = "\u{feff}\
## Interface: 120107\r\n\
## Title: |cFF00FF00My|r Addon |TInterface\\Icons\\INV_Misc_Gear_01:16|t\r\n\
## Version: 1.2.3\r\n\
## X-Curse-Project-ID: 123456\r\n\
## X-WoWI-ID: 26888\r\n\
## X-Website: https://github.com/fitzforge/polestar\r\n\
Libs\\Manifest.xml\r\n\
retail.lua [AllowLoadGameType standard]\r\n\
core.lua\r\n";

        let meta = parse_toc_str("MyAddon.toc", toc_content);
        assert_eq!(meta.clean_title.as_deref(), Some("My Addon"));
        assert_eq!(meta.curse_project_id.as_deref(), Some("123456"));
        assert_eq!(meta.wowi_id.as_deref(), Some("26888"));
        assert_eq!(meta.github_repo.as_deref(), Some("fitzforge/polestar"));
        assert_eq!(meta.files, vec!["Libs/Manifest.xml", "core.lua"]);
    }

    #[test]
    fn parses_required_deps_headers() {
        let toc_content = "\
## Interface: 120000\n\
## Dependencies: Ace3, LibStub\n\
## RequiredDeps: Details\n\
## RequiredDep: WeakAuras\n\
## OptionalDeps: BugSack\n\
core.lua\n";
        let meta = parse_toc_str("Pack.toc", toc_content);
        assert_eq!(
            meta.dependencies,
            vec!["Ace3", "LibStub", "Details", "WeakAuras"]
        );
        assert_eq!(meta.optional_deps, vec!["BugSack"]);
    }
}
