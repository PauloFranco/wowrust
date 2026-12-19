//! Thread-safe rolling file logger and panic hook for release diagnostics.

use std::backtrace::Backtrace;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{Local, NaiveDate, SecondsFormat};

/// Default maximum size per log file before rotating within the same day (5 MiB).
pub const DEFAULT_MAX_LOG_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// Default maximum number of `wowrust-*.log` files retained in the logs directory.
pub const DEFAULT_MAX_LOG_FILES: usize = 10;

const LOG_FILE_PREFIX: &str = "wowrust-";
const LOG_FILE_SUFFIX: &str = ".log";

static GLOBAL_LOGGER: OnceLock<Mutex<RollingFileLogger>> = OnceLock::new();
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// Rolling file logger that writes timestamped lines to `wowrust-YYYY-MM-DD.log`,
/// rotates by size within the same day (`wowrust-YYYY-MM-DD.N.log`), and prunes
/// older log files beyond `max_files`.
pub struct RollingFileLogger {
    logs_dir: PathBuf,
    max_bytes: u64,
    max_files: usize,
    current_date: NaiveDate,
    current_size: u64,
    file: Option<File>,
}

impl RollingFileLogger {
    pub fn new(logs_dir: PathBuf, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        let today = Local::now().date_naive();
        Self::new_at_date(logs_dir, max_bytes, max_files, today)
    }

    pub fn new_at_date(
        logs_dir: PathBuf,
        max_bytes: u64,
        max_files: usize,
        date: NaiveDate,
    ) -> io::Result<Self> {
        fs::create_dir_all(&logs_dir)?;
        let mut logger = Self {
            logs_dir,
            max_bytes: max_bytes.max(128),
            max_files: max_files.max(1),
            current_date: date,
            current_size: 0,
            file: None,
        };
        logger.open_for_date(date)?;
        logger.prune_old_logs();
        Ok(logger)
    }

    pub fn active_log_path(&self) -> PathBuf {
        Self::active_path_for(&self.logs_dir, self.current_date)
    }

    fn active_path_for(logs_dir: &Path, date: NaiveDate) -> PathBuf {
        logs_dir.join(format!(
            "{LOG_FILE_PREFIX}{}{LOG_FILE_SUFFIX}",
            date.format("%Y-%m-%d")
        ))
    }

    fn open_for_date(&mut self, date: NaiveDate) -> io::Result<()> {
        fs::create_dir_all(&self.logs_dir)?;
        let path = Self::active_path_for(&self.logs_dir, date);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        self.current_date = date;
        self.current_size = size;
        self.file = Some(file);
        Ok(())
    }

    fn rotate_current_file(&mut self) -> io::Result<()> {
        if let Some(mut f) = self.file.take() {
            let _ = f.flush();
        }
        let active = self.active_log_path();
        if active.exists() {
            let archive_path = self.next_archive_path(self.current_date);
            fs::rename(&active, &archive_path)?;
        }
        self.open_for_date(self.current_date)?;
        self.prune_old_logs();
        Ok(())
    }

