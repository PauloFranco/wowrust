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

const KNOWN_FLAVOR_DIRS: &[(&str, &str, &str, &str)] = &[
    ("_retail_", "retail", "Retail", "wow"),
    ("_classic_", "classic", "Classic", "wow_classic"),
    (
        "_classic_era_",
        "classic_era",
        "Classic Era",
        "wow_classic_era",
    ),
    ("_forever_", "forever", "Classic Forever", "wowf"),
    ("_ptr_", "xptr", "PTR", "wowxptr"),
    ("_xptr_", "xptr", "PTR (xptr)", "wowxptr"),
    ("_beta_", "beta", "Beta", "wow_beta"),
];

fn map_flavor_dir_name(dir_name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    KNOWN_FLAVOR_DIRS
        .iter()
        .find(|(d, _, _, _)| dir_name.eq_ignore_ascii_case(d))
        .map(|(_, flavor, display, code)| (*flavor, *display, *code))
}

/// Strips Windows extended-length verbatim prefixes (`\\?\` / `\\?\UNC\`) for display & comparison.
pub fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Produces a stable comparison key for deduplicating WoW installation paths,
/// resolving symlinks/junctions when possible and normalizing separators/case on Windows.
pub fn normalize_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path)
        .map(strip_verbatim_prefix)
        .unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy();
    #[cfg(windows)]
    {
        s.replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.trim_end_matches('/').to_string()
    }
}

fn find_child_dir_ci(parent: &Path, target_name: &str) -> Option<PathBuf> {
    let direct = parent.join(target_name);
    if direct.is_dir() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(parent).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir()
            && entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            return Some(p);
        }
    }
    None
}

fn build_direct_installation(root_path: PathBuf, addons_path: PathBuf) -> DetectedInstallation {
    let folder_name = root_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Custom WoW")
        .trim();

    let (flavor, name, product_code) = if let Some((f, d, code)) = map_flavor_dir_name(folder_name)
    {
        (f.to_string(), d.to_string(), code.to_string())
    } else {
        let display = if folder_name.is_empty() {
            "Custom WoW".to_string()
        } else {
            folder_name.to_string()
        };
        ("custom".to_string(), display, "custom".to_string())
    };

    DetectedInstallation {
        name,
        flavor,
        product_code,
        root_path: strip_verbatim_prefix(root_path),
        addons_path: strip_verbatim_prefix(addons_path),
        game_version: None,
    }
}

fn is_direct_addons_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !name.eq_ignore_ascii_case("AddOns") {
        return false;
    }
    path.parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .is_some_and(|p| p.eq_ignore_ascii_case("Interface"))
}

fn detect_known_flavor_subdirs(base_path: &Path) -> Vec<DetectedInstallation> {
    let mut found = Vec::new();
    for (dir_name, flavor, display_name, product_code) in KNOWN_FLAVOR_DIRS {
        if let Some(root_path) = find_child_dir_ci(base_path, dir_name)
            && let Some(interface_dir) = find_child_dir_ci(&root_path, "Interface")
            && let Some(addons_path) = find_child_dir_ci(&interface_dir, "AddOns")
        {
            found.push(DetectedInstallation {
                name: (*display_name).to_string(),
                flavor: (*flavor).to_string(),
                product_code: (*product_code).to_string(),
                root_path: strip_verbatim_prefix(root_path),
                addons_path: strip_verbatim_prefix(addons_path),
                game_version: None,
            });
        }
    }
    found
}

