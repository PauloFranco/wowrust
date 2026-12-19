//! Per-user "Start with Windows" via HKCU Run (no admin / HKLM).

use std::path::{Path, PathBuf};

use thiserror::Error;

pub const VALUE_NAME: &str = "WowRust";
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const MINIMIZED_FLAG: &str = "--minimized";

#[derive(Debug, Error)]
pub enum AutostartError {
    #[error("Could not determine the WowRust executable path: {0}")]
    CurrentExe(std::io::Error),
    #[cfg(not(windows))]
    #[error("Start with Windows is only available on Windows.")]
    UnsupportedPlatform,
    #[error("Windows registry error ({operation}): {detail}")]
    Registry { operation: String, detail: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartCommand {
    pub executable: PathBuf,
    pub minimized: bool,
}

/// Quotes an executable path for a Windows command line (always quoted).
pub fn quote_exe_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let escaped = raw.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

/// Builds the HKCU Run command: `"C:\...\WowRust.exe" --minimized`.
pub fn format_command_line(exe: &Path, minimized: bool) -> String {
    let quoted = quote_exe_path(exe);
    if minimized {
        format!("{quoted} {MINIMIZED_FLAG}")
    } else {
        quoted
    }
}

/// Splits a Windows-style command line into argv tokens (quote-aware, no registry I/O).
pub fn split_command_line(value: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = value.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '"' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            }
            '"' => {
                in_quotes = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
                while chars.peek().is_some_and(|next| next.is_whitespace()) {
                    chars.next();
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Parses a Run value produced by [`format_command_line`].
pub fn parse_command_line(value: &str) -> Option<AutostartCommand> {
    let args = split_command_line(value);
    let executable = args.first().filter(|s| !s.is_empty()).map(PathBuf::from)?;
    let minimized = args
        .iter()
        .skip(1)
        .any(|arg| arg.eq_ignore_ascii_case(MINIMIZED_FLAG));
    Some(AutostartCommand {
        executable,
        minimized,
    })
}

pub fn is_enabled() -> bool {
    match read_run_value() {
        Ok(Some(value)) => parse_command_line(&value).is_some(),
        _ => false,
    }
}

pub fn enable() -> Result<(), AutostartError> {
    let exe = std::env::current_exe().map_err(AutostartError::CurrentExe)?;
    let command = format_command_line(&exe, true);
    write_run_value(&command)
}

pub fn disable() -> Result<(), AutostartError> {
    delete_run_value()
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn win32_error_message(code: u32) -> String {
    format!("Win32 error {code}")
}

#[cfg(windows)]
fn open_run_key(write: bool) -> Result<windows_sys::Win32::System::Registry::HKEY, AutostartError> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, RegCloseKey,
        RegCreateKeyExW, RegOpenKeyExW,
    };

    let subkey = to_wide(RUN_SUBKEY);
    let mut hkey: HKEY = std::ptr::null_mut();
    if write {
        let mut disposition = 0u32;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                &mut disposition,
            )
        };
        if status != ERROR_SUCCESS {
            if !hkey.is_null() {
                unsafe {
                    RegCloseKey(hkey);
                }
            }
            return Err(AutostartError::Registry {
                operation: "open HKCU Run key".to_string(),
                detail: win32_error_message(status),
            });
        }
        return Ok(hkey);
    }

    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status == ERROR_FILE_NOT_FOUND {
        return Err(AutostartError::Registry {
            operation: "open HKCU Run key".to_string(),
            detail: "not found".to_string(),
        });
    }
    if status != ERROR_SUCCESS {
        return Err(AutostartError::Registry {
            operation: "open HKCU Run key".to_string(),
            detail: win32_error_message(status),
        });
    }
    Ok(hkey)
}

#[cfg(windows)]
fn read_run_value() -> Result<Option<String>, AutostartError> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{REG_SZ, RegCloseKey, RegQueryValueExW};

