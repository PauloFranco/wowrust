//! Extracts official WoW client icons from local `Wow*.exe` executables with graceful fallback.

use std::path::{Path, PathBuf};

const CANDIDATE_EXES: &[&str] = &[
    "Wow.exe",
    "WowClassic.exe",
    "WowT.exe",
    "WowClassicT.exe",
    "WowB.exe",
    "WowClassicB.exe",
];

/// Finds the primary WoW executable inside an installation's `root_path`.
pub fn find_client_exe(root_path: &Path) -> Option<PathBuf> {
    if !root_path.is_dir() {
        return None;
    }
    for name in CANDIDATE_EXES {
        let p = root_path.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    let entries = std::fs::read_dir(root_path).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && let Some(fname) = path.file_name().and_then(|n| n.to_str())
        {
            let lower = fname.to_ascii_lowercase();
            if lower.starts_with("wow") && lower.ends_with(".exe") {
                return Some(path);
            }
        }
    }
    None
}

/// Extracts a `size x size` RGBA icon from `root_path`'s WoW executable.
/// Returns `None` on non-Windows platforms or if no local WoW executable is present.
#[cfg(windows)]
pub fn extract_client_icon_rgba(root_path: &Path, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
    };

    let exe_path = find_client_exe(root_path)?;
    let wide: Vec<u16> = OsStr::new(exe_path.as_os_str())
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hicon: HICON = std::ptr::null_mut();
        let mut icon_id: u32 = 0;
        let extracted = PrivateExtractIconsW(
            wide.as_ptr(),
            0,
            size as i32,
            size as i32,
            &mut hicon,
            &mut icon_id,
            1,
            0,
        );
        if extracted == 0 || hicon.is_null() {
            return None;
        }

        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut info) == 0 {
            DestroyIcon(hicon);
            return None;
        }

        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor as _);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask as _);
            }
            DestroyIcon(hicon);
            return None;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let pixel_count = (size as usize) * (size as usize);
        let mut pixels = vec![0u8; pixel_count * 4];
        let target_bmp = if !info.hbmColor.is_null() {
            info.hbmColor
        } else {
            info.hbmMask
        };

        let scanlines = if !target_bmp.is_null() {
            GetDIBits(
                hdc,
                target_bmp,
                0,
                size,
                pixels.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        let mut mask_pixels = Vec::new();
        let mut mask_ok = false;
        if scanlines > 0
            && pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 0)
            && !info.hbmMask.is_null()
        {
            mask_pixels.resize(pixel_count * 4, 0u8);
            mask_ok = GetDIBits(
                hdc,
                info.hbmMask,
                0,
                size,
                mask_pixels.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            ) > 0;
        }

        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor as _);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask as _);
        }
        DeleteDC(hdc);
        DestroyIcon(hicon);

        if scanlines <= 0 {
            return None;
        }

        for (i, chunk) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            chunk.swap(0, 2);
            if mask_ok {
                chunk[3] = if mask_pixels[i * 4] == 0 { 255 } else { 0 };
            }
        }

        Some((size, size, pixels))
    }
}

#[cfg(not(windows))]
pub fn extract_client_icon_rgba(_root_path: &Path, _size: u32) -> Option<(u32, u32, Vec<u8>)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_client_dir_returns_none_and_real_retail_extracts_if_present() {
        let missing = Path::new(r"C:\nonexistent_wow_dir_for_test_12345");
        assert!(extract_client_icon_rgba(missing, 48).is_none());

        let retail = Path::new(r"C:\Program Files (x86)\World of Warcraft\_retail_");
        if retail.is_dir() && find_client_exe(retail).is_some() {
            let (w, h, rgba) = extract_client_icon_rgba(retail, 48).expect("retail exe icon");
            assert_eq!((w, h), (48, 48));
            assert_eq!(rgba.len(), 48 * 48 * 4);
            assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        }
    }
}
