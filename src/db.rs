//! Local SQLite persistence via `rusqlite` (WAL mode, zero external dependencies).

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::providers::AddonScreenshot;
use crate::wow::detector::DEFAULT_WOW_BASE_PATH;

pub const SETTING_CURSEFORGE_API_KEY: &str = "curseforge_api_key";
pub const SETTING_WOW_BASE_PATH: &str = "wow_base_path";
pub const SETTING_DEFAULT_CHANNEL: &str = "default_release_channel";
pub const SETTING_CLOSE_TO_TRAY: &str = "close_to_tray";
pub const SETTING_GITHUB_TOKEN: &str = "github_token";
pub const SETTING_WAGO_API_KEY: &str = "wago_api_key";
pub const SETTING_VIEW_MODE: &str = "addon_view_mode";
pub const SETTING_SHOW_BG_ART: &str = "show_background_art";
pub const SETTING_BACKGROUND_CHECK_INTERVAL: &str = "background_check_interval";
pub const SETTING_TOAST_NOTIFICATIONS: &str = "toast_notifications";
pub const SETTING_START_WITH_WINDOWS: &str = "start_with_windows";

/// Background addon update polling while WowRust is running.
/// Default is [`BackgroundCheckInterval::FourHours`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundCheckInterval {
    Off,
    OneHour,
    FourHours,
    TwelveHours,
}

impl BackgroundCheckInterval {
    pub const ALL: [Self; 4] = [Self::Off, Self::OneHour, Self::FourHours, Self::TwelveHours];
    /// Sensible default: check every 4 hours while the app (or tray) is running.
    pub const DEFAULT: Self = Self::FourHours;

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::OneHour => "1h",
            Self::FourHours => "4h",
            Self::TwelveHours => "12h",
        }
    }

    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "0" | "false" | "none" => Self::Off,
            "1" | "1h" | "hour" | "every 1 hour" => Self::OneHour,
            "12" | "12h" | "every 12 hours" => Self::TwelveHours,
            "4" | "4h" | "every 4 hours" => Self::FourHours,
            _ => Self::DEFAULT,
        }
    }

    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Off => None,
            Self::OneHour => Some(Duration::from_secs(60 * 60)),
            Self::FourHours => Some(Duration::from_secs(4 * 60 * 60)),
            Self::TwelveHours => Some(Duration::from_secs(12 * 60 * 60)),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::OneHour => "Every 1 hour",
            Self::FourHours => "Every 4 hours",
            Self::TwelveHours => "Every 12 hours",
        }
    }
}

impl std::fmt::Display for BackgroundCheckInterval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

