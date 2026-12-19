#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod db;
mod images;
mod logging;
mod offline;
mod ops;
mod paths;
mod profile;
mod providers;
mod tray;
mod ui;
mod updater;
mod wow;

use iced::Size;

use crate::paths::AppPaths;
use crate::ui::app::App;
use crate::updater::StartupUpdateOutcome;

const ICON_PNG: &[u8] = include_bytes!("../assets/wowrust.png");

fn main() -> iced::Result {
    if std::env::args().any(|arg| arg == "--verify-detect") {
        if let Err(err) = run_verify_detect() {
            eprintln!("verify-detect failed: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    #[cfg(windows)]
    let _single_instance = match acquire_single_instance_guard() {
        Some(guard) => guard,
        None => return Ok(()),
    };

    if let Ok(paths) = AppPaths::resolve() {
        let _ = logging::init(&paths.logs_dir);
        logging::install_panic_hook();
        logging::info(
            "startup",
            format!(
                "WowRust v{} starting ({}/{}) data_dir='{}' logs_dir='{}'",
                updater::CURRENT_VERSION,
                std::env::consts::OS,
                std::env::consts::ARCH,
                paths.data_dir.display(),
                paths.logs_dir.display()
            ),
        );

        match updater::handle_startup_update(&paths, release_single_instance_mutex, || {
            let _ = reacquire_single_instance_mutex();
        }) {
            StartupUpdateOutcome::InstallerLaunchedExit => {
                logging::info("updater", "Staged installer launched; exiting WowRust.");
                logging::flush();
                return Ok(());
            }
            StartupUpdateOutcome::CleanedUpAfterUpdate => {
                logging::info("updater", "Cleaned up temporary files after update.");
            }
            StartupUpdateOutcome::LaunchDeclinedContinue => {
                logging::warn("updater", "Pending update launch was declined; continuing.");
            }
            StartupUpdateOutcome::Continue => {}
        }
    }

    let icon = iced::window::icon::from_file_data(ICON_PNG, Some(image::ImageFormat::Png)).ok();
    tray::start(ICON_PNG);

    let result = iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(iced::window::Settings {
            size: Size::new(1320.0, 860.0),
            min_size: Some(Size::new(980.0, 640.0)),
            icon,
            exit_on_close_request: false,
            ..Default::default()
        })
        .run();

    tray::shutdown();
    if let Err(ref err) = result {
        logging::error("shutdown", format!("Iced exited with error: {err}"));
    } else {
        logging::info("shutdown", "WowRust exited cleanly.");
    }
    logging::flush();
    result
}

fn run_verify_detect() -> Result<(), Box<dyn std::error::Error>> {
    let start = std::time::Instant::now();
    let found = wow::detector::detect_default_installations()?;
    println!(
        "Detected {} installation(s) in {:?}:",
        found.len(),
        start.elapsed()
    );
    for inst in &found {
        println!(
            "  - {} [{}] version={} addons={}",
            inst.name,
            inst.flavor,
            inst.game_version.as_deref().unwrap_or("-"),
            inst.addons_path.display()
        );
    }

    if let Some(retail) = found.iter().find(|i| i.flavor == "retail") {
        for sample in ["Auctionator", "BugSack"] {
            let folder = retail.addons_path.join(sample);
            if folder.is_dir() {
                let fp = wow::fingerprint::fingerprint_folder(&folder)?;
                println!("  Fingerprint {sample}: {:?}", fp);
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
static SINGLE_INSTANCE_HANDLE: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
struct SingleInstanceGuard;

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        release_single_instance_mutex();
    }
}

#[cfg(windows)]
pub fn release_single_instance_mutex() {
    use std::sync::atomic::Ordering;
    let raw = SINGLE_INSTANCE_HANDLE.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(
                raw as windows_sys::Win32::Foundation::HANDLE,
            );
        }
    }
}

#[cfg(windows)]
pub fn reacquire_single_instance_mutex() -> bool {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    if SINGLE_INSTANCE_HANDLE.load(Ordering::SeqCst) != 0 {
        return true;
    }
    let mutex_name: Vec<u16> = "Local\\WowRustDesktopMutex\0".encode_utf16().collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(handle) };
        return false;
    }
    SINGLE_INSTANCE_HANDLE.store(handle as isize, Ordering::SeqCst);
    true
}

#[cfg(not(windows))]
pub fn release_single_instance_mutex() {}

#[cfg(not(windows))]
pub fn reacquire_single_instance_mutex() -> bool {
    true
}

#[cfg(windows)]
fn acquire_single_instance_guard() -> Option<SingleInstanceGuard> {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };

    let mutex_name: Vec<u16> = "Local\\WowRustDesktopMutex\0".encode_utf16().collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
    if handle.is_null() {
        return None;
    }

    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        tray::signal_existing_instance();
        unsafe {
            CloseHandle(handle);
            let title_prefix: Vec<u16> = "WowRust\0".encode_utf16().collect();
            let hwnd = FindWindowW(std::ptr::null(), title_prefix.as_ptr());
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
        return None;
    }

    SINGLE_INSTANCE_HANDLE.store(handle as isize, Ordering::SeqCst);
    Some(SingleInstanceGuard)
}