    let hkey = match open_run_key(false) {
        Ok(key) => key,
        Err(_) => return Ok(None),
    };
    let name = to_wide(VALUE_NAME);
    let mut data_type = 0u32;
    let mut size = 0u32;
    let query = unsafe {
        RegQueryValueExW(
            hkey,
            name.as_ptr(),
            std::ptr::null(),
            &mut data_type,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if query == ERROR_FILE_NOT_FOUND {
        unsafe {
            RegCloseKey(hkey);
        }
        return Ok(None);
    }
    if query != ERROR_SUCCESS {
        unsafe {
            RegCloseKey(hkey);
        }
        return Err(AutostartError::Registry {
            operation: "query WowRust Run value size".to_string(),
            detail: win32_error_message(query),
        });
    }
    if size == 0 {
        unsafe {
            RegCloseKey(hkey);
        }
        return Ok(None);
    }

    let mut bytes = vec![0u8; size as usize];
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            name.as_ptr(),
            std::ptr::null(),
            &mut data_type,
            bytes.as_mut_ptr(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(AutostartError::Registry {
            operation: "query WowRust Run value".to_string(),
            detail: win32_error_message(status),
        });
    }
    if data_type != REG_SZ {
        return Err(AutostartError::Registry {
            operation: "query WowRust Run value".to_string(),
            detail: format!("unexpected registry type {data_type}"),
        });
    }

    let u16_len = (size as usize) / 2;
    let mut wide = Vec::with_capacity(u16_len);
    let (chunks, _) = bytes.as_chunks::<2>();
    for chunk in chunks.iter().take(u16_len) {
        wide.push(u16::from_le_bytes(*chunk));
    }
    while wide.last().copied() == Some(0) {
        wide.pop();
    }
    Ok(Some(String::from_utf16_lossy(&wide)))
}

#[cfg(windows)]
fn write_run_value(command: &str) -> Result<(), AutostartError> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{REG_SZ, RegCloseKey, RegSetValueExW};

    let hkey = open_run_key(true)?;
    let name = to_wide(VALUE_NAME);
    let data: Vec<u8> = command
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let status = unsafe {
        RegSetValueExW(
            hkey,
            name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr(),
            data.len() as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if status != ERROR_SUCCESS {
        return Err(AutostartError::Registry {
            operation: "set WowRust Run value".to_string(),
            detail: win32_error_message(status),
        });
    }
    Ok(())
}

#[cfg(windows)]
fn delete_run_value() -> Result<(), AutostartError> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegDeleteValueW};

    let hkey = open_run_key(true)?;
    let name = to_wide(VALUE_NAME);
    let status = unsafe { RegDeleteValueW(hkey, name.as_ptr()) };
    unsafe {
        RegCloseKey(hkey);
    }
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(AutostartError::Registry {
            operation: "delete WowRust Run value".to_string(),
            detail: win32_error_message(status),
        })
    }
}

#[cfg(not(windows))]
fn read_run_value() -> Result<Option<String>, AutostartError> {
    Ok(None)
}

#[cfg(not(windows))]
fn write_run_value(_command: &str) -> Result<(), AutostartError> {
    Err(AutostartError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn delete_run_value() -> Result<(), AutostartError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_paths_with_spaces_and_optional_minimized_flag() {
        let exe = Path::new(r"C:\Program Files\WowRust\WowRust.exe");
        assert_eq!(
            quote_exe_path(exe),
            r#""C:\Program Files\WowRust\WowRust.exe""#
        );
        assert_eq!(
            format_command_line(exe, true),
            r#""C:\Program Files\WowRust\WowRust.exe" --minimized"#
        );
        assert_eq!(
            format_command_line(exe, false),
            r#""C:\Program Files\WowRust\WowRust.exe""#
        );
    }

    #[test]
    fn parses_quoted_command_lines_round_trip() {
        let exe = Path::new(r"C:\Users\Pauli\AppData\Local\Programs\WowRust\WowRust.exe");
        let command = format_command_line(exe, true);
        let parsed = parse_command_line(&command).expect("parse quoted command");
        assert_eq!(parsed.executable, exe);
        assert!(parsed.minimized);

        let without = parse_command_line(&format_command_line(exe, false)).unwrap();
        assert_eq!(without.executable, exe);
        assert!(!without.minimized);
    }

    #[test]
    fn parses_embedded_quotes_using_windows_doubling() {
        let exe = Path::new(r#"C:\Odd"Name\WowRust.exe"#);
        let command = format_command_line(exe, true);
        assert_eq!(command, r#""C:\Odd""Name\WowRust.exe" --minimized"#);
        let parsed = parse_command_line(&command).unwrap();
        assert_eq!(parsed.executable, exe);
        assert!(parsed.minimized);
    }

    #[test]
    fn split_command_line_handles_padding_and_unquoted_exe() {
        assert_eq!(
            split_command_line(r#"  "C:\WowRust.exe"   --minimized  "#),
            vec!["C:\\WowRust.exe".to_string(), "--minimized".to_string()]
        );
        let parsed = parse_command_line(r"C:\WowRust.exe --minimized").unwrap();
        assert_eq!(parsed.executable, Path::new(r"C:\WowRust.exe"));
        assert!(parsed.minimized);
        assert!(parse_command_line("   ").is_none());
        assert!(parse_command_line("").is_none());
    }

    #[test]
    fn unit_tests_never_write_the_live_hkcu_run_key() {
        // Intentionally no enable()/disable() calls: cargo test must not mutate HKCU.
        let _ = VALUE_NAME;
        let _ = RUN_SUBKEY;
        assert_eq!(VALUE_NAME, "WowRust");
        assert!(
            RUN_SUBKEY.contains("CurrentVersion\\Run"),
            "Run key must stay per-user HKCU, not HKLM"
        );
    }
}