fn parse_bool_setting(value: Option<String>, default: bool) -> bool {
    value
        .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no"))
        .unwrap_or(default)
}

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Record not found: {0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, DbError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WowInstallation {
    pub id: i64,
    pub name: String,
    pub flavor: String,
    pub product_code: String,
    pub root_path: String,
    pub addons_path: String,
    pub game_version: Option<String>,
    pub curseforge_game_version_type_id: Option<i64>,
    pub is_sandbox: bool,
    pub is_custom: bool,
    pub custom_source_path: Option<String>,
    pub last_scanned_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomWowPath {
    pub id: i64,
    pub path: String,
    pub label: Option<String>,
    pub created_at: String,
}

impl std::fmt::Display for WowInstallation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_sandbox {
            write!(f, "{} [SANDBOX]", self.name)
        } else if let Some(ref ver) = self.game_version {
            write!(f, "{} ({ver})", self.name)
        } else {
            write!(f, "{}", self.name)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertInstallation {
    pub name: String,
    pub flavor: String,
    pub product_code: String,
    pub root_path: String,
    pub addons_path: String,
    pub game_version: Option<String>,
    pub curseforge_game_version_type_id: Option<i64>,
    pub is_sandbox: bool,
    pub is_custom: bool,
    pub custom_source_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledAddon {
    pub id: i64,
    pub installation_id: i64,
    pub provider: String,
    pub external_id: Option<String>,
    pub name: String,
    pub slug: Option<String>,
    pub author: Option<String>,
    pub summary: Option<String>,
    pub thumbnail_url: Option<String>,
    pub screenshots_json: String,
    pub website_url: Option<String>,
    pub primary_folder: String,
    pub folders_json: String,
    pub fingerprint: Option<i64>,
    pub folder_stat_sig: Option<String>,
    pub installed_version: Option<String>,
    pub installed_file_id: Option<i64>,
    pub latest_version: Option<String>,
    pub latest_file_id: Option<i64>,
    pub latest_download_url: Option<String>,
    pub allow_distribution: bool,
    pub release_channel: String,
    pub status: String,
    pub auto_update: bool,
    pub is_ignored: bool,
    pub last_checked_at: Option<String>,
}

impl InstalledAddon {
    pub fn folders(&self) -> Vec<String> {
        serde_json::from_str::<Vec<String>>(&self.folders_json).unwrap_or_else(|_| {
            if self.primary_folder.is_empty() {
                Vec::new()
            } else {
                vec![self.primary_folder.clone()]
            }
        })
    }

    pub fn screenshots(&self) -> Vec<AddonScreenshot> {
        serde_json::from_str::<Vec<AddonScreenshot>>(&self.screenshots_json).unwrap_or_default()
    }

    pub fn has_update(&self) -> bool {
        !self.is_ignored && self.status == "update_available"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertAddon {
    pub installation_id: i64,
    pub provider: String,
    pub external_id: Option<String>,
    pub name: String,
    pub slug: Option<String>,
    pub author: Option<String>,
    pub summary: Option<String>,
    pub thumbnail_url: Option<String>,
    pub screenshots_json: String,
    pub website_url: Option<String>,
    pub primary_folder: String,
    pub folders_json: String,
    pub fingerprint: Option<i64>,
    pub folder_stat_sig: Option<String>,
    pub installed_version: Option<String>,
    pub installed_file_id: Option<i64>,
    pub latest_version: Option<String>,
    pub latest_file_id: Option<i64>,
    pub latest_download_url: Option<String>,
    pub allow_distribution: bool,
    pub release_channel: String,
    pub status: String,
    pub auto_update: bool,
    pub is_ignored: bool,
    pub last_checked_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonActivity {
    pub id: i64,
    pub installation_id: i64,
    pub installation_name: Option<String>,
    pub installed_addon_id: Option<i64>,
    pub addon_name: Option<String>,
    pub action: String,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    pub message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettingsSnapshot {
    pub curseforge_api_key: String,
    pub github_token: String,
    pub wago_api_key: String,
    pub wow_base_path: String,
    pub default_release_channel: String,
    pub close_to_tray: bool,
    pub addon_view_mode: String,
    pub show_background_art: bool,
    pub background_check_interval: String,
    pub toast_notifications: bool,
    pub start_with_windows: bool,
}

impl Default for AppSettingsSnapshot {
    fn default() -> Self {
        Self {
            curseforge_api_key: String::new(),
            github_token: String::new(),
            wago_api_key: String::new(),
            wow_base_path: DEFAULT_WOW_BASE_PATH.to_string(),
            default_release_channel: "release".to_string(),
            close_to_tray: true,
            addon_view_mode: "cards".to_string(),
            show_background_art: true,
            background_check_interval: BackgroundCheckInterval::DEFAULT.as_setting().to_string(),
            toast_notifications: true,
            start_with_windows: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Database {
    db_path: std::path::PathBuf,
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let db = Self {
            db_path: db_path.to_path_buf(),
        };
        db.migrate()?;
        Ok(db)
    }

    fn connect(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(conn)
    }

    pub fn migrate(&self) -> Result<()> {
        let conn = self.connect()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS wow_installations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                flavor TEXT NOT NULL,
                product_code TEXT NOT NULL,
                root_path TEXT NOT NULL,
                addons_path TEXT NOT NULL UNIQUE,
                game_version TEXT,
                curseforge_game_version_type_id INTEGER,
                is_sandbox INTEGER NOT NULL DEFAULT 0,
                last_scanned_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS installed_addons (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                installation_id INTEGER NOT NULL REFERENCES wow_installations(id) ON DELETE CASCADE,
                provider TEXT NOT NULL DEFAULT 'curseforge',
                external_id TEXT,
                name TEXT NOT NULL,
                slug TEXT,
                author TEXT,
                summary TEXT,
                thumbnail_url TEXT,
                screenshots_json TEXT NOT NULL DEFAULT '[]',
                website_url TEXT,
                primary_folder TEXT NOT NULL,
                folders_json TEXT NOT NULL DEFAULT '[]',
                fingerprint INTEGER,
                folder_stat_sig TEXT,
                installed_version TEXT,
                installed_file_id INTEGER,
                latest_version TEXT,
                latest_file_id INTEGER,
                latest_download_url TEXT,
                allow_distribution INTEGER NOT NULL DEFAULT 1,
                release_channel TEXT NOT NULL DEFAULT 'release',
                status TEXT NOT NULL DEFAULT 'up_to_date',
                auto_update INTEGER NOT NULL DEFAULT 0,
                is_ignored INTEGER NOT NULL DEFAULT 0,
                last_checked_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(installation_id, primary_folder)
            );
            CREATE INDEX IF NOT EXISTS idx_addons_installation ON installed_addons(installation_id);
            CREATE INDEX IF NOT EXISTS idx_addons_external_id ON installed_addons(external_id);

            CREATE TABLE IF NOT EXISTS addon_activities (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                installation_id INTEGER NOT NULL REFERENCES wow_installations(id) ON DELETE CASCADE,
                installed_addon_id INTEGER REFERENCES installed_addons(id) ON DELETE SET NULL,
                addon_name TEXT,
                action TEXT NOT NULL,
                from_version TEXT,
                to_version TEXT,
                backup_path TEXT,
                message TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_activities_installation ON addon_activities(installation_id);
            CREATE INDEX IF NOT EXISTS idx_activities_addon ON addon_activities(installed_addon_id);

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS custom_wow_paths (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                label TEXT,
                created_at TEXT NOT NULL
            );",
        )?;

        ensure_column(&conn, "installed_addons", "thumbnail_url", "TEXT")?;
        ensure_column(
            &conn,
            "installed_addons",
            "screenshots_json",
            "TEXT NOT NULL DEFAULT '[]'",
        )?;
        ensure_column(
            &conn,
            "wow_installations",
            "is_custom",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        ensure_column(&conn, "wow_installations", "custom_source_path", "TEXT")?;
        conn.execute_batch(
            "UPDATE wow_installations
                SET curseforge_game_version_type_id = 88568
              WHERE flavor = 'forever'
                AND (curseforge_game_version_type_id IS NULL OR curseforge_game_version_type_id = 73246);
             UPDATE wow_installations
                SET curseforge_game_version_type_id = 67408
              WHERE flavor = 'classic_era'
                AND (curseforge_game_version_type_id IS NULL OR curseforge_game_version_type_id = 73246);",
        )?;
        Ok(())
    }

    fn now_iso() -> String {
        Utc::now().to_rfc3339()
    }

    pub fn list_installations(&self) -> Result<Vec<WowInstallation>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, flavor, product_code, root_path, addons_path, game_version,
                    curseforge_game_version_type_id, is_sandbox, is_custom, custom_source_path,
                    last_scanned_at
             FROM wow_installations
             ORDER BY is_sandbox ASC, is_custom ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_installation)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_installation(&self, id: i64) -> Result<WowInstallation> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT id, name, flavor, product_code, root_path, addons_path, game_version,
                    curseforge_game_version_type_id, is_sandbox, is_custom, custom_source_path,
                    last_scanned_at
             FROM wow_installations WHERE id = ?1",
            [id],
            map_installation,
        )
        .optional()?
        .ok_or_else(|| DbError::NotFound(format!("installation {id}")))
    }

    pub fn upsert_installation(&self, input: &UpsertInstallation) -> Result<WowInstallation> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO wow_installations (
                name, flavor, product_code, root_path, addons_path, game_version,
                curseforge_game_version_type_id, is_sandbox, is_custom, custom_source_path,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(addons_path) DO UPDATE SET
                name = excluded.name,
                flavor = excluded.flavor,
                product_code = excluded.product_code,
                root_path = excluded.root_path,
                game_version = excluded.game_version,
                curseforge_game_version_type_id = COALESCE(
                    excluded.curseforge_game_version_type_id,
                    wow_installations.curseforge_game_version_type_id
                ),
                is_sandbox = excluded.is_sandbox,
                is_custom = excluded.is_custom,
                custom_source_path = excluded.custom_source_path,
                updated_at = excluded.updated_at",
            params![
                input.name,
                input.flavor,
                input.product_code,
                input.root_path,
                input.addons_path,
                input.game_version,
                input.curseforge_game_version_type_id,
                if input.is_sandbox { 1 } else { 0 },
                if input.is_custom { 1 } else { 0 },
                input.custom_source_path,
                now,
            ],
        )?;
        conn.query_row(
            "SELECT id, name, flavor, product_code, root_path, addons_path, game_version,
                    curseforge_game_version_type_id, is_sandbox, is_custom, custom_source_path,
                    last_scanned_at
             FROM wow_installations WHERE addons_path = ?1",
            [&input.addons_path],
            map_installation,
        )
        .map_err(Into::into)
    }

    pub fn list_custom_wow_paths(&self) -> Result<Vec<CustomWowPath>> {
        let conn = self.connect()?;
        let mut stmt = conn
            .prepare("SELECT id, path, label, created_at FROM custom_wow_paths ORDER BY id ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(CustomWowPath {
                id: row.get(0)?,
                path: row.get(1)?,
                label: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn add_custom_wow_path(&self, path: &str, label: Option<&str>) -> Result<CustomWowPath> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO custom_wow_paths (path, label, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET
                label = COALESCE(excluded.label, custom_wow_paths.label)",
            params![path, label, now],
        )?;
        conn.query_row(
            "SELECT id, path, label, created_at FROM custom_wow_paths WHERE path = ?1",
            [path],
            |row| {
                Ok(CustomWowPath {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    label: row.get(2)?,
                    created_at: row.get(3)?,
                })
            },
        )
        .map_err(Into::into)
    }

    pub fn remove_custom_wow_path(&self, path: &str) -> Result<usize> {
        let conn = self.connect()?;
        let deleted = conn.execute("DELETE FROM custom_wow_paths WHERE path = ?1", [path])?;
        Ok(deleted)
    }

    pub fn delete_installations_by_custom_source(&self, source_path: &str) -> Result<usize> {
        let conn = self.connect()?;
        let deleted = conn.execute(
            "DELETE FROM wow_installations WHERE is_custom = 1 AND custom_source_path = ?1",
            [source_path],
        )?;
        Ok(deleted)
    }

    pub fn touch_installation_scanned(&self, installation_id: i64) -> Result<()> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "UPDATE wow_installations SET last_scanned_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, installation_id],
        )?;
        Ok(())
    }

    pub fn list_addons(&self, installation_id: i64) -> Result<Vec<InstalledAddon>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT id, installation_id, provider, external_id, name, slug, author, summary,
                    thumbnail_url, screenshots_json, website_url, primary_folder, folders_json,
                    fingerprint, folder_stat_sig, installed_version, installed_file_id,
                    latest_version, latest_file_id, latest_download_url, allow_distribution,
                    release_channel, status, auto_update, is_ignored, last_checked_at
             FROM installed_addons
             WHERE installation_id = ?1
             ORDER BY
                CASE
                    WHEN is_ignored = 0 AND status = 'update_available' AND allow_distribution = 1 THEN 0
                    WHEN is_ignored = 0 AND status = 'update_available' THEN 1
                    ELSE 2
                END ASC,
                LOWER(name) ASC,
                id ASC",
        )?;
        let rows = stmt.query_map([installation_id], map_addon)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_addon(&self, addon_id: i64) -> Result<InstalledAddon> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT id, installation_id, provider, external_id, name, slug, author, summary,
                    thumbnail_url, screenshots_json, website_url, primary_folder, folders_json,
                    fingerprint, folder_stat_sig, installed_version, installed_file_id,
                    latest_version, latest_file_id, latest_download_url, allow_distribution,
                    release_channel, status, auto_update, is_ignored, last_checked_at
             FROM installed_addons WHERE id = ?1",
            [addon_id],
            map_addon,
        )
        .optional()?
        .ok_or_else(|| DbError::NotFound(format!("addon {addon_id}")))
    }

    pub fn upsert_addon(&self, input: &UpsertAddon) -> Result<InstalledAddon> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO installed_addons (
                installation_id, provider, external_id, name, slug, author, summary,
                thumbnail_url, screenshots_json, website_url, primary_folder, folders_json,
                fingerprint, folder_stat_sig, installed_version, installed_file_id,
                latest_version, latest_file_id, latest_download_url, allow_distribution,
                release_channel, status, auto_update, is_ignored, last_checked_at,
                created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16,
                ?17, ?18, ?19, ?20,
                ?21, ?22, ?23, ?24, ?25,
                ?26, ?26
             )
             ON CONFLICT(installation_id, primary_folder) DO UPDATE SET
                provider = excluded.provider,
                external_id = excluded.external_id,
                name = excluded.name,
                slug = excluded.slug,
                author = excluded.author,
                summary = excluded.summary,
                thumbnail_url = COALESCE(excluded.thumbnail_url, installed_addons.thumbnail_url),
                screenshots_json = CASE
                    WHEN excluded.screenshots_json != '[]' THEN excluded.screenshots_json
                    ELSE installed_addons.screenshots_json
                END,
                website_url = excluded.website_url,
                folders_json = excluded.folders_json,
                fingerprint = excluded.fingerprint,
                folder_stat_sig = excluded.folder_stat_sig,
                installed_version = excluded.installed_version,
                installed_file_id = excluded.installed_file_id,
                latest_version = excluded.latest_version,
                latest_file_id = excluded.latest_file_id,
                latest_download_url = excluded.latest_download_url,
                allow_distribution = excluded.allow_distribution,
                release_channel = excluded.release_channel,
                status = excluded.status,
                auto_update = excluded.auto_update,
                is_ignored = excluded.is_ignored,
                last_checked_at = excluded.last_checked_at,
                updated_at = excluded.updated_at",
            params![
                input.installation_id,
                input.provider,
                input.external_id,
                input.name,
                input.slug,
                input.author,
                input.summary,
                input.thumbnail_url,
                input.screenshots_json,
                input.website_url,
                input.primary_folder,
                input.folders_json,
                input.fingerprint,
                input.folder_stat_sig,
                input.installed_version,
                input.installed_file_id,
                input.latest_version,
                input.latest_file_id,
                input.latest_download_url,
                if input.allow_distribution { 1 } else { 0 },
                input.release_channel,
                input.status,
                if input.auto_update { 1 } else { 0 },
                if input.is_ignored { 1 } else { 0 },
                input.last_checked_at,
                now,
            ],
        )?;
        conn.query_row(
            "SELECT id, installation_id, provider, external_id, name, slug, author, summary,
                    thumbnail_url, screenshots_json, website_url, primary_folder, folders_json,
                    fingerprint, folder_stat_sig, installed_version, installed_file_id,
                    latest_version, latest_file_id, latest_download_url, allow_distribution,
                    release_channel, status, auto_update, is_ignored, last_checked_at
             FROM installed_addons
             WHERE installation_id = ?1 AND primary_folder = ?2",
            params![input.installation_id, input.primary_folder],
            map_addon,
        )
        .map_err(Into::into)
    }

    pub fn update_addon_media(
        &self,
        addon_id: i64,
        thumbnail_url: Option<&str>,
        screenshots_json: &str,
    ) -> Result<()> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "UPDATE installed_addons
             SET thumbnail_url = COALESCE(?1, thumbnail_url),
                 screenshots_json = ?2,
                 updated_at = ?3
             WHERE id = ?4",
            params![thumbnail_url, screenshots_json, now, addon_id],
        )?;
        Ok(())
    }

    pub fn prune_stale_addons(
        &self,
        installation_id: i64,
        active_primary_folders: &[String],
    ) -> Result<()> {
        let conn = self.connect()?;
        let existing = self.list_addons(installation_id)?;
        let active: HashSet<&str> = active_primary_folders.iter().map(String::as_str).collect();
        for addon in existing {
            if !active.contains(addon.primary_folder.as_str()) {
                conn.execute("DELETE FROM installed_addons WHERE id = ?1", [addon.id])?;
            }
        }
        Ok(())
    }

    pub fn update_addon_preferences(
        &self,
        addon_id: i64,
        release_channel: &str,
        auto_update: bool,
        is_ignored: bool,
        status: &str,
    ) -> Result<InstalledAddon> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "UPDATE installed_addons
             SET release_channel = ?1, auto_update = ?2, is_ignored = ?3, status = ?4, updated_at = ?5
             WHERE id = ?6",
            params![
                release_channel,
                if auto_update { 1 } else { 0 },
                if is_ignored { 1 } else { 0 },
                status,
                now,
                addon_id
            ],
        )?;
        self.get_addon(addon_id)
    }

    pub fn delete_addon(&self, addon_id: i64) -> Result<()> {
        let conn = self.connect()?;
        conn.execute("DELETE FROM installed_addons WHERE id = ?1", [addon_id])?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_activity(
        &self,
        installation_id: i64,
        installed_addon_id: Option<i64>,
        addon_name: Option<&str>,
        action: &str,
        from_version: Option<&str>,
        to_version: Option<&str>,
        message: Option<&str>,
    ) -> Result<()> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO addon_activities (
                installation_id, installed_addon_id, addon_name, action,
                from_version, to_version, backup_path, message, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8)",
            params![
                installation_id,
                installed_addon_id,
                addon_name,
                action,
                from_version,
                to_version,
                message,
                now,
            ],
        )?;
        Ok(())
    }

    pub fn list_activities(&self, limit: usize) -> Result<Vec<AddonActivity>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT a.id, a.installation_id, i.name, a.installed_addon_id, a.addon_name,
                    a.action, a.from_version, a.to_version, a.message, a.created_at
             FROM addon_activities a
             LEFT JOIN wow_installations i ON i.id = a.installation_id
             ORDER BY a.id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], map_activity)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn list_addon_activities(&self, addon_id: i64, limit: usize) -> Result<Vec<AddonActivity>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT a.id, a.installation_id, i.name, a.installed_addon_id, a.addon_name,
                    a.action, a.from_version, a.to_version, a.message, a.created_at
             FROM addon_activities a
             LEFT JOIN wow_installations i ON i.id = a.installation_id
             WHERE a.installed_addon_id = ?1
             ORDER BY a.id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![addon_id, limit as i64], map_activity)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.connect()?;
        let val: Option<Option<String>> = conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(val.flatten())
    }

    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<()> {
        let conn = self.connect()?;
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO app_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now],
        )?;
        Ok(())
    }

    pub fn load_settings(&self) -> Result<AppSettingsSnapshot> {
        let api_key = self
            .get_setting(SETTING_CURSEFORGE_API_KEY)?
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("CURSEFORGE_API_KEY").ok())
            .unwrap_or_default();

        let github_token = self
            .get_setting(SETTING_GITHUB_TOKEN)?
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("GITHUB_TOKEN").ok())
            .unwrap_or_default();

        let wago_api_key = self
            .get_setting(SETTING_WAGO_API_KEY)?
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("WAGO_API_KEY").ok())
            .unwrap_or_default();

        let wow_base_path = self
            .get_setting(SETTING_WOW_BASE_PATH)?
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_WOW_BASE_PATH.to_string());

        let default_release_channel = self
            .get_setting(SETTING_DEFAULT_CHANNEL)?
            .filter(|v| matches!(v.as_str(), "release" | "beta" | "alpha"))
            .unwrap_or_else(|| "release".to_string());

        let close_to_tray = parse_bool_setting(self.get_setting(SETTING_CLOSE_TO_TRAY)?, true);

        let addon_view_mode = self
            .get_setting(SETTING_VIEW_MODE)?
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| matches!(v.as_str(), "cards" | "rows"))
            .unwrap_or_else(|| "cards".to_string());

        let show_background_art = parse_bool_setting(self.get_setting(SETTING_SHOW_BG_ART)?, true);

        let background_check_interval = BackgroundCheckInterval::from_setting(
            self.get_setting(SETTING_BACKGROUND_CHECK_INTERVAL)?
                .as_deref()
                .unwrap_or(""),
        )
        .as_setting()
        .to_string();

        let toast_notifications =
            parse_bool_setting(self.get_setting(SETTING_TOAST_NOTIFICATIONS)?, true);

        let start_with_windows =
            parse_bool_setting(self.get_setting(SETTING_START_WITH_WINDOWS)?, false);

        Ok(AppSettingsSnapshot {
            curseforge_api_key: api_key,
            github_token,
            wago_api_key,
            wow_base_path,
            default_release_channel,
            close_to_tray,
            addon_view_mode,
            show_background_art,
            background_check_interval,
            toast_notifications,
            start_with_windows,
        })
    }
}

