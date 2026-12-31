//! CurseForge WoW addon folder fingerprinting (MurmurHash2 + TOC/XML traversal)
//! and concurrent AddOns directory scanner with stat-signature caching.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::UNIX_EPOCH;

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use walkdir::WalkDir;

use super::toc::{self, TocMetadata};
use super::{Result, WowError};

const MURMUR_SEED: u32 = 1;
const MURMUR_M: u32 = 0x5bd1_e995;
const MURMUR_R: u32 = 24;
const SCAN_CONCURRENCY_LIMIT: usize = 8;

static RE_XML_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("valid xml comment regex"));
static RE_XML_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<(?:Include|Script)\b([^>]*)/?>").expect("valid xml include/script regex")
});
static RE_XML_FILE_ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\bfile\s*=\s*(?:"([^"]*)"|'([^']*)')"#)
        .expect("valid xml file attribute regex")
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedFolderSig {
    pub stat_sig: String,
    pub fingerprint: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedFolder {
    pub folder_name: String,
    pub path: PathBuf,
    pub stat_sig: String,
    pub fingerprint: Option<u32>,
    pub toc: Option<TocMetadata>,
    pub cache_hit: bool,
}

#[inline]
fn is_curse_whitespace(byte: u8) -> bool {
    matches!(byte, 9 | 10 | 13 | 32)
}

pub fn compute_normalized_hash(bytes: &[u8]) -> u32 {
    let normalized_len = bytes.iter().filter(|&&b| !is_curse_whitespace(b)).count() as u32;
    let mut h: u32 = MURMUR_SEED ^ normalized_len;

    let mut chunk = [0u8; 4];
    let mut chunk_len = 0usize;

    for &b in bytes {
        if is_curse_whitespace(b) {
            continue;
        }
        chunk[chunk_len] = b;
        chunk_len += 1;

        if chunk_len == 4 {
            let mut k = u32::from_le_bytes(chunk);
            k = k.wrapping_mul(MURMUR_M);
            k ^= k >> MURMUR_R;
            k = k.wrapping_mul(MURMUR_M);

            h = h.wrapping_mul(MURMUR_M);
            h ^= k;
            chunk_len = 0;
        }
    }

    match chunk_len {
        3 => {
            h ^= (chunk[2] as u32) << 16;
            h ^= (chunk[1] as u32) << 8;
            h ^= chunk[0] as u32;
            h = h.wrapping_mul(MURMUR_M);
        }
        2 => {
            h ^= (chunk[1] as u32) << 8;
            h ^= chunk[0] as u32;
            h = h.wrapping_mul(MURMUR_M);
        }
        1 => {
            h ^= chunk[0] as u32;
            h = h.wrapping_mul(MURMUR_M);
        }
        _ => {}
    }

    h ^= h >> 13;
    h = h.wrapping_mul(MURMUR_M);
    h ^= h >> 15;
    h
}

pub fn compute_composite_fingerprint(file_hashes: &[u32]) -> Option<u32> {
    if file_hashes.is_empty() {
        return None;
    }

    let mut sorted = file_hashes.to_vec();
    sorted.sort_unstable();

    let mut concatenated = String::with_capacity(sorted.len() * 10);
    for hash in sorted {
        let _ = write!(concatenated, "{hash}");
    }

    Some(compute_normalized_hash(concatenated.as_bytes()))
}

pub fn extract_xml_references(xml_content: &str) -> Vec<String> {
    let without_comments = RE_XML_COMMENT.replace_all(xml_content, "");
    let mut refs = Vec::new();

    for cap in RE_XML_TAG.captures_iter(&without_comments) {
        let Some(attrs) = cap.get(1).map(|m| m.as_str()) else {
            continue;
        };
        if let Some(attr_cap) = RE_XML_FILE_ATTR.captures(attrs) {
            let raw_path = attr_cap
                .get(1)
                .or_else(|| attr_cap.get(2))
                .map(|m| m.as_str())
                .unwrap_or("");
            let normalized = raw_path.trim().replace('\\', "/");
            if !normalized.is_empty() {
                refs.push(normalized);
            }
        }
    }

    refs
}

fn resolve_case_insensitive(base_dir: &Path, canon_root: &Path, rel_path: &str) -> Option<PathBuf> {
    let normalized = rel_path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return None;
    }

    let mut current = base_dir.to_path_buf();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return None;
        }

        let direct = current.join(segment);
        if direct.exists() {
            current = direct;
        } else {
            let mut found = None;
            if let Ok(entries) = std::fs::read_dir(&current) {
                for entry in entries.flatten() {
                    if let Some(name) = entry.file_name().to_str()
                        && name.eq_ignore_ascii_case(segment)
                    {
                        found = Some(entry.path());
                        break;
                    }
                }
            }
            current = found?;
        }
    }

    if !current.is_file() {
        return None;
    }

    let canon = std::fs::canonicalize(&current).ok()?;
    if !canon.starts_with(canon_root) {
        return None;
    }
    Some(canon)
}