    fn next_archive_path(&self, date: NaiveDate) -> PathBuf {
        let date_str = date.format("%Y-%m-%d").to_string();
        let mut max_seq: u64 = 0;
        if let Ok(entries) = fs::read_dir(&self.logs_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if let Some(parsed) = parse_log_filename(&name_str)
                    && parsed.date == date_str
                    && !parsed.is_active
                {
                    max_seq = max_seq.max(parsed.seq);
                }
            }
        }
        let next_seq = max_seq + 1;
        self.logs_dir.join(format!(
            "{LOG_FILE_PREFIX}{date_str}.{next_seq}{LOG_FILE_SUFFIX}"
        ))
    }

    fn prune_old_logs(&self) {
        let active_name = self
            .active_log_path()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());

        let Ok(entries) = fs::read_dir(&self.logs_dir) else {
            return;
        };

        let mut logs: Vec<(ParsedLogName, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if let Some(parsed) = parse_log_filename(&name_str) {
                logs.push((parsed, path));
            }
        }

        if logs.len() <= self.max_files {
            return;
        }

        // Oldest first: earlier date, then rotated archives before active file,
        // then lower rotation sequence number.
        logs.sort_by(|(a, _), (b, _)| {
            a.date
                .cmp(&b.date)
                .then_with(|| a.is_active.cmp(&b.is_active))
                .then_with(|| a.seq.cmp(&b.seq))
        });

        let to_remove = logs.len().saturating_sub(self.max_files);
        let mut removed = 0usize;
        for (_, path) in logs {
            if removed >= to_remove {
                break;
            }
            if active_name.as_deref() == path.file_name().and_then(|n| n.to_str()) {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }

    pub fn write(&mut self, level: LogLevel, target: &str, message: &str) -> io::Result<()> {
        let now = Local::now();
        let timestamp = now.to_rfc3339_opts(SecondsFormat::Millis, false);
        self.write_at(now.date_naive(), &timestamp, level, target, message)
    }

    pub fn write_at(
        &mut self,
        date: NaiveDate,
        timestamp: &str,
        level: LogLevel,
        target: &str,
        message: &str,
    ) -> io::Result<()> {
        let line = format!("{timestamp} [{}] [{target}] {message}\n", level.as_str());
        let line_len = line.len() as u64;

        if date != self.current_date || self.file.is_none() {
            if let Some(mut f) = self.file.take() {
                let _ = f.flush();
            }
            self.open_for_date(date)?;
            self.prune_old_logs();
        }

        if self.current_size > 0 && self.current_size.saturating_add(line_len) > self.max_bytes {
            self.rotate_current_file()?;
        }

        if let Some(ref mut file) = self.file {
            file.write_all(line.as_bytes())?;
            file.flush()?;
            self.current_size = self.current_size.saturating_add(line_len);
        }

        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if let Some(ref mut file) = self.file {
            file.flush()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedLogName {
    date: String,
    is_active: bool,
    seq: u64,
}

fn parse_log_filename(name: &str) -> Option<ParsedLogName> {
    let inner = name
        .strip_prefix(LOG_FILE_PREFIX)?
        .strip_suffix(LOG_FILE_SUFFIX)?;
    if inner.len() == 10 && NaiveDate::parse_from_str(inner, "%Y-%m-%d").is_ok() {
        return Some(ParsedLogName {
            date: inner.to_string(),
            is_active: true,
            seq: 0,
        });
    }
    let (date_part, seq_part) = inner.split_once('.')?;
    if date_part.len() != 10 || NaiveDate::parse_from_str(date_part, "%Y-%m-%d").is_err() {
        return None;
    }
    let seq = seq_part.parse::<u64>().ok()?;
    Some(ParsedLogName {
        date: date_part.to_string(),
        is_active: false,
        seq,
    })
}

/// Initializes the global rolling file logger. Calling more than once is a no-op.
pub fn init(logs_dir: &Path) -> io::Result<()> {
    if GLOBAL_LOGGER.get().is_some() {
        return Ok(());
    }
    let logger = RollingFileLogger::new(
        logs_dir.to_path_buf(),
        DEFAULT_MAX_LOG_FILE_BYTES,
        DEFAULT_MAX_LOG_FILES,
    )?;
    let _ = GLOBAL_LOGGER.set(Mutex::new(logger));
    Ok(())
}

/// Installs a global panic hook that writes the panic payload, location, thread name,
/// and forced backtrace into the rolling log file and flushes before exit/abort.
pub fn install_panic_hook() {
    if PANIC_HOOK_INSTALLED.set(()).is_err() {
        return;
    }
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>");
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic payload>".to_string()
        };
        let location = panic_info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "<unknown location>".to_string());
        let backtrace = Backtrace::force_capture();

        let msg = format!(
            "PANIC on thread '{thread_name}' at {location}: {payload}\nBacktrace:\n{backtrace}"
        );
        log(LogLevel::Error, "panic", &msg);
        flush();

        prev_hook(panic_info);
    }));
}

pub fn log(level: LogLevel, target: &str, message: &str) {
    if let Some(mutex) = GLOBAL_LOGGER.get()
        && let Ok(mut logger) = mutex.lock()
    {
        let _ = logger.write(level, target, message);
    }
}

