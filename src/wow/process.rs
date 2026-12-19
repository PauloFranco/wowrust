//! Lightweight Windows process detection for World of Warcraft clients.

/// Known World of Warcraft client executable names (case-insensitive match).
pub const WOW_PROCESS_NAMES: &[&str] = &[
    "wow.exe",
    "wowclassic.exe",
    "wowt.exe",
    "wowb.exe",
    "wowclassict.exe",
];

/// Returns `true` if `process_name` matches a known World of Warcraft executable name.
pub fn is_wow_process_name(process_name: &str) -> bool {
    let trimmed = process_name.trim();
    WOW_PROCESS_NAMES
        .iter()
        .any(|target| trimmed.eq_ignore_ascii_case(target))
}

/// Filters an iterator of process executable names down to unique matching WoW processes
/// (preserving discovery order, deduplicating case-insensitively).
pub fn filter_wow_process_names<I, S>(names: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut found: Vec<String> = Vec::new();
    for raw in names {
        let name = raw.as_ref().trim();
        if is_wow_process_name(name)
            && !found
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            found.push(name.to_string());
        }
    }
    found
}

/// Enumerates currently running World of Warcraft executables using native Win32
/// ToolHelp32 APIs (zero console flash, no external process spawned).
#[cfg(windows)]
pub fn running_wow_processes() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    struct SnapshotGuard(windows_sys::Win32::Foundation::HANDLE);

    impl Drop for SnapshotGuard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return Vec::new();
    }
    let _guard = SnapshotGuard(snapshot);

    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

    let mut raw_names = Vec::new();
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    while ok != 0 {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        raw_names.push(name);
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }

    filter_wow_process_names(raw_names)
}

#[cfg(not(windows))]
pub fn running_wow_processes() -> Vec<String> {
    Vec::new()
}

/// Returns `true` if any known World of Warcraft client process is currently running.
#[allow(dead_code)]
pub fn is_wow_running() -> bool {
    !running_wow_processes().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_all_known_wow_executables_case_insensitively() {
        for name in [
            "Wow.exe",
            "wow.exe",
            "WOW.EXE",
            "WowClassic.exe",
            "wowclassic.exe",
            "WowT.exe",
            "wowb.exe",
            "WowClassicT.exe",
            "  WOWCLASSICT.EXE  ",
        ] {
            assert!(is_wow_process_name(name), "expected match for {name:?}");
        }
    }

    #[test]
    fn ignores_non_wow_processes() {
        for name in [
            "explorer.exe",
            "Battle.net.exe",
            "WowRust.exe",
            "WowVoiceProxy.exe",
            "Wow.exe.bak",
            "chrome.exe",
            "",
        ] {
            assert!(
                !is_wow_process_name(name),
                "expected non-match for {name:?}"
            );
        }
    }

    #[test]
    fn filters_and_deduplicates_process_list() {
        let sample = vec![
            "explorer.exe",
            "Wow.exe",
            "Battle.net.exe",
            "wow.exe",
            "WowClassic.exe",
            "WowRust.exe",
        ];
        assert_eq!(
            filter_wow_process_names(sample),
            vec!["Wow.exe", "WowClassic.exe"]
        );
    }
}