fn is_hashable_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("toc")
                || ext.eq_ignore_ascii_case("lua")
                || ext.eq_ignore_ascii_case("xml")
        })
}

pub fn fingerprint_folder(folder_path: &Path) -> Result<Option<u32>> {
    if !folder_path.is_dir() {
        return Err(WowError::NotFound(format!(
            "Addon folder does not exist: {}",
            folder_path.display()
        )));
    }

    let canon_root = std::fs::canonicalize(folder_path)?;
    let toc_files = toc::find_toc_files(&canon_root)?;

    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut hashes: Vec<u32> = Vec::new();
    let mut queue: VecDeque<PathBuf> = VecDeque::new();
    let mut resolved_ref_count = 0usize;

    for toc_path in &toc_files {
        let Ok(canon_toc) = std::fs::canonicalize(toc_path) else {
            continue;
        };
        if !visited.insert(canon_toc.clone()) {
            continue;
        }

        let bytes = std::fs::read(&canon_toc)?;
        hashes.push(compute_normalized_hash(&bytes));

        let content = String::from_utf8_lossy(&bytes);
        let file_name = canon_toc
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let parsed = toc::parse_toc_str(file_name, &content);
        let toc_dir = canon_toc.parent().unwrap_or(&canon_root);

        for rel in parsed.files {
            if let Some(target) = resolve_case_insensitive(toc_dir, &canon_root, &rel) {
                resolved_ref_count += 1;
                queue.push_back(target);
            }
        }
    }

    if let Some(bindings) = resolve_case_insensitive(&canon_root, &canon_root, "Bindings.xml") {
        resolved_ref_count += 1;
        queue.push_back(bindings);
    }

    while let Some(file_path) = queue.pop_front() {
        if !visited.insert(file_path.clone()) {
            continue;
        }

        let bytes = match std::fs::read(&file_path) {
            Ok(b) => b,
            Err(_) => continue,
        };
        hashes.push(compute_normalized_hash(&bytes));

        if file_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"))
        {
            let xml_text = String::from_utf8_lossy(&bytes);
            let xml_dir = file_path.parent().unwrap_or(&canon_root);
            for rel in extract_xml_references(&xml_text) {
                if let Some(target) = resolve_case_insensitive(xml_dir, &canon_root, &rel) {
                    resolved_ref_count += 1;
                    queue.push_back(target);
                }
            }
        }
    }

    if toc_files.is_empty() || resolved_ref_count == 0 {
        visited.clear();
        hashes.clear();

        let mut fallback_files = Vec::new();
        for entry in WalkDir::new(&canon_root)
            .into_iter()
            .filter_map(std::result::Result::ok)
        {
            if entry.file_type().is_file() && is_hashable_extension(entry.path()) {
                fallback_files.push(entry.into_path());
            }
        }
        fallback_files.sort();

        for file_path in fallback_files {
            let Ok(canon) = std::fs::canonicalize(&file_path) else {
                continue;
            };
            if visited.insert(canon.clone()) {
                let bytes = std::fs::read(&canon)?;
                hashes.push(compute_normalized_hash(&bytes));
            }
        }
    }

    Ok(compute_composite_fingerprint(&hashes))
}

pub fn compute_folder_stat_sig(folder_path: &Path) -> Result<String> {
    if !folder_path.is_dir() {
        return Err(WowError::NotFound(format!(
            "Folder does not exist: {}",
            folder_path.display()
        )));
    }

    let mut max_mtime_nanos: u128 = 0;
    let mut file_count: u64 = 0;
    let mut total_bytes: u64 = 0;

    for entry in WalkDir::new(folder_path)
        .into_iter()
        .filter_map(std::result::Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            file_count += 1;
            total_bytes = total_bytes.saturating_add(meta.len());
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            if mtime > max_mtime_nanos {
                max_mtime_nanos = mtime;
            }
        }
    }

    Ok(format!("v2:{max_mtime_nanos}:{file_count}:{total_bytes}"))
}