fn ensure_column(conn: &Connection, table: &str, column: &str, column_def: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let existing: HashSet<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<_, _>>()?;
    if !existing.contains(column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {column_def}"),
            [],
        )?;
    }
    Ok(())
}

fn map_installation(row: &rusqlite::Row<'_>) -> rusqlite::Result<WowInstallation> {
    Ok(WowInstallation {
        id: row.get(0)?,
        name: row.get(1)?,
        flavor: row.get(2)?,
        product_code: row.get(3)?,
        root_path: row.get(4)?,
        addons_path: row.get(5)?,
        game_version: row.get(6)?,
        curseforge_game_version_type_id: row.get(7)?,
        is_sandbox: row.get::<_, i64>(8)? != 0,
        is_custom: row.get::<_, i64>(9)? != 0,
        custom_source_path: row.get(10)?,
        last_scanned_at: row.get(11)?,
    })
}

fn map_addon(row: &rusqlite::Row<'_>) -> rusqlite::Result<InstalledAddon> {
    Ok(InstalledAddon {
        id: row.get(0)?,
        installation_id: row.get(1)?,
        provider: row.get(2)?,
        external_id: row.get(3)?,
        name: row.get(4)?,
        slug: row.get(5)?,
        author: row.get(6)?,
        summary: row.get(7)?,
        thumbnail_url: row.get(8)?,
        screenshots_json: row.get(9)?,
        website_url: row.get(10)?,
        primary_folder: row.get(11)?,
        folders_json: row.get(12)?,
        fingerprint: row.get(13)?,
        folder_stat_sig: row.get(14)?,
        installed_version: row.get(15)?,
        installed_file_id: row.get(16)?,
        latest_version: row.get(17)?,
        latest_file_id: row.get(18)?,
        latest_download_url: row.get(19)?,
        allow_distribution: row.get::<_, i64>(20)? != 0,
        release_channel: row.get(21)?,
        status: row.get(22)?,
        auto_update: row.get::<_, i64>(23)? != 0,
        is_ignored: row.get::<_, i64>(24)? != 0,
        last_checked_at: row.get(25)?,
    })
}

