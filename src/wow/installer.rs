//! Safe atomic addon archive validation, extraction, replacement,
//! and uninstall pipeline (no backup zips created).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use zip::ZipArchive;

use super::{Result, WowError};
use crate::logging;

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);
static TXN_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
const ERROR_SHARING_VIOLATION: i32 = 32;
#[cfg(windows)]
const ERROR_LOCK_VIOLATION: i32 = 33;

const LOCK_RETRY_ATTEMPTS: usize = 3;
const LOCK_RETRY_BASE_DELAY: Duration = Duration::from_millis(120);

/// Returns `true` when an I/O error indicates the file or folder is locked/in use
/// (Windows `ERROR_SHARING_VIOLATION` = 32, `ERROR_LOCK_VIOLATION` = 33, or `PermissionDenied`).
pub fn is_lock_error(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(windows)]
    if matches!(
        err.raw_os_error(),
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    ) {
        return true;
    }
    false
}

fn map_wow_fs_error(err: io::Error, target: &Path, action: &str) -> WowError {
    if is_lock_error(&err) {
        WowError::LockedFile(format!(
            "Cannot {action} '{}' because it is locked by another process ({err}). Close World of Warcraft (or wait for antivirus scanning) and try again.",
            target.display()
        ))
    } else {
        WowError::Io(err)
    }
}

fn retry_on_lock<T, F>(label: &str, base_delay: Duration, mut op: F) -> io::Result<T>
where
    F: FnMut() -> io::Result<T>,
{
    let mut attempt = 0usize;
    loop {
        match op() {
            Ok(val) => return Ok(val),
            Err(err) if is_lock_error(&err) && attempt < LOCK_RETRY_ATTEMPTS => {
                attempt += 1;
                let delay = base_delay * attempt as u32;
                logging::warn(
                    "installer",
                    format!(
                        "Locked file while {label} (attempt {attempt}/{LOCK_RETRY_ATTEMPTS}): {err}. Retrying in {}ms...",
                        delay.as_millis()
                    ),
                );
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
            }
            Err(err) => return Err(err),
        }
    }
}

fn rename_with_retry(src: &Path, dst: &Path, base_delay: Duration) -> io::Result<()> {
    retry_on_lock(
        &format!("moving '{}' -> '{}'", src.display(), dst.display()),
        base_delay,
        || fs::rename(src, dst),
    )
}

fn remove_dir_all_with_retry(target: &Path, base_delay: Duration) -> io::Result<()> {
    retry_on_lock(
        &format!("removing '{}'", target.display()),
        base_delay,
        || {
            if target.exists() {
                fs::remove_dir_all(target)
            } else {
                Ok(())
            }
        },
    )
}

const STAGE_DIR_PREFIX: &str = ".wowrust_stage_";
const TXN_DIR_PREFIX: &str = ".wowrust_txn_";

fn is_internal_addons_dir_name(name: &str) -> bool {
    name.starts_with(STAGE_DIR_PREFIX) || name.starts_with(TXN_DIR_PREFIX)
}

fn parse_internal_dir_pid(name: &str) -> Option<u32> {
    let rest = name
        .strip_prefix(STAGE_DIR_PREFIX)
        .or_else(|| name.strip_prefix(TXN_DIR_PREFIX))?;
    rest.split('_').next()?.parse().ok()
}

/// Conservative liveness check used only to skip pruning dirs that may belong to
/// another in-flight install. Access-denied means the PID exists; any other
/// `OpenProcess` failure is treated as dead so leftovers can be removed.
#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !handle.is_null() {
            CloseHandle(handle);
            return true;
        }
        GetLastError() == ERROR_ACCESS_DENIED
    }
}

#[cfg(not(windows))]
fn is_pid_alive(pid: u32) -> bool {
    pid == std::process::id()
}

/// Removes crash leftovers whose owning PID is gone. Directories belonging to
/// this process or any still-running PID are left alone so concurrent installs
/// cannot race. Dead-PID `.wowrust_txn_*` dirs are inspected first so a backup
/// is restored when the live addon folder is missing, never blindly deleted.
fn prune_stale_internal_dirs(addons_path: &Path) {
    let Ok(entries) = fs::read_dir(addons_path) else {
        return;
    };
    let self_pid = std::process::id();
    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            continue;
        };
        if !is_internal_addons_dir_name(name) {
            continue;
        }
        let Some(pid) = parse_internal_dir_pid(name) else {
            continue;
        };
        if pid == self_pid || is_pid_alive(pid) {
            continue;
        }
        let path = entry.path();
        if name.starts_with(STAGE_DIR_PREFIX) {
            prune_stale_stage_dir(&path);
        } else {
            recover_stale_txn_dir(addons_path, &path, |src, dst| {
                rename_with_retry(src, dst, LOCK_RETRY_BASE_DELAY)
            });
        }
    }
}

fn prune_stale_stage_dir(path: &Path) {
    match remove_dir_all_with_retry(path, LOCK_RETRY_BASE_DELAY) {
        Ok(()) => logging::info(
            "installer",
            format!("Pruned stale staging directory '{}'.", path.display()),
        ),
        Err(err) => logging::warn(
            "installer",
            format!(
                "Failed to prune stale staging directory '{}': {err}",
                path.display()
            ),
        ),
    }
}

