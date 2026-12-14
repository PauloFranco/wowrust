//! World of Warcraft installation detector using Blizzard's `.build.info` manifest.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Result, WowError};

#[cfg(windows)]
pub const DEFAULT_WOW_BASE_PATH: &str = r"C:\Program Files (x86)\World of Warcraft";
#[cfg(not(windows))]
pub const DEFAULT_WOW_BASE_PATH: &str = "/mnt/c/Program Files (x86)/World of Warcraft";

#[cfg(windows)]
const FALLBACK_WOW_PATHS: &[&str] = &[
    r"C:\Program Files (x86)\World of Warcraft",
    r"C:\Program Files\World of Warcraft",
    r"D:\World of Warcraft",
    r"D:\Games\World of Warcraft",
    r"E:\World of Warcraft",
    r"E:\Games\World of Warcraft",
];

#[cfg(not(windows))]
const FALLBACK_WOW_PATHS: &[&str] = &["/mnt/c/Program Files (x86)/World of Warcraft"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductMapping {
    pub product_code: &'static str,
    pub dir_name: &'static str,
    pub display_name: &'static str,
    pub flavor: &'static str,
}

pub fn map_product_code(product_code: &str) -> Option<ProductMapping> {
    match product_code.trim() {
        "wow" => Some(ProductMapping {
            product_code: "wow",
            dir_name: "_retail_",
            display_name: "Retail",
            flavor: "retail",
        }),
        "wow_classic" => Some(ProductMapping {
            product_code: "wow_classic",
            dir_name: "_classic_",
            display_name: "Classic",
            flavor: "classic",
        }),
        "wow_classic_era" => Some(ProductMapping {
            product_code: "wow_classic_era",
            dir_name: "_classic_era_",
            display_name: "Classic Era",
            flavor: "classic_era",
        }),
        "wowf" => Some(ProductMapping {
            product_code: "wowf",
            dir_name: "_forever_",
            display_name: "Classic Forever",
            flavor: "forever",
        }),
        "wowxptr" => Some(ProductMapping {
            product_code: "wowxptr",
            dir_name: "_xptr_",
            display_name: "PTR (xptr)",
            flavor: "xptr",
        }),
        "wow_beta" => Some(ProductMapping {
            product_code: "wow_beta",
            dir_name: "_beta_",
            display_name: "Beta",
            flavor: "beta",
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildInfoEntry {
    pub branch: String,
    pub active: bool,
    pub version: String,
    pub product: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedInstallation {
    pub name: String,
    pub flavor: String,
    pub product_code: String,
    pub root_path: PathBuf,
    pub addons_path: PathBuf,
    pub game_version: Option<String>,
}

pub fn parse_build_info(content: &str) -> Result<Vec<BuildInfoEntry>> {
    let cleaned = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut lines = cleaned
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());

    let header_line = lines
        .next()
        .ok_or_else(|| WowError::Parse(".build.info is empty".to_string()))?;

    let mut branch_idx = None;
    let mut active_idx = None;
    let mut version_idx = None;
    let mut product_idx = None;

    for (idx, raw_col) in header_line.split('|').enumerate() {
        let col_name = raw_col.split('!').next().unwrap_or(raw_col).trim();
        if col_name.eq_ignore_ascii_case("Branch") {
            branch_idx = Some(idx);
        } else if col_name.eq_ignore_ascii_case("Active") {
            active_idx = Some(idx);
        } else if col_name.eq_ignore_ascii_case("Version") {
            version_idx = Some(idx);
        } else if col_name.eq_ignore_ascii_case("Product") {
            product_idx = Some(idx);
        }
    }

    let active_idx = active_idx
        .ok_or_else(|| WowError::Parse(".build.info missing Active column".to_string()))?;
    let product_idx = product_idx
        .ok_or_else(|| WowError::Parse(".build.info missing Product column".to_string()))?;

    let mut entries = Vec::new();
    for line in lines {
        let cols: Vec<&str> = line.split('|').collect();
        let active_val = cols.get(active_idx).copied().unwrap_or("").trim();
        let product_val = cols.get(product_idx).copied().unwrap_or("").trim();
        if product_val.is_empty() {
            continue;
        }
        let branch_val = branch_idx
            .and_then(|i| cols.get(i))
            .copied()
            .unwrap_or("")
            .trim()
            .to_string();
        let version_val = version_idx
            .and_then(|i| cols.get(i))
            .copied()
            .unwrap_or("")
            .trim()
            .to_string();

        entries.push(BuildInfoEntry {
            branch: branch_val,
            active: active_val == "1",
            version: version_val,
            product: product_val.to_string(),
        });
    }

    Ok(entries)
}

pub fn detect_installations(base_path: &Path) -> Result<Vec<DetectedInstallation>> {
    if !base_path.exists() {
        return Ok(Vec::new());
    }

    let build_info_path = base_path.join(".build.info");
    if !build_info_path.is_file() {
        return Ok(Vec::new());
    }

    let content = std::fs::read_to_string(&build_info_path)?;
    let entries = parse_build_info(&content)?;

    let mut seen_products = HashSet::new();
    let mut detected = Vec::new();

    for entry in entries {
        if !entry.active {
            continue;
        }
        let Some(mapping) = map_product_code(&entry.product) else {
            continue;
        };
        if !seen_products.insert(mapping.product_code) {
            continue;
        }

        let root_path = base_path.join(mapping.dir_name);
        let addons_path = root_path.join("Interface").join("AddOns");
        if !addons_path.is_dir() {
            continue;
        }

        detected.push(DetectedInstallation {
            name: mapping.display_name.to_string(),
            flavor: mapping.flavor.to_string(),
            product_code: mapping.product_code.to_string(),
            root_path,
            addons_path,
            game_version: if entry.version.is_empty() {
                None
            } else {
                Some(entry.version)
            },
        });
    }

    Ok(detected)
}

pub fn detect_default_installations() -> Result<Vec<DetectedInstallation>> {
    for candidate in FALLBACK_WOW_PATHS {
        let base = Path::new(candidate);
        if base.join(".build.info").is_file() {
            let found = detect_installations(base)?;
            if !found.is_empty() {
                return Ok(found);
            }
        }
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(prefix: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("wowrust_det_{prefix}_{}_{id}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn parses_real_build_info_fixture() {
        let sample = "\
Branch!STRING:0|Active!DEC:1|Build Key!HEX:16|CDN Key!HEX:16|Install Key!HEX:16|IM Size!DEC:4|CDN Path!STRING:0|CDN Hosts!STRING:0|CDN Servers!STRING:0|Tags!STRING:0|Armadillo!STRING:0|Last Activated!STRING:0|Version!STRING:0|KeyRing!HEX:16|Product!STRING:0
us|1|c48c90b0e794a715ab3cb605fd964645|7fb9853baf594337cef6b5ef7b101d91|cd7b84f233874caad33d0468b925ba52||tpr/wow|level3.blizzard.com||Windows x86_64|||12.1.7.71423|3ca57fe7319a297346440e4d2a03a0cd|wow
us|1|c92e92629e8cc3b3e5c28db0b6429cc4|7fb9853baf594337cef6b5ef7b101d91|||tpr/wow|level3.blizzard.com||Windows x86_64|||1.60.1.71346||wowf
us|1|e8feb9b91de3d2a56d82b1dc47362480|7fb9853baf594337cef6b5ef7b101d91|||tpr/wow|level3.blizzard.com||Windows x86_64|||12.2.0.71371||wowxptr
";
        let entries = parse_build_info(sample).expect("parse build info");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].product, "wow");
        assert_eq!(entries[0].version, "12.1.7.71423");
        assert_eq!(entries[1].product, "wowf");
        assert_eq!(entries[2].product, "wowxptr");
    }

    #[test]
    fn detects_active_installations_with_existing_addons_dirs() {
        let tmp = TestDir::new("detect");
        std::fs::create_dir_all(tmp.0.join("_retail_/Interface/AddOns")).unwrap();
        std::fs::create_dir_all(tmp.0.join("_forever_/Interface/AddOns")).unwrap();

        let build_info = "\
Branch!STRING:0|Active!DEC:1|Version!STRING:0|Product!STRING:0
us|1|12.1.7.71423|wow
us|1|1.60.1.71346|wowf
us|0|11.0.0.00000|wow_beta
us|1|12.2.0.71371|wowxptr
";
        std::fs::write(tmp.0.join(".build.info"), build_info).unwrap();

        let found = detect_installations(&tmp.0).expect("detect installations");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].flavor, "retail");
        assert_eq!(found[1].flavor, "forever");
    }
}