/// Validates and resolves a user-supplied custom WoW folder path.
///
/// Supports:
/// - A WoW root folder containing `.build.info` (discovers all active flavors)
/// - A WoW root folder containing known flavor subdirectories (`_retail_`, `_classic_`, etc.)
/// - A direct flavor or custom/private client folder containing `Interface\AddOns`
/// - A direct `Interface\AddOns` folder
/// - Custom drives, portable installs, symlinks, and Windows junctions
pub fn resolve_custom_path(raw_path: &Path) -> Result<Vec<DetectedInstallation>> {
    let raw_str = raw_path.to_string_lossy();
    let trimmed = raw_str.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err(WowError::InvalidPath(
            "Please enter or browse to a World of Warcraft folder path.".to_string(),
        ));
    }

    let cleaned = PathBuf::from(trimmed);
    if !cleaned.exists() {
        return Err(WowError::InvalidPath(format!(
            "Folder does not exist: {}",
            cleaned.display()
        )));
    }
    if !cleaned.is_dir() {
        return Err(WowError::InvalidPath(format!(
            "Path is not a folder: {}",
            cleaned.display()
        )));
    }

    // 1. WoW root directory containing .build.info
    if cleaned.join(".build.info").is_file() {
        let from_build_info = detect_installations(&cleaned)?;
        if !from_build_info.is_empty() {
            return Ok(from_build_info);
        }
        let from_subdirs = detect_known_flavor_subdirs(&cleaned);
        if !from_subdirs.is_empty() {
            return Ok(from_subdirs);
        }
        return Err(WowError::InvalidPath(format!(
            "Found .build.info at '{}' but no active WoW client with an Interface\\AddOns folder inside it.",
            cleaned.display()
        )));
    }

    // 2. Direct Interface\AddOns directory
    if is_direct_addons_dir(&cleaned) {
        let root_path = cleaned
            .parent()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_else(|| cleaned.clone());
        return Ok(vec![build_direct_installation(root_path, cleaned)]);
    }

    // 3. Direct flavor directory or custom/private client containing Interface\AddOns
    if let Some(interface_dir) = find_child_dir_ci(&cleaned, "Interface")
        && let Some(addons_dir) = find_child_dir_ci(&interface_dir, "AddOns")
    {
        return Ok(vec![build_direct_installation(cleaned, addons_dir)]);
    }

    // 4. Root folder without .build.info that contains known flavor folders
    let from_subdirs = detect_known_flavor_subdirs(&cleaned);
    if !from_subdirs.is_empty() {
        return Ok(from_subdirs);
    }

    Err(WowError::InvalidPath(format!(
        "No World of Warcraft installation or Interface\\AddOns folder found at '{}'. Choose a WoW root folder, a flavor folder (such as _retail_ or _classic_), or an Interface\\AddOns folder.",
        cleaned.display()
    )))
}

/// Merges auto-detected installations with custom-resolved installations,
/// deduplicating by normalized `addons_path`. Auto-detected entries take precedence
/// (marked `is_custom = false`).
pub fn merge_and_deduplicate_installations(
    auto_detected: Vec<DetectedInstallation>,
    custom_detected: Vec<(DetectedInstallation, String)>,
) -> Vec<(DetectedInstallation, bool, Option<String>)> {
    let mut seen = HashSet::new();
    let mut merged = Vec::new();

    for inst in auto_detected {
        let key = normalize_path_key(&inst.addons_path);
        if seen.insert(key) {
            merged.push((inst, false, None));
        }
    }

    for (inst, source_path) in custom_detected {
        let key = normalize_path_key(&inst.addons_path);
        if seen.insert(key) {
            merged.push((inst, true, Some(source_path)));
        }
    }

    merged
}

/// Opens a native Windows folder picker dialog without flashing a console window.
/// Returns `Ok(None)` if the user cancels.
#[cfg(windows)]
pub fn pick_folder_dialog(title: &str) -> std::result::Result<Option<PathBuf>, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let escaped_title = title.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = '{escaped_title}'; \
         $d.ShowNewFolderButton = $false; \
         $top = New-Object System.Windows.Forms.Form; \
         $top.TopMost = $true; \
         if ($d.ShowDialog($top) -eq [System.Windows.Forms.DialogResult]::OK) {{ \
             [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
             Write-Output $d.SelectedPath \
         }} \
         $top.Dispose(); \
         $d.Dispose();"
    );

    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not launch Windows folder picker: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Folder picker failed: {}", stderr.trim()));
    }

    let selected = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(PathBuf::from);
    Ok(selected)
}