pub async fn scan_addons_dir(
    addons_path: &Path,
    cached_sigs: &HashMap<String, CachedFolderSig>,
) -> Result<Vec<ScannedFolder>> {
    if !addons_path.is_dir() {
        return Err(WowError::NotFound(format!(
            "AddOns directory does not exist: {}",
            addons_path.display()
        )));
    }

    let mut folders = Vec::new();
    for entry in std::fs::read_dir(addons_path)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(folder_name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
        else {
            continue;
        };
        // Skip hidden dirs, including installer staging (`.wowrust_stage_*`)
        // and transactional backups (`.wowrust_txn_*`).
        if folder_name.starts_with('.') {
            continue;
        }
        folders.push((folder_name, path));
    }
    folders.sort_by_key(|(name, _)| name.to_ascii_lowercase());

    let semaphore = Arc::new(Semaphore::new(SCAN_CONCURRENCY_LIMIT));
    let mut handles = Vec::with_capacity(folders.len());

    for (folder_name, path) in folders {
        let sem = Arc::clone(&semaphore);
        let cached = cached_sigs.get(&folder_name).cloned();

        handles.push(tokio::spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|e| WowError::TaskJoin(e.to_string()))?;

            tokio::task::spawn_blocking(move || -> Result<ScannedFolder> {
                let stat_sig = compute_folder_stat_sig(&path)?;
                if let Some(cached_entry) = cached
                    && cached_entry.stat_sig == stat_sig
                {
                    let tocs = toc::parse_addon_tocs(&path).unwrap_or_default();
                    return Ok(ScannedFolder {
                        folder_name,
                        path,
                        stat_sig,
                        fingerprint: cached_entry.fingerprint,
                        toc: tocs.into_iter().next(),
                        cache_hit: true,
                    });
                }

                let fingerprint = fingerprint_folder(&path)?;
                let tocs = toc::parse_addon_tocs(&path).unwrap_or_default();

                Ok(ScannedFolder {
                    folder_name,
                    path,
                    stat_sig,
                    fingerprint,
                    toc: tocs.into_iter().next(),
                    cache_hit: false,
                })
            })
            .await
            .map_err(|e| WowError::TaskJoin(e.to_string()))?
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for handle in handles {
        let scanned = handle
            .await
            .map_err(|e| WowError::TaskJoin(e.to_string()))??;
        results.push(scanned);
    }

    results.sort_by_key(|f| f.folder_name.to_ascii_lowercase());
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn murmurhash2_known_vectors_and_whitespace_normalization() {
        let a = compute_normalized_hash(b"local x = 1\r\n\t ");
        let b = compute_normalized_hash(b"localx=1");
        assert_eq!(a, b);

        let composite =
            compute_composite_fingerprint(&[2805448843, 1276060341, 2556314513]).unwrap();
        let expected = compute_normalized_hash(b"127606034125563145132805448843");
        assert_eq!(composite, expected);
    }

    #[test]
    fn hashes_bindings_xml_and_all_root_tocs_and_ignores_parent_traversal() {
        let dir = std::env::temp_dir().join(format!("wowrust_fp_rules_{}", std::process::id()));
        let addon_dir = dir.join("MyAddon");
        let sub_dir = addon_dir.join("core");
        let loc_dir = addon_dir.join("localization");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::fs::create_dir_all(&loc_dir).unwrap();

        let main_toc = b"core\\core.xml\n";
        let camelot_toc = b"extra.lua\n";
        let core_xml =
            br#"<Ui><Script file="init.lua"/><Include file="..\localization\loc.xml"/></Ui>"#;
        let init_lua = b"local a = 1";
        let extra_lua = b"local b = 2";
        let bindings_xml = b"<Bindings><Binding name=\"TEST\"/></Bindings>";
        let loc_xml = br#"<Ui><Script file="enUS.lua"/></Ui>"#;
        let enus_lua = b"local L = {}";

        std::fs::write(addon_dir.join("MyAddon.toc"), main_toc).unwrap();
        std::fs::write(addon_dir.join("MyAddon_Camelot.toc"), camelot_toc).unwrap();
        std::fs::write(sub_dir.join("core.xml"), core_xml).unwrap();
        std::fs::write(sub_dir.join("init.lua"), init_lua).unwrap();
        std::fs::write(addon_dir.join("extra.lua"), extra_lua).unwrap();
        std::fs::write(addon_dir.join("Bindings.xml"), bindings_xml).unwrap();
        std::fs::write(loc_dir.join("loc.xml"), loc_xml).unwrap();
        std::fs::write(loc_dir.join("enUS.lua"), enus_lua).unwrap();

        let fp = fingerprint_folder(&addon_dir).unwrap().unwrap();
        let expected = compute_composite_fingerprint(&[
            compute_normalized_hash(main_toc),
            compute_normalized_hash(camelot_toc),
            compute_normalized_hash(core_xml),
            compute_normalized_hash(init_lua),
            compute_normalized_hash(extra_lua),
            compute_normalized_hash(bindings_xml),
        ])
        .unwrap();
        assert_eq!(fp, expected);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn scan_skips_dot_prefixed_wowrust_internal_dirs_even_with_tocs() {
        let dir = std::env::temp_dir().join(format!(
            "wowrust_fp_skip_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("RealAddon")).unwrap();
        std::fs::write(
            dir.join("RealAddon").join("RealAddon.toc"),
            b"## Interface: 110007\n## Title: Real\n",
        )
        .unwrap();

        for internal in [".wowrust_stage_1_0", ".wowrust_txn_1_0"] {
            let path = dir.join(internal);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(
                path.join("Fake.toc"),
                b"## Interface: 110007\n## Title: Fake Internal\n",
            )
            .unwrap();
        }

        let scanned = scan_addons_dir(&dir, &HashMap::new()).await.unwrap();
        let names: Vec<&str> = scanned.iter().map(|f| f.folder_name.as_str()).collect();
        assert_eq!(names, vec!["RealAddon"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