fn recover_stale_txn_dir<R>(addons_path: &Path, txn_path: &Path, mut rename_fn: R)
where
    R: FnMut(&Path, &Path) -> io::Result<()>,
{
    let entries = match fs::read_dir(txn_path) {
        Ok(entries) => entries,
        Err(err) => {
            logging::error(
                "installer",
                format!(
                    "Cannot inspect stale txn directory '{}' ({err}); leaving it in place.",
                    txn_path.display()
                ),
            );
            return;
        }
    };

    let mut children = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => children.push(entry),
            Err(err) => {
                logging::error(
                    "installer",
                    format!(
                        "Failed to read an entry in stale txn directory '{}' ({err}); leaving it in place.",
                        txn_path.display()
                    ),
                );
                return;
            }
        }
    }

    for entry in &children {
        let os_name = entry.file_name();
        let Some(child_name) = os_name.to_str() else {
            logging::error(
                "installer",
                format!(
                    "Stale txn directory '{}' contains a non-UTF8 entry; leaving it in place.",
                    txn_path.display()
                ),
            );
            return;
        };

        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !is_dir || validate_folder_name(child_name).is_err() {
            logging::error(
                "installer",
                format!(
                    "Stale txn directory '{}' contains unexpected entry '{child_name}'; leaving it in place.",
                    txn_path.display()
                ),
            );
            return;
        }

        let child_path = entry.path();
        let dst = addons_path.join(child_name);
        if dst.exists() {
            continue;
        }

        logging::warn(
            "installer",
            format!(
                "Crash recovery: restoring '{}' from stale txn backup '{}'.",
                dst.display(),
                child_path.display()
            ),
        );
        if let Err(err) = rename_fn(&child_path, &dst) {
            logging::error(
                "installer",
                format!(
                    "Failed to restore '{}' from '{}' ({err}); leaving txn backup in place.",
                    dst.display(),
                    child_path.display()
                ),
            );
            return;
        }
        logging::info(
            "installer",
            format!(
                "Restored '{}' from crash leftover txn backup.",
                dst.display()
            ),
        );
    }

    match remove_dir_all_with_retry(txn_path, LOCK_RETRY_BASE_DELAY) {
        Ok(()) => logging::info(
            "installer",
            format!("Pruned stale txn directory '{}'.", txn_path.display()),
        ),
        Err(err) => logging::warn(
            "installer",
            format!(
                "Addon folders were recovered, but stale txn directory '{}' could not be removed yet: {err}",
                txn_path.display()
            ),
        ),
    }
}

struct StagingGuard(PathBuf);

impl StagingGuard {
    /// Test-only sandbox under `%TEMP%`. Production installs must never use this:
    /// same-volume `rename` from `%TEMP%` into `Interface\AddOns` preserves TEMP's
    /// restrictive DACL and Battle.net then marks the WoW install unplayable.
    #[cfg(test)]
    fn new(prefix: &str) -> Result<Self> {
        let id = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("wowrust_{prefix}_{}_{id}", std::process::id()));
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    /// Stage extracted addon folders inside `addons_path` so every created
    /// directory and file natively inherits that folder's NTFS DACL (including
    /// `BUILTIN\Users`). Same-volume rename into the final addon name stays O(1)
    /// and keeps those inherited permissions.
    fn in_addons(addons_path: &Path) -> Result<Self> {
        let id = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = addons_path.join(format!("{STAGE_DIR_PREFIX}{}_{id}", std::process::id()));
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if let Err(err) = remove_dir_all_with_retry(&self.0, LOCK_RETRY_BASE_DELAY) {
            logging::warn(
                "installer",
                format!(
                    "Failed to remove staging directory '{}': {err}",
                    self.0.display()
                ),
            );
        }
    }
}

fn validate_folder_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(WowError::InvalidPath(format!(
            "Unsafe addon folder name: {name}"
        )));
    }

    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(WowError::InvalidPath(format!(
            "Unsafe addon folder name: {name}"
        ))),
    }
}

fn validate_zip_entry(
    raw_name: &str,
    is_symlink: bool,
    unix_mode: Option<u32>,
    enclosed_name: Option<PathBuf>,
) -> Result<(PathBuf, bool)> {
    if is_symlink || unix_mode.is_some_and(|mode| (mode & 0o17_0000) == 0o12_0000) {
        return Err(WowError::InvalidArchive(format!(
            "Symlinks are not allowed in addon archives: {raw_name}"
        )));
    }

    if raw_name.is_empty()
        || raw_name.contains('\0')
        || raw_name.starts_with('/')
        || raw_name.starts_with('\\')
    {
        return Err(WowError::InvalidArchive(format!(
            "Unsafe archive entry path: {raw_name}"
        )));
    }

    let bytes = raw_name.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(WowError::InvalidArchive(format!(
            "Drive prefix not allowed in archive entry: {raw_name}"
        )));
    }

    let is_dir = raw_name.ends_with('/') || raw_name.ends_with('\\');
    let mut clean_rel = PathBuf::new();

    for seg in raw_name.split(['/', '\\']) {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." || seg.contains(':') {
            return Err(WowError::InvalidArchive(format!(
                "Path traversal or invalid segment in archive entry: {raw_name}"
            )));
        }
        clean_rel.push(seg);
    }

    if clean_rel.as_os_str().is_empty() {
        return Err(WowError::InvalidArchive(format!(
            "Empty relative path in archive entry: {raw_name}"
        )));
    }

    if enclosed_name.is_none() {
        return Err(WowError::InvalidArchive(format!(
            "Zip entry failed enclosed_name check: {raw_name}"
        )));
    }

    Ok((clean_rel, is_dir))
}