#[cfg(not(windows))]
pub fn pick_folder_dialog(_title: &str) -> std::result::Result<Option<PathBuf>, String> {
    Err("Native Windows folder picker is only available on Windows.".to_string())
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

    #[test]
    fn resolves_custom_wow_root_with_build_info() {
        let tmp = TestDir::new("custom_root");
        std::fs::create_dir_all(tmp.0.join("_retail_/Interface/AddOns")).unwrap();
        std::fs::create_dir_all(tmp.0.join("_classic_era_/Interface/AddOns")).unwrap();
        std::fs::write(
            tmp.0.join(".build.info"),
            "Branch!STRING:0|Active!DEC:1|Version!STRING:0|Product!STRING:0\nus|1|12.1.7|wow\nus|1|1.15.6|wow_classic_era\n",
        )
        .unwrap();

        let found = resolve_custom_path(&tmp.0).expect("resolve custom root");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].flavor, "retail");
        assert_eq!(found[1].flavor, "classic_era");
    }

    #[test]
    fn resolves_direct_flavor_and_private_client_folders() {
        let tmp = TestDir::new("custom_flavor");
        let retail_dir = tmp.0.join("_retail_");
        std::fs::create_dir_all(retail_dir.join("Interface/AddOns")).unwrap();
        let found = resolve_custom_path(&retail_dir).expect("resolve direct flavor");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].flavor, "retail");
        assert_eq!(found[0].name, "Retail");

        let private_dir = tmp.0.join("MyPrivateClient");
        std::fs::create_dir_all(private_dir.join("Interface/AddOns")).unwrap();
        let private_found = resolve_custom_path(&private_dir).expect("resolve private client");
        assert_eq!(private_found.len(), 1);
        assert_eq!(private_found[0].flavor, "custom");
        assert_eq!(private_found[0].name, "MyPrivateClient");
    }

    #[test]
    fn resolves_direct_addons_folder() {
        let tmp = TestDir::new("custom_addons");
        let addons = tmp.0.join("_ptr_/Interface/AddOns");
        std::fs::create_dir_all(&addons).unwrap();

        let found = resolve_custom_path(&addons).expect("resolve direct AddOns");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].flavor, "xptr");
        assert_eq!(found[0].name, "PTR");
        assert_eq!(
            normalize_path_key(&found[0].addons_path),
            normalize_path_key(&addons)
        );
    }

    #[test]
    fn rejects_missing_and_invalid_custom_paths() {
        let tmp = TestDir::new("custom_invalid");
        let missing = tmp.0.join("does_not_exist");
        let err_missing = resolve_custom_path(&missing).unwrap_err();
        assert!(matches!(err_missing, WowError::InvalidPath(_)));
        assert!(err_missing.to_string().contains("does not exist"));

        let file_path = tmp.0.join("not_a_dir.txt");
        std::fs::write(&file_path, "hi").unwrap();
        let err_file = resolve_custom_path(&file_path).unwrap_err();
        assert!(matches!(err_file, WowError::InvalidPath(_)));
        assert!(err_file.to_string().contains("not a folder"));

        let empty_dir = tmp.0.join("empty");
        std::fs::create_dir_all(&empty_dir).unwrap();
        let err_empty = resolve_custom_path(&empty_dir).unwrap_err();
        assert!(matches!(err_empty, WowError::InvalidPath(_)));
        assert!(err_empty.to_string().contains("Interface\\AddOns"));

        let err_blank = resolve_custom_path(Path::new("   ")).unwrap_err();
        assert!(matches!(err_blank, WowError::InvalidPath(_)));
    }

    #[test]
    fn deduplicates_custom_installations_against_auto_detected() {
        let tmp = TestDir::new("dedup");
        let retail_addons = tmp.0.join("_retail_/Interface/AddOns");
        let custom_addons = tmp.0.join("Private/Interface/AddOns");
        std::fs::create_dir_all(&retail_addons).unwrap();
        std::fs::create_dir_all(&custom_addons).unwrap();

        let auto = vec![DetectedInstallation {
            name: "Retail".to_string(),
            flavor: "retail".to_string(),
            product_code: "wow".to_string(),
            root_path: tmp.0.join("_retail_"),
            addons_path: retail_addons.clone(),
            game_version: Some("12.1.7".to_string()),
        }];
        let custom = vec![
            (
                DetectedInstallation {
                    name: "Retail Duplicate".to_string(),
                    flavor: "retail".to_string(),
                    product_code: "wow".to_string(),
                    root_path: tmp.0.join("_retail_"),
                    addons_path: retail_addons,
                    game_version: None,
                },
                tmp.0.join("_retail_").to_string_lossy().into_owned(),
            ),
            (
                DetectedInstallation {
                    name: "Private".to_string(),
                    flavor: "custom".to_string(),
                    product_code: "custom".to_string(),
                    root_path: tmp.0.join("Private"),
                    addons_path: custom_addons,
                    game_version: None,
                },
                tmp.0.join("Private").to_string_lossy().into_owned(),
            ),
        ];

        let merged = merge_and_deduplicate_installations(auto, custom);
        assert_eq!(merged.len(), 2);
        assert!(!merged[0].1); // auto-detected wins
        assert_eq!(merged[0].0.name, "Retail");
        assert!(merged[1].1); // unique custom entry kept
        assert_eq!(merged[1].0.name, "Private");
    }
}