fn map_activity(row: &rusqlite::Row<'_>) -> rusqlite::Result<AddonActivity> {
    Ok(AddonActivity {
        id: row.get(0)?,
        installation_id: row.get(1)?,
        installation_name: row.get(2)?,
        installed_addon_id: row.get(3)?,
        addon_name: row.get(4)?,
        action: row.get(5)?,
        from_version: row.get(6)?,
        to_version: row.get(7)?,
        message: row.get(8)?,
        created_at: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static DB_COUNTER: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn sqlite_crud_and_settings_work() {
        let id = DB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("wowrust_db_test_{}_{id}", std::process::id()));
        let db = Database::open(&dir.join("wowrust.db")).expect("open db");

        db.set_setting(SETTING_CURSEFORGE_API_KEY, Some("test-key-123"))
            .unwrap();
        db.set_setting(SETTING_CLOSE_TO_TRAY, Some("false"))
            .unwrap();
        let settings = db.load_settings().unwrap();
        assert_eq!(settings.curseforge_api_key, "test-key-123");
        assert!(!settings.close_to_tray);
        assert_eq!(
            settings.background_check_interval,
            BackgroundCheckInterval::DEFAULT.as_setting()
        );
        assert!(settings.toast_notifications);
        assert!(!settings.start_with_windows);

        db.set_setting(SETTING_BACKGROUND_CHECK_INTERVAL, Some("off"))
            .unwrap();
        db.set_setting(SETTING_TOAST_NOTIFICATIONS, Some("false"))
            .unwrap();
        db.set_setting(SETTING_START_WITH_WINDOWS, Some("true"))
            .unwrap();
        let settings = db.load_settings().unwrap();
        assert_eq!(settings.background_check_interval, "off");
        assert!(!settings.toast_notifications);
        assert!(settings.start_with_windows);

        let inst = db
            .upsert_installation(&UpsertInstallation {
                name: "Retail".to_string(),
                flavor: "retail".to_string(),
                product_code: "wow".to_string(),
                root_path: r"C:\WoW\_retail_".to_string(),
                addons_path: r"C:\WoW\_retail_\Interface\AddOns".to_string(),
                game_version: Some("12.1.7.71423".to_string()),
                curseforge_game_version_type_id: Some(517),
                is_sandbox: false,
                is_custom: false,
                custom_source_path: None,
            })
            .unwrap();

        let addon = db
            .upsert_addon(&UpsertAddon {
                installation_id: inst.id,
                provider: "curseforge".to_string(),
                external_id: Some("6273".to_string()),
                name: "BugSack".to_string(),
                slug: Some("bugsack".to_string()),
                author: Some("Funkeh".to_string()),
                summary: Some("Error sack".to_string()),
                thumbnail_url: Some("https://example.com/icon.png".to_string()),
                screenshots_json: r#"[{"id":1,"title":"Main","description":"","thumbnail_url":null,"url":"https://example.com/s1.png"}]"#.to_string(),
                website_url: None,
                primary_folder: "BugSack".to_string(),
                folders_json: r#"["BugSack"]"#.to_string(),
                fingerprint: Some(215488954),
                folder_stat_sig: Some("1:2:3".to_string()),
                installed_version: Some("v12.1.12".to_string()),
                installed_file_id: Some(10216370),
                latest_version: Some("v12.1.12".to_string()),
                latest_file_id: Some(10216370),
                latest_download_url: None,
                allow_distribution: true,
                release_channel: "release".to_string(),
                status: "up_to_date".to_string(),
                auto_update: false,
                is_ignored: false,
                last_checked_at: None,
            })
            .unwrap();

        assert_eq!(addon.folders(), vec!["BugSack"]);
        assert_eq!(addon.screenshots().len(), 1);
        assert_eq!(
            addon.thumbnail_url.as_deref(),
            Some("https://example.com/icon.png")
        );
        db.record_activity(
            inst.id,
            Some(addon.id),
            Some("BugSack"),
            "scan",
            None,
            Some("v12.1.12"),
            Some("Scanned"),
        )
        .unwrap();
        assert_eq!(db.list_activities(10).unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v010_installed_addons_table_without_media_columns() {
        let id = DB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("wowrust_db_mig_{}_{id}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("wowrust.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE wow_installations (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL, flavor TEXT NOT NULL, product_code TEXT NOT NULL,
                    root_path TEXT NOT NULL, addons_path TEXT NOT NULL UNIQUE,
                    game_version TEXT, curseforge_game_version_type_id INTEGER,
                    is_sandbox INTEGER NOT NULL DEFAULT 0, last_scanned_at TEXT,
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
                );
                CREATE TABLE installed_addons (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    installation_id INTEGER NOT NULL,
                    provider TEXT NOT NULL DEFAULT 'curseforge',
                    external_id TEXT, name TEXT NOT NULL, slug TEXT, author TEXT, summary TEXT,
                    website_url TEXT, primary_folder TEXT NOT NULL,
                    folders_json TEXT NOT NULL DEFAULT '[]', fingerprint INTEGER,
                    folder_stat_sig TEXT, installed_version TEXT, installed_file_id INTEGER,
                    latest_version TEXT, latest_file_id INTEGER, latest_download_url TEXT,
                    allow_distribution INTEGER NOT NULL DEFAULT 1,
                    release_channel TEXT NOT NULL DEFAULT 'release',
                    status TEXT NOT NULL DEFAULT 'up_to_date',
                    auto_update INTEGER NOT NULL DEFAULT 0, is_ignored INTEGER NOT NULL DEFAULT 0,
                    last_checked_at TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                    UNIQUE(installation_id, primary_folder)
                );",
            )
            .unwrap();
        }

        let db = Database::open(&db_path).expect("upgrade legacy schema");
        assert!(db.list_installations().unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_addons_orders_updatable_addons_first() {
        let id = DB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("wowrust_db_sort_{}_{id}", std::process::id()));
        let db = Database::open(&dir.join("wowrust.db")).expect("open db");

        let inst = db
            .upsert_installation(&UpsertInstallation {
                name: "Retail".to_string(),
                flavor: "retail".to_string(),
                product_code: "wow".to_string(),
                root_path: r"C:\WoW\_retail_".to_string(),
                addons_path: r"C:\WoW\_retail_\Interface\AddOns".to_string(),
                game_version: Some("12.1.7.71423".to_string()),
                curseforge_game_version_type_id: Some(517),
                is_sandbox: false,
                is_custom: false,
                custom_source_path: None,
            })
            .unwrap();

        let mk = |folder: &str, name: &str, status: &str, allow_dist: bool, is_ignored: bool| {
            UpsertAddon {
                installation_id: inst.id,
                provider: "curseforge".to_string(),
                external_id: Some(folder.to_string()),
                name: name.to_string(),
                slug: None,
                author: None,
                summary: None,
                thumbnail_url: None,
                screenshots_json: "[]".to_string(),
                website_url: None,
                primary_folder: folder.to_string(),
                folders_json: format!(r#"["{folder}"]"#),
                fingerprint: None,
                folder_stat_sig: None,
                installed_version: Some("1.0".to_string()),
                installed_file_id: Some(1),
                latest_version: Some("2.0".to_string()),
                latest_file_id: Some(2),
                latest_download_url: None,
                allow_distribution: allow_dist,
                release_channel: "release".to_string(),
                status: status.to_string(),
                auto_update: false,
                is_ignored,
                last_checked_at: None,
            }
        };

        db.upsert_addon(&mk("AlphaClean", "AlphaClean", "up_to_date", true, false))
            .unwrap();
        db.upsert_addon(&mk(
            "IgnoredUpd",
            "IgnoredUpd",
            "update_available",
            true,
            true,
        ))
        .unwrap();
        db.upsert_addon(&mk(
            "ManualUpd",
            "ManualUpd",
            "update_available",
            false,
            false,
        ))
        .unwrap();
        db.upsert_addon(&mk("ZetaUpd", "ZetaUpd", "update_available", true, false))
            .unwrap();

        let names: Vec<String> = db
            .list_addons(inst.id)
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(
            names,
            vec!["ZetaUpd", "ManualUpd", "AlphaClean", "IgnoredUpd"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_wow_paths_crud_and_cascade_cleanup() {
        let id = DB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("wowrust_db_custom_{}_{id}", std::process::id()));
        let db = Database::open(&dir.join("wowrust.db")).expect("open db");

        let added = db
            .add_custom_wow_path(r"D:\PrivateWoW", Some("Private WoW"))
            .unwrap();
        assert_eq!(added.path, r"D:\PrivateWoW");
        assert_eq!(added.label.as_deref(), Some("Private WoW"));
        assert_eq!(db.list_custom_wow_paths().unwrap().len(), 1);

        db.upsert_installation(&UpsertInstallation {
            name: "Private WoW".to_string(),
            flavor: "custom".to_string(),
            product_code: "custom".to_string(),
            root_path: r"D:\PrivateWoW".to_string(),
            addons_path: r"D:\PrivateWoW\Interface\AddOns".to_string(),
            game_version: None,
            curseforge_game_version_type_id: None,
            is_sandbox: false,
            is_custom: true,
            custom_source_path: Some(r"D:\PrivateWoW".to_string()),
        })
        .unwrap();
        assert_eq!(db.list_installations().unwrap().len(), 1);
        assert!(db.list_installations().unwrap()[0].is_custom);

        let removed = db
            .delete_installations_by_custom_source(r"D:\PrivateWoW")
            .unwrap();
        assert_eq!(removed, 1);
        assert_eq!(db.remove_custom_wow_path(r"D:\PrivateWoW").unwrap(), 1);
        assert!(db.list_custom_wow_paths().unwrap().is_empty());
        assert!(db.list_installations().unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn background_check_interval_parses_and_defaults_to_four_hours() {
        assert_eq!(
            BackgroundCheckInterval::from_setting(""),
            BackgroundCheckInterval::FourHours
        );
        assert_eq!(
            BackgroundCheckInterval::from_setting("bogus"),
            BackgroundCheckInterval::FourHours
        );
        assert_eq!(
            BackgroundCheckInterval::from_setting("off").duration(),
            None
        );
        assert_eq!(
            BackgroundCheckInterval::from_setting("1h").duration(),
            Some(Duration::from_secs(3600))
        );
        assert_eq!(
            BackgroundCheckInterval::FourHours.duration(),
            Some(Duration::from_secs(4 * 3600))
        );
        assert_eq!(BackgroundCheckInterval::FourHours.label(), "Every 4 hours");
        assert_eq!(BackgroundCheckInterval::Off.to_string(), "Off");
    }
}