fn copy_dir_recursive(src: &Path, dst: &Path, base_delay: Duration) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target, base_delay)?;
        } else if file_type.is_file() {
            let src_file = entry.path();
            retry_on_lock(
                &format!("copying '{}'", target.display()),
                base_delay,
                || fs::copy(&src_file, &target).map(|_| ()),
            )?;
        }
    }
    Ok(())
}

fn move_or_copy_dir(src: &Path, dst: &Path, base_delay: Duration) -> io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    match rename_with_retry(src, dst, base_delay) {
        Ok(()) => Ok(()),
        Err(rename_err) if is_lock_error(&rename_err) => Err(rename_err),
        Err(_) => {
            copy_dir_recursive(src, dst, base_delay)?;
            let _ = remove_dir_all_with_retry(src, base_delay);
            Ok(())
        }
    }
}

/// Replaces addon folders transactionally using same-volume rename backups so a locked
/// file or partial failure rolls back cleanly without corrupting existing addons.
fn replace_folders_transactional<R, M>(
    addons_path: &Path,
    staging_path: &Path,
    existing_folders: &[String],
    installed_folders: &[String],
    base_delay: Duration,
    mut rename_fn: R,
    mut move_fn: M,
) -> Result<()>
where
    R: FnMut(&Path, &Path) -> io::Result<()>,
    M: FnMut(&Path, &Path) -> io::Result<()>,
{
    let mut to_replace = BTreeSet::new();
    for f in existing_folders {
        validate_folder_name(f)?;
        to_replace.insert(f.clone());
    }
    for f in installed_folders {
        validate_folder_name(f)?;
        to_replace.insert(f.clone());
    }

    let txn_id = TXN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let backup_dir = addons_path.join(format!(".wowrust_txn_{}_{}", std::process::id(), txn_id));
    let mut backup_dir_created = false;
    let mut moved_backups: Vec<(PathBuf, PathBuf)> = Vec::new();

    // Phase 1: Move existing folders aside into a same-volume backup dir.
    for folder in &to_replace {
        let target = addons_path.join(folder);
        if !target.exists() {
            continue;
        }
        if !backup_dir_created {
            fs::create_dir_all(&backup_dir)?;
            backup_dir_created = true;
        }
        let backup_target = backup_dir.join(folder);
        let res = retry_on_lock(
            &format!("backing up '{}'", target.display()),
            base_delay,
            || rename_fn(&target, &backup_target),
        );
        if let Err(err) = res {
            logging::error(
                "installer",
                format!(
                    "Failed to back up '{}' during update ({err}); rolling back {} folder(s).",
                    target.display(),
                    moved_backups.len()
                ),
            );
            rollback_backups(&moved_backups, &backup_dir, base_delay, &mut rename_fn);
            return Err(map_wow_fs_error(err, &target, "replace"));
        }
        moved_backups.push((backup_target, target));
    }

    // Phase 2: Move newly staged folders into AddOns/.
    let mut placed_folders: Vec<PathBuf> = Vec::new();
    for folder in installed_folders {
        let src = staging_path.join(folder);
        let dst = addons_path.join(folder);
        if !src.is_dir() {
            continue;
        }
        if let Err(err) = move_fn(&src, &dst) {
            logging::error(
                "installer",
                format!(
                    "Failed to place updated folder '{}' ({err}); rolling back {} backup(s).",
                    dst.display(),
                    moved_backups.len()
                ),
            );
            // Clean up the failed destination and any previously placed folders.
            if dst.exists() {
                let _ = remove_dir_all_with_retry(&dst, base_delay);
            }
            for placed in placed_folders.iter().rev() {
                let _ = remove_dir_all_with_retry(placed, base_delay);
            }
            rollback_backups(&moved_backups, &backup_dir, base_delay, &mut rename_fn);
            return Err(map_wow_fs_error(err, &dst, "install"));
        }
        placed_folders.push(dst);
    }

    // Phase 3: Commit succeeded; delete temporary backups.
    if backup_dir_created && let Err(err) = remove_dir_all_with_retry(&backup_dir, base_delay) {
        logging::warn(
            "installer",
            format!(
                "Addon install succeeded, but temporary backup '{}' could not be removed yet: {err}",
                backup_dir.display()
            ),
        );
    }

    Ok(())
}

fn rollback_backups<R>(
    moved_backups: &[(PathBuf, PathBuf)],
    backup_dir: &Path,
    base_delay: Duration,
    rename_fn: &mut R,
) where
    R: FnMut(&Path, &Path) -> io::Result<()>,
{
    for (backup_path, orig_path) in moved_backups.iter().rev() {
        if orig_path.exists() {
            let _ = remove_dir_all_with_retry(orig_path, base_delay);
        }
        if let Err(restore_err) = retry_on_lock(
            &format!("restoring backup '{}'", orig_path.display()),
            base_delay,
            || rename_fn(backup_path, orig_path),
        ) {
            logging::error(
                "installer",
                format!(
                    "CRITICAL: Failed to restore backup '{}' -> '{}': {restore_err}",
                    backup_path.display(),
                    orig_path.display()
                ),
            );
        } else {
            logging::info(
                "installer",
                format!("Rolled back '{}' successfully.", orig_path.display()),
            );
        }
    }
    if backup_dir.exists() {
        let _ = fs::remove_dir(backup_dir);
    }
}

