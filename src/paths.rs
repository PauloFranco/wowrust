//! Application data directories under `%LOCALAPPDATA%\WowRust`.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub image_cache_dir: PathBuf,
    pub sandbox_addons_dir: PathBuf,
    pub tmp_dir: PathBuf,
    pub updates_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> std::io::Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
            })
            .unwrap_or_else(std::env::temp_dir);

        Self::from_data_dir(base.join("WowRust"))
    }

    pub fn from_data_dir(data_dir: PathBuf) -> std::io::Result<Self> {
        let db_path = data_dir.join("wowrust.db");
        let image_cache_dir = data_dir.join("image_cache");
        let sandbox_addons_dir = data_dir.join("sandbox_addons");
        let tmp_dir = data_dir.join("tmp");
        let updates_dir = data_dir.join("updates");

        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(&image_cache_dir)?;
        fs::create_dir_all(&sandbox_addons_dir)?;
        fs::create_dir_all(&tmp_dir)?;
        fs::create_dir_all(&updates_dir)?;

        Ok(Self {
            data_dir,
            db_path,
            image_cache_dir,
            sandbox_addons_dir,
            tmp_dir,
            updates_dir,
        })
    }
}
