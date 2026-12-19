//! World of Warcraft local client detection, `.toc` parsing,
//! CurseForge MurmurHash2 fingerprinting, and safe atomic addon installation.

pub mod client_icon;
pub mod detector;
pub mod fingerprint;
pub mod installer;
pub mod process;
pub mod toc;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WowError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Zip archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Invalid or unsafe archive: {0}")]
    InvalidArchive(String),
    #[error("Invalid path: {0}")]
    InvalidPath(String),
    #[error("File or folder is locked: {0}")]
    LockedFile(String),
    #[error("Parse error: {0}")]
    Parse(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Background task error: {0}")]
    TaskJoin(String),
}

pub type Result<T> = std::result::Result<T, WowError>;