pub fn extract_and_validate_zip_sync(zip_path: &Path, staging_dir: &Path) -> Result<Vec<String>> {
    if !zip_path.is_file() {
        return Err(WowError::NotFound(format!(
            "Archive does not exist: {}",
            zip_path.display()
        )));
    }

    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;

    let mut validated_entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let raw_name = entry.name().to_owned();
        let (rel_path, is_dir) = validate_zip_entry(
            &raw_name,
            entry.is_symlink(),
            entry.unix_mode(),
            entry.enclosed_name(),
        )?;
        validated_entries.push((i, rel_path, is_dir || entry.is_dir()));
    }

    fs::create_dir_all(staging_dir)?;
    let canon_staging = fs::canonicalize(staging_dir)?;
    let mut top_level_folders = BTreeSet::new();

    for (idx, rel_path, is_dir) in validated_entries {
        let mut comps = rel_path.components();
        let Some(Component::Normal(first_os)) = comps.next() else {
            continue;
        };
        let Some(top_folder) = first_os.to_str() else {
            return Err(WowError::InvalidArchive(
                "Non-UTF8 folder name in archive".to_string(),
            ));
        };
        if top_folder == "__MACOSX" {
            continue;
        }
        validate_folder_name(top_folder)?;

        if !is_dir && comps.next().is_none() {
            return Err(WowError::InvalidArchive(format!(
                "Archive contains loose root file outside any addon folder: {}",
                rel_path.display()
            )));
        }

        top_level_folders.insert(top_folder.to_string());

        let target_path = canon_staging.join(&rel_path);
        if !target_path.starts_with(&canon_staging) {
            return Err(WowError::InvalidArchive(format!(
                "Extracted path escapes staging directory: {}",
                rel_path.display()
            )));
        }

        let mut entry = archive.by_index(idx)?;
        if is_dir {
            fs::create_dir_all(&target_path)?;
        } else {
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target_path)?;
            io::copy(&mut entry, &mut out)?;
        }
    }

    if top_level_folders.is_empty() {
        return Err(WowError::InvalidArchive(
            "Archive contains no addon folders".to_string(),
        ));
    }

    Ok(top_level_folders.into_iter().collect())
}

pub async fn install_from_zip(
    zip_path: &Path,
    addons_path: &Path,
    existing_folders: &[String],
) -> Result<Vec<String>> {
    let zip_path = zip_path.to_path_buf();
    let addons_path = addons_path.to_path_buf();
    let existing_folders = existing_folders.to_vec();

    tokio::task::spawn_blocking(move || -> Result<Vec<String>> {
        fs::create_dir_all(&addons_path)?;
        prune_stale_internal_dirs(&addons_path);
        let staging = StagingGuard::in_addons(&addons_path)?;

        let installed_folders = extract_and_validate_zip_sync(&zip_path, staging.path())?;

        replace_folders_transactional(
            &addons_path,
            staging.path(),
            &existing_folders,
            &installed_folders,
            LOCK_RETRY_BASE_DELAY,
            |src, dst| fs::rename(src, dst),
            |src, dst| move_or_copy_dir(src, dst, LOCK_RETRY_BASE_DELAY),
        )?;

        Ok(installed_folders)
    })
    .await
    .map_err(|e| WowError::TaskJoin(e.to_string()))?
}