pub fn info(target: &str, message: impl AsRef<str>) {
    log(LogLevel::Info, target, message.as_ref());
}

pub fn warn(target: &str, message: impl AsRef<str>) {
    log(LogLevel::Warn, target, message.as_ref());
}

pub fn error(target: &str, message: impl AsRef<str>) {
    log(LogLevel::Error, target, message.as_ref());
}

pub fn flush() {
    if let Some(mutex) = GLOBAL_LOGGER.get()
        && let Ok(mut logger) = mutex.lock()
    {
        let _ = logger.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static LOG_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(prefix: &str) -> Self {
            let id = LOG_TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("wowrust_log_{prefix}_{}_{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp log dir");
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn log_filenames(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn creates_and_writes_timestamped_lines() {
        let tmp = TestDir::new("write");
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let mut logger = RollingFileLogger::new_at_date(tmp.0.clone(), 4096, 5, date).unwrap();

        logger
            .write_at(
                date,
                "2026-12-19T12:00:00.000-03:00",
                LogLevel::Info,
                "app",
                "started",
            )
            .unwrap();
        logger
            .write_at(
                date,
                "2026-12-19T12:00:01.000-03:00",
                LogLevel::Warn,
                "scan",
                "warning",
            )
            .unwrap();
        logger
            .write_at(
                date,
                "2026-12-19T12:00:02.000-03:00",
                LogLevel::Error,
                "io",
                "failed",
            )
            .unwrap();
        logger.flush().unwrap();

        let content = fs::read_to_string(tmp.0.join("wowrust-2026-12-19.log")).unwrap();
        assert!(content.contains("[INFO] [app] started"));
        assert!(content.contains("[WARN] [scan] warning"));
        assert!(content.contains("[ERROR] [io] failed"));
    }

    #[test]
    fn rotates_by_size_and_prunes_oldest_files() {
        let tmp = TestDir::new("rotate");
        let date = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let mut logger = RollingFileLogger::new_at_date(tmp.0.clone(), 160, 3, date).unwrap();

        let payload = "x".repeat(70);
        for i in 0..8 {
            logger
                .write_at(
                    date,
                    "2026-12-19T12:00:00.000Z",
                    LogLevel::Info,
                    "rot",
                    &format!("entry-{i}-{payload}"),
                )
                .unwrap();
        }
        logger.flush().unwrap();

        let files = log_filenames(&tmp.0);
        assert_eq!(files.len(), 3, "expected at most 3 files, got {files:?}");
        assert!(files.contains(&"wowrust-2026-12-19.log".to_string()));
        let active_content = fs::read_to_string(tmp.0.join("wowrust-2026-12-19.log")).unwrap();
        assert!(active_content.contains("entry-7-"));
    }

    #[test]
    fn rotates_across_days_and_prunes_oldest_dates() {
        let tmp = TestDir::new("daily");
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let mut logger = RollingFileLogger::new_at_date(tmp.0.clone(), 4096, 3, d1).unwrap();

        for offset in 0..5 {
            let d = d1 + chrono::Duration::days(offset);
            logger
                .write_at(d, "ts", LogLevel::Info, "day", &format!("day-{offset}"))
                .unwrap();
        }
        logger.flush().unwrap();

        let files = log_filenames(&tmp.0);
        assert_eq!(
            files,
            vec![
                "wowrust-2026-12-17.log",
                "wowrust-2026-12-18.log",
                "wowrust-2026-12-19.log",
            ]
        );
    }

    #[test]
    fn parses_log_filenames_accurately() {
        assert_eq!(
            parse_log_filename("wowrust-2026-12-19.log"),
            Some(ParsedLogName {
                date: "2026-12-19".to_string(),
                is_active: true,
                seq: 0,
            })
        );
        assert_eq!(
            parse_log_filename("wowrust-2026-12-19.3.log"),
            Some(ParsedLogName {
                date: "2026-12-19".to_string(),
                is_active: false,
                seq: 3,
            })
        );
        assert_eq!(parse_log_filename("unrelated.log"), None);
        assert_eq!(parse_log_filename("wowrust-bad-date.log"), None);
    }
}