pub async fn uninstall_folders(addons_path: &Path, folders: &[String]) -> Result<()> {
    let addons_path = addons_path.to_path_buf();
    let folders = folders.to_vec();

    tokio::task::spawn_blocking(move || -> Result<()> {
        for folder in &folders {
            validate_folder_name(folder)?;
        }

        for folder in &folders {
            let target = addons_path.join(folder);
            if target.exists() {
                remove_dir_all_with_retry(&target, LOCK_RETRY_BASE_DELAY)
                    .map_err(|err| map_wow_fs_error(err, &target, "uninstall"))?;
            }
        }

        Ok(())
    })
    .await
    .map_err(|e| WowError::TaskJoin(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    #[test]
    fn rejects_zip_slip_without_extracting() {
        let tmp = StagingGuard::new("zipslip").unwrap();
        let zip_path = tmp.path().join("evil.zip");
        let stage = tmp.path().join("out");

        let f = File::create(&zip_path).unwrap();
        let mut w = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        w.start_file("../evil.lua", opts).unwrap();
        w.write_all(b"evil").unwrap();
        w.finish().unwrap();

        let err = extract_and_validate_zip_sync(&zip_path, &stage).unwrap_err();
        assert!(matches!(err, WowError::InvalidArchive(_)));
    }

    #[tokio::test]
    async fn installs_and_replaces_cleanly_without_creating_backups() {
        let tmp = StagingGuard::new("nobackup").unwrap();
        let addons = tmp.path().join("AddOns");
        let old_dir = addons.join("MyAddon");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(old_dir.join("old.lua"), b"-- old").unwrap();

        let zip_path = tmp.path().join("update.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut w = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            w.add_directory("MyAddon/", opts).unwrap();
            w.start_file("MyAddon/new.lua", opts).unwrap();
            w.write_all(b"-- new").unwrap();
            w.finish().unwrap();
        }

        let installed = install_from_zip(&zip_path, &addons, &[String::from("MyAddon")])
            .await
            .unwrap();
        assert_eq!(installed, vec!["MyAddon"]);
        assert!(!old_dir.join("old.lua").exists());
        assert!(old_dir.join("new.lua").is_file());
    }

    #[test]
    fn detects_lock_errors_including_windows_sharing_codes() {
        let perm = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(is_lock_error(&perm));

        let not_found = io::Error::from(io::ErrorKind::NotFound);
        assert!(!is_lock_error(&not_found));

        #[cfg(windows)]
        {
            assert!(is_lock_error(&io::Error::from_raw_os_error(
                ERROR_SHARING_VIOLATION
            )));
            assert!(is_lock_error(&io::Error::from_raw_os_error(
                ERROR_LOCK_VIOLATION
            )));
            assert!(!is_lock_error(&io::Error::from_raw_os_error(2)));
        }
    }

    #[test]
    fn retries_transient_lock_and_succeeds() {
        let mut attempts = 0usize;
        let result = retry_on_lock("test op", Duration::ZERO, || {
            attempts += 1;
            if attempts < 3 {
                #[cfg(windows)]
                return Err(io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION));
                #[cfg(not(windows))]
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            Ok(42)
        })
        .expect("should succeed on 3rd attempt");

        assert_eq!(result, 42);
        assert_eq!(attempts, 3);
    }

    #[test]
    fn locked_backup_aborts_cleanly_and_preserves_existing_addon() {
        let tmp = StagingGuard::new("lock_backup").unwrap();
        let addons = tmp.path().join("AddOns");
        let staging = tmp.path().join("staging");
        let existing = addons.join("MyAddon");
        let staged = staging.join("MyAddon");
        fs::create_dir_all(&existing).unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(existing.join("original.lua"), b"original").unwrap();
        fs::write(staged.join("updated.lua"), b"updated").unwrap();

        let mut rename_calls = 0usize;
        let err = replace_folders_transactional(
            &addons,
            &staging,
            &[String::from("MyAddon")],
            &[String::from("MyAddon")],
            Duration::ZERO,
            |_src, _dst| {
                rename_calls += 1;
                #[cfg(windows)]
                return Err(io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION));
                #[cfg(not(windows))]
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            },
            |src, dst| move_or_copy_dir(src, dst, Duration::ZERO),
        )
        .unwrap_err();

        assert!(matches!(err, WowError::LockedFile(_)));
        assert_eq!(rename_calls, 1 + LOCK_RETRY_ATTEMPTS);
        assert_eq!(
            fs::read_to_string(existing.join("original.lua")).unwrap(),
            "original"
        );
        assert!(!existing.join("updated.lua").exists());
    }

    #[test]
    fn failed_placement_rolls_back_all_previously_backed_up_folders() {
        let tmp = StagingGuard::new("rollback").unwrap();
        let addons = tmp.path().join("AddOns");
        let staging = tmp.path().join("staging");

        for folder in ["AddonA", "AddonB"] {
            let old = addons.join(folder);
            let new = staging.join(folder);
            fs::create_dir_all(&old).unwrap();
            fs::create_dir_all(&new).unwrap();
            fs::write(old.join("v1.lua"), format!("old-{folder}")).unwrap();
            fs::write(new.join("v2.lua"), format!("new-{folder}")).unwrap();
        }

        let mut place_calls = 0usize;
        let err = replace_folders_transactional(
            &addons,
            &staging,
            &[String::from("AddonA"), String::from("AddonB")],
            &[String::from("AddonA"), String::from("AddonB")],
            Duration::ZERO,
            |src, dst| fs::rename(src, dst),
            |src, dst| {
                place_calls += 1;
                if place_calls == 2 {
                    #[cfg(windows)]
                    return Err(io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION));
                    #[cfg(not(windows))]
                    return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                }
                move_or_copy_dir(src, dst, Duration::ZERO)
            },
        )
        .unwrap_err();

        assert!(matches!(err, WowError::LockedFile(_)));
        for folder in ["AddonA", "AddonB"] {
            assert_eq!(
                fs::read_to_string(addons.join(folder).join("v1.lua")).unwrap(),
                format!("old-{folder}"),
                "{folder} should be restored intact"
            );
            assert!(
                !addons.join(folder).join("v2.lua").exists(),
                "{folder} should not contain partial v2 files"
            );
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn real_windows_locked_file_returns_locked_error_and_preserves_addon() {
        use std::os::windows::fs::OpenOptionsExt;

        let tmp = StagingGuard::new("win_real_lock").unwrap();
        let addons = tmp.path().join("AddOns");
        let old_dir = addons.join("LockedAddon");
        fs::create_dir_all(&old_dir).unwrap();
        let locked_file_path = old_dir.join("data.lua");
        fs::write(&locked_file_path, b"-- locked original").unwrap();

        // Hold an exclusive handle with share_mode(0) so Windows rejects renaming/deleting the folder.
        let _lock_handle = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked_file_path)
            .expect("open file exclusively");

        let zip_path = tmp.path().join("update.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut w = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            w.add_directory("LockedAddon/", opts).unwrap();
            w.start_file("LockedAddon/new.lua", opts).unwrap();
            w.write_all(b"-- new").unwrap();
            w.finish().unwrap();
        }

        let err = install_from_zip(&zip_path, &addons, &[String::from("LockedAddon")])
            .await
            .unwrap_err();
        assert!(
            matches!(err, WowError::LockedFile(_)),
            "expected LockedFile error, got {err:?}"
        );
        assert!(old_dir.join("data.lua").is_file());
        assert!(!old_dir.join("new.lua").exists());
        assert!(
            child_dirs_with_prefix(&addons, STAGE_DIR_PREFIX).is_empty(),
            "staging dir must be cleaned up after a locked-file rollback"
        );
    }

    fn write_simple_addon_zip(zip_path: &Path, folder: &str, file_name: &str, contents: &[u8]) {
        let f = File::create(zip_path).unwrap();
        let mut w = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.add_directory(format!("{folder}/"), opts).unwrap();
        w.start_file(format!("{folder}/{file_name}"), opts).unwrap();
        w.write_all(contents).unwrap();
        w.finish().unwrap();
    }

    fn child_dirs_with_prefix(dir: &Path, prefix: &str) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix))
            })
            .collect()
    }

    fn temp_install_dirs_for_this_process() -> Vec<PathBuf> {
        child_dirs_with_prefix(
            &std::env::temp_dir(),
            &format!("wowrust_install_{}_", std::process::id()),
        )
    }

    #[test]
    fn stages_inside_addons_path_not_temp() {
        let tmp = StagingGuard::new("stage_loc").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let staging = StagingGuard::in_addons(&addons).unwrap();
        let stage_path = staging.path().to_path_buf();
        let stage_name = stage_path.file_name().and_then(|n| n.to_str()).unwrap();
        assert!(stage_path.starts_with(&addons));
        assert!(stage_name.starts_with(STAGE_DIR_PREFIX));
        assert!(
            !stage_path.starts_with(
                std::env::temp_dir().join(format!("wowrust_install_{}", std::process::id()))
            ),
            "production staging must not live under %TEMP%\\wowrust_install_*"
        );
        assert!(stage_path.is_dir());
        drop(staging);
        assert!(
            !stage_path.exists(),
            "StagingGuard::drop must remove the staging directory"
        );
    }

    #[test]
    fn extract_canonicalizes_when_staging_lives_inside_addons() {
        let tmp = StagingGuard::new("canon_stage").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let zip_path = tmp.path().join("ok.zip");
        write_simple_addon_zip(&zip_path, "MyAddon", "main.lua", b"-- hi");
        let staging = StagingGuard::in_addons(&addons).unwrap();
        let folders = extract_and_validate_zip_sync(&zip_path, staging.path()).unwrap();
        assert_eq!(folders, vec!["MyAddon"]);
        assert!(staging.path().join("MyAddon").join("main.lua").is_file());
        assert!(staging.path().starts_with(&addons));
    }

    #[tokio::test]
    async fn install_from_zip_stages_under_addons_and_cleans_up_on_success() {
        let tmp = StagingGuard::new("stage_success").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let zip_path = tmp.path().join("addon.zip");
        write_simple_addon_zip(&zip_path, "MyAddon", "main.lua", b"-- hi");

        let temp_before = temp_install_dirs_for_this_process();
        let installed = install_from_zip(&zip_path, &addons, &[]).await.unwrap();
        assert_eq!(installed, vec!["MyAddon"]);
        assert!(addons.join("MyAddon").join("main.lua").is_file());
        assert!(
            child_dirs_with_prefix(&addons, STAGE_DIR_PREFIX).is_empty(),
            "`.wowrust_stage_*` must be removed after a successful install"
        );
        assert_eq!(
            temp_install_dirs_for_this_process(),
            temp_before,
            "install_from_zip must not create wowrust_install_* directories in %TEMP%"
        );
    }

    #[tokio::test]
    async fn install_from_zip_cleans_staging_on_invalid_zip() {
        let tmp = StagingGuard::new("stage_badzip").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let zip_path = tmp.path().join("not.zip");
        fs::write(&zip_path, b"this is not a zip").unwrap();

        let err = install_from_zip(&zip_path, &addons, &[]).await.unwrap_err();
        assert!(matches!(
            err,
            WowError::Zip(_) | WowError::InvalidArchive(_)
        ));
        assert!(
            child_dirs_with_prefix(&addons, STAGE_DIR_PREFIX).is_empty(),
            "`.wowrust_stage_*` must be removed after an invalid-zip failure"
        );
    }

    #[tokio::test]
    async fn install_from_zip_cleans_staging_on_zip_slip() {
        let tmp = StagingGuard::new("stage_slip").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let zip_path = tmp.path().join("evil.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut w = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            w.start_file("../evil.lua", opts).unwrap();
            w.write_all(b"evil").unwrap();
            w.finish().unwrap();
        }

        let err = install_from_zip(&zip_path, &addons, &[]).await.unwrap_err();
        assert!(matches!(err, WowError::InvalidArchive(_)));
        assert!(
            child_dirs_with_prefix(&addons, STAGE_DIR_PREFIX).is_empty(),
            "`.wowrust_stage_*` must be removed after a Zip-Slip rejection"
        );
        assert!(!addons.join("evil.lua").exists());
        assert!(!tmp.path().join("evil.lua").exists());
    }

    #[test]
    fn prunes_stale_internal_dirs_from_dead_pids_only() {
        let tmp = StagingGuard::new("prune").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();

        let stale = addons.join(format!("{STAGE_DIR_PREFIX}999999_0"));
        let live = addons.join(format!("{STAGE_DIR_PREFIX}{}_{}", std::process::id(), 42));
        let stale_txn = addons.join(format!("{TXN_DIR_PREFIX}999999_1"));
        fs::create_dir_all(&stale).unwrap();
        fs::create_dir_all(&live).unwrap();
        fs::create_dir_all(&stale_txn).unwrap();
        fs::write(stale.join("leftover.lua"), b"x").unwrap();

        prune_stale_internal_dirs(&addons);

        assert!(
            !stale.exists(),
            "dead-PID `.wowrust_stage_*` leftovers should be pruned"
        );
        assert!(
            !stale_txn.exists(),
            "dead-PID `.wowrust_txn_*` leftovers should be pruned"
        );
        assert!(
            live.exists(),
            "current-PID staging dirs must not be pruned (would race an active install)"
        );
    }

    #[test]
    fn restores_missing_addon_from_dead_pid_txn_crash_mid_transaction() {
        let tmp = StagingGuard::new("txn_restore").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let txn = addons.join(format!("{TXN_DIR_PREFIX}999999_0"));
        let backup = txn.join("MyAddon");
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("original.lua"), b"original").unwrap();

        prune_stale_internal_dirs(&addons);

        assert_eq!(
            fs::read_to_string(addons.join("MyAddon").join("original.lua")).unwrap(),
            "original",
            "missing addon folder must be restored from the txn backup"
        );
        assert!(
            !txn.exists(),
            "`.wowrust_txn_*` must be removed after a successful restore"
        );
    }

    #[test]
    fn keeps_installed_v2_and_prunes_redundant_dead_pid_txn() {
        let tmp = StagingGuard::new("txn_redundant").unwrap();
        let addons = tmp.path().join("AddOns");
        let live = addons.join("MyAddon");
        let txn = addons.join(format!("{TXN_DIR_PREFIX}999999_0"));
        let backup = txn.join("MyAddon");
        fs::create_dir_all(&live).unwrap();
        fs::create_dir_all(&backup).unwrap();
        fs::write(live.join("v2.lua"), b"v2").unwrap();
        fs::write(backup.join("v1.lua"), b"v1").unwrap();

        prune_stale_internal_dirs(&addons);

        assert_eq!(
            fs::read_to_string(live.join("v2.lua")).unwrap(),
            "v2",
            "already-installed v2 must stay intact"
        );
        assert!(
            !live.join("v1.lua").exists(),
            "v1 backup must not replace the live v2 addon"
        );
        assert!(
            !txn.exists(),
            "redundant `.wowrust_txn_*` must be pruned after Phase 2"
        );
    }

    #[test]
    fn preserves_txn_backup_when_missing_child_restore_fails() {
        let tmp = StagingGuard::new("txn_restore_fail").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();
        let txn = addons.join(format!("{TXN_DIR_PREFIX}999999_0"));
        let backup = txn.join("MyAddon");
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("original.lua"), b"original").unwrap();

        recover_stale_txn_dir(&addons, &txn, |_src, _dst| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });

        assert!(
            txn.exists(),
            "`.wowrust_txn_*` must be preserved when restore fails"
        );
        assert_eq!(
            fs::read_to_string(backup.join("original.lua")).unwrap(),
            "original",
            "txn backup contents must not be discarded after a failed restore"
        );
        assert!(
            !addons.join("MyAddon").exists(),
            "a failed restore must not leave a partial live addon folder"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn installed_addon_inherits_addons_path_acl_not_temp_dacl() {
        const DISTINCT_SID: &str = "S-1-5-32-546"; // BUILTIN\Guests — not present on %TEMP%

        let tmp = StagingGuard::new("acl_inherit").unwrap();
        let addons = tmp.path().join("AddOns");
        fs::create_dir_all(&addons).unwrap();

        grant_inheritable_rx(&addons, DISTINCT_SID);
        let addons_ace = inspect_guests_aces(&addons).expect("read addons_path DACL");
        assert!(
            addons_ace.present && addons_ace.explicit,
            "precondition: addons_path must carry an explicit (non-inherited) Guests ACE, got {addons_ace:?}"
        );

        let temp_probe = StagingGuard::new("acl_probe").unwrap();
        fs::write(temp_probe.path().join("probe.lua"), b"-- probe").unwrap();
        let probe_dir = inspect_guests_aces(temp_probe.path()).expect("read %TEMP% probe DACL");
        let probe_file = inspect_guests_aces(&temp_probe.path().join("probe.lua"))
            .expect("read %TEMP% probe file DACL");
        assert!(
            !probe_dir.present,
            "precondition: %TEMP% children must NOT carry the distinct ACE (otherwise this test is a tautology)"
        );
        assert!(
            !probe_file.present,
            "precondition: a file created in %TEMP% must NOT carry the distinct ACE"
        );

        let zip_path = tmp.path().join("addon.zip");
        write_simple_addon_zip(&zip_path, "AclAddon", "core.lua", b"-- installed");

        let installed = install_from_zip(&zip_path, &addons, &[]).await.unwrap();
        assert_eq!(installed, vec!["AclAddon"]);

        let addon_dir = addons.join("AclAddon");
        let addon_file = addon_dir.join("core.lua");
        let dir_ace = inspect_guests_aces(&addon_dir).expect("read installed folder DACL");
        let file_ace = inspect_guests_aces(&addon_file).expect("read installed file DACL");
        assert!(
            dir_ace.present && dir_ace.inherited,
            "installed addon folder must inherit addons_path's Guests ACE with INHERITED_ACE, got {dir_ace:?}"
        );
        assert!(
            file_ace.present && file_ace.inherited,
            "extracted files must inherit addons_path's Guests ACE with INHERITED_ACE, got {file_ace:?}"
        );
    }

    #[cfg(windows)]
    fn grant_inheritable_rx(path: &Path, sid: &str) {
        let output = std::process::Command::new("icacls")
            .arg(path)
            .arg("/grant")
            .arg(format!("*{sid}:(OI)(CI)(RX)"))
            .output()
            .expect("launch icacls");
        assert!(
            output.status.success(),
            "icacls grant failed for {}: stdout={} stderr={}",
            path.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[cfg(windows)]
    #[derive(Debug, Clone, Copy)]
    struct GuestsAceInspection {
        present: bool,
        inherited: bool,
        explicit: bool,
    }

    #[cfg(windows)]
    fn inspect_guests_aces(path: &Path) -> io::Result<GuestsAceInspection> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL_SIZE_INFORMATION, AclSizeInformation,
            DACL_SECURITY_INFORMATION, GetAce, GetAclInformation, GetFileSecurityW,
            GetSecurityDescriptorDacl, IsWellKnownSid, PSID, WinBuiltinGuestsSid,
        };

        const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
        const INHERITED_ACE: u8 = 0x10;

        fn to_wide(s: &std::ffi::OsStr) -> Vec<u16> {
            s.encode_wide().chain(std::iter::once(0)).collect()
        }

        let wide = to_wide(path.as_os_str());
        let mut needed = 0u32;
        unsafe {
            GetFileSecurityW(
                wide.as_ptr(),
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                0,
                &mut needed,
            );
        }
        if needed == 0 {
            return Err(io::Error::other(format!(
                "GetFileSecurityW size query failed for '{}': {}",
                path.display(),
                io::Error::last_os_error()
            )));
        }

        let n_words = (needed as usize).div_ceil(8);
        let mut buf = vec![0u64; n_words.max(1)];
        let buf_bytes = u32::try_from(buf.len().saturating_mul(8)).map_err(|_| {
            io::Error::other(format!(
                "SECURITY_DESCRIPTOR for '{}' is too large",
                path.display()
            ))
        })?;
        let ok = unsafe {
            GetFileSecurityW(
                wide.as_ptr(),
                DACL_SECURITY_INFORMATION,
                buf.as_mut_ptr().cast(),
                buf_bytes,
                &mut needed,
            )
        };
        if ok == 0 {
            return Err(io::Error::other(format!(
                "GetFileSecurityW failed for '{}': {}",
                path.display(),
                io::Error::last_os_error()
            )));
        }

        let mut dacl_present = 0i32;
        let mut dacl_defaulted = 0i32;
        let mut dacl = std::ptr::null_mut();
        let ok = unsafe {
            GetSecurityDescriptorDacl(
                buf.as_mut_ptr().cast(),
                &mut dacl_present,
                &mut dacl,
                &mut dacl_defaulted,
            )
        };
        if ok == 0 {
            return Err(io::Error::other(format!(
                "GetSecurityDescriptorDacl failed for '{}': {}",
                path.display(),
                io::Error::last_os_error()
            )));
        }
        if dacl_present == 0 || dacl.is_null() {
            return Ok(GuestsAceInspection {
                present: false,
                inherited: false,
                explicit: false,
            });
        }

        let mut info = ACL_SIZE_INFORMATION {
            AceCount: 0,
            AclBytesInUse: 0,
            AclBytesFree: 0,
        };
        let ok = unsafe {
            GetAclInformation(
                dacl,
                std::ptr::addr_of_mut!(info).cast(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        if ok == 0 {
            return Err(io::Error::other(format!(
                "GetAclInformation failed for '{}': {}",
                path.display(),
                io::Error::last_os_error()
            )));
        }

        let mut inspection = GuestsAceInspection {
            present: false,
            inherited: false,
            explicit: false,
        };
        for i in 0..info.AceCount {
            let mut ace_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let ok = unsafe { GetAce(dacl, i, &mut ace_ptr) };
            if ok == 0 || ace_ptr.is_null() {
                return Err(io::Error::other(format!(
                    "GetAce({i}) failed for '{}': {}",
                    path.display(),
                    io::Error::last_os_error()
                )));
            }
            let header = unsafe { &*(ace_ptr.cast::<ACE_HEADER>()) };
            if header.AceType != ACCESS_ALLOWED_ACE_TYPE {
                continue;
            }
            let ace_sid = unsafe {
                std::ptr::addr_of!((*ace_ptr.cast::<ACCESS_ALLOWED_ACE>()).SidStart) as PSID
            };
            if unsafe { IsWellKnownSid(ace_sid, WinBuiltinGuestsSid) } == 0 {
                continue;
            }
            inspection.present = true;
            if header.AceFlags & INHERITED_ACE != 0 {
                inspection.inherited = true;
            } else {
                inspection.explicit = true;
            }
        }
        Ok(inspection)
    }
}
