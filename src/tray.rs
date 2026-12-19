//! Windows system tray icon, taskbar/tray badge rendering, context menu, and single-instance show-window signaling.

use std::sync::{Arc, OnceLock};

use iced::Subscription;
use iced::futures::SinkExt;
use iced::stream;
use image::ImageEncoder;
use tokio::sync::{Mutex, mpsc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    CheckUpdates,
    Quit,
}

struct TrayBus {
    tx: mpsc::UnboundedSender<TrayAction>,
    rx: Arc<Mutex<Option<mpsc::UnboundedReceiver<TrayAction>>>>,
}

static TRAY_BUS: OnceLock<TrayBus> = OnceLock::new();

fn bus() -> &'static TrayBus {
    TRAY_BUS.get_or_init(|| {
        let (tx, rx) = mpsc::unbounded_channel();
        TrayBus {
            tx,
            rx: Arc::new(Mutex::new(Some(rx))),
        }
    })
}

pub fn subscription() -> Subscription<TrayAction> {
    Subscription::run(tray_event_stream)
}

fn tray_event_stream() -> impl iced::futures::Stream<Item = TrayAction> {
    stream::channel(
        32,
        |mut output: iced::futures::channel::mpsc::Sender<TrayAction>| async move {
            let rx_opt = {
                let mut guard = bus().rx.lock().await;
                guard.take()
            };
            let Some(mut rx) = rx_opt else {
                std::future::pending::<()>().await;
                return;
            };
            while let Some(action) = rx.recv().await {
                if output.send(action).await.is_err() {
                    break;
                }
            }
        },
    )
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        _ => [0; 7],
    }
}

fn glyph_3x5(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        _ => [0; 5],
    }
}

fn blend_rgba(dst: &mut [u8], src: [u8; 4], coverage: f32) {
    let a = (src[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let inv = 1.0 - a;
    let d_a = dst[3] as f32 / 255.0;
    let out_a = a + d_a * inv;
    for c in 0..3 {
        let s_c = src[c] as f32;
        let d_c = dst[c] as f32;
        let val = if out_a > 0.001 {
            (s_c * a + d_c * d_a * inv) / out_a
        } else {
            0.0
        };
        dst[c] = val.round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn rounded_box_sdf(px: f32, py: f32, cx: f32, cy: f32, half_w: f32, half_h: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - (half_w - r);
    let dy = (py - cy).abs() - (half_h - r);
    let outside = dx.max(0.0).hypot(dy.max(0.0));
    let inside = dx.max(dy).min(0.0);
    outside + inside - r
}

struct BadgePillLayout {
    bx0: i32,
    by0: i32,
    bx1: i32,
    by1: i32,
    border_thickness: f32,
    glyph_w: i32,
    glyph_h: i32,
    scale: i32,
    gap: i32,
    use_compact: bool,
}

fn draw_badge_pill(rgba: &mut image::RgbaImage, layout: &BadgePillLayout, chars: &[char]) {
    let BadgePillLayout {
        bx0,
        by0,
        bx1,
        by1,
        border_thickness,
        glyph_w,
        glyph_h,
        scale,
        gap,
        use_compact,
    } = *layout;
    let s = rgba.width() as i32;
    let cx = (bx0 + bx1) as f32 * 0.5;
    let cy = (by0 + by1) as f32 * 0.5;
    let half_w = (bx1 - bx0) as f32 * 0.5;
    let half_h = (by1 - by0) as f32 * 0.5;
    let radius = half_w.min(half_h);

    let border_color = [15, 23, 42, 245];
    let fill_color = [232, 38, 48, 255];

    for y in (by0 - 1).max(0)..(by1 + 1).min(s) {
        for x in (bx0 - 1).max(0)..(bx1 + 1).min(s) {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let outer_dist = rounded_box_sdf(px, py, cx, cy, half_w, half_h, radius);
            if outer_dist > 0.8 {
                continue;
            }
            let outer_cov = (0.8 - outer_dist).clamp(0.0, 1.0);
            let inner_dist = rounded_box_sdf(
                px,
                py,
                cx,
                cy,
                (half_w - border_thickness).max(1.0),
                (half_h - border_thickness).max(1.0),
                (radius - border_thickness).max(1.0),
            );
            let inner_cov = (0.6 - inner_dist).clamp(0.0, 1.0);

            let pixel = rgba.get_pixel_mut(x as u32, y as u32);
            blend_rgba(&mut pixel.0, border_color, outer_cov);
            if inner_cov > 0.001 {
                blend_rgba(&mut pixel.0, fill_color, inner_cov);
            }
        }
    }

    let text_w = chars.len() as i32 * glyph_w * scale + (chars.len() as i32 - 1) * gap;
    let text_h = glyph_h * scale;
    let start_x = ((bx0 + bx1) - text_w) / 2;
    let start_y = ((by0 + by1) - text_h) / 2;

    for (idx, ch) in chars.iter().enumerate() {
        let gx = start_x + idx as i32 * (glyph_w * scale + gap);
        for row in 0..glyph_h {
            let bits = if use_compact {
                glyph_3x5(*ch)[row as usize]
            } else {
                glyph_5x7(*ch)[row as usize]
            };
            for col in 0..glyph_w {
                if (bits >> (glyph_w - 1 - col)) & 1 == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = gx + col * scale + dx;
                        let py = start_y + row * scale + dy;
                        if px >= 0 && py >= 0 && px < s && py < s {
                            let p = rgba.get_pixel_mut(px as u32, py as u32);
                            p.0 = [255, 255, 255, 255];
                        }
                    }
                }
            }
        }
    }
}

/// Renders the base PNG icon at `size x size` RGBA, optionally compositing a bottom-right update count badge.
pub fn render_badged_rgba(base_png: &[u8], size: u32, count: usize) -> Option<Vec<u8>> {
    let img = image::load_from_memory(base_png).ok()?;
    let mut rgba = img
        .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
        .to_rgba8();

    if count == 0 {
        return Some(rgba.into_raw());
    }

    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let chars: Vec<char> = label.chars().collect();
    let use_compact = size < 48 && chars.len() > 1;

    let (glyph_w, glyph_h, scale, gap) = if size >= 48 {
        match chars.len() {
            1 => (5i32, 7i32, 3i32, 0i32),
            2 => (5, 7, 2, 2),
            _ => (5, 7, 2, 1),
        }
    } else if use_compact {
        (3, 5, 2, 2)
    } else {
        (5, 7, 2, 0)
    };

    let (badge_w, badge_h) = if size >= 48 {
        match chars.len() {
            1 => (34i32, 34i32),
            2 => (38, 30),
            _ => (48, 28),
        }
    } else {
        match chars.len() {
            1 => (22, 22),
            2 => (24, 18),
            _ => (30, 18),
        }
    };

    let s = size as i32;
    let margin = if size >= 48 { 1 } else { 0 };
    let bx1 = (s - margin).min(s);
    let by1 = (s - margin).min(s);
    let bx0 = (bx1 - badge_w).max(0);
    let by0 = (by1 - badge_h).max(0);
    let border_thickness = if size >= 48 { 2.0 } else { 1.5 };

    draw_badge_pill(
        &mut rgba,
        &BadgePillLayout {
            bx0,
            by0,
            bx1,
            by1,
            border_thickness,
            glyph_w,
            glyph_h,
            scale,
            gap,
            use_compact,
        },
        &chars,
    );

    Some(rgba.into_raw())
}

/// Renders a standalone full-bleed circular/pill badge on a transparent canvas for Windows `ITaskbarList3::SetOverlayIcon`.
pub fn render_overlay_badge_rgba(size: u32, count: usize) -> Vec<u8> {
    let mut rgba = image::RgbaImage::new(size, size);
    if count == 0 {
        return rgba.into_raw();
    }

    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let chars: Vec<char> = label.chars().collect();
    let s = size as i32;
    let use_compact = chars.len() >= 3;

    let (glyph_w, glyph_h, scale, gap, badge_w, badge_h) = match chars.len() {
        1 => (5i32, 7i32, 3i32, 0i32, (s - 2).max(16), (s - 2).max(16)),
        2 => (5, 7, 2, 2, (s - 2).max(20), (s - 6).max(16)),
        _ => (3, 5, 2, 2, s, (s - 8).max(14)),
    };

    let bx0 = (s - badge_w) / 2;
    let by0 = (s - badge_h) / 2;
    let bx1 = bx0 + badge_w;
    let by1 = by0 + badge_h;

    draw_badge_pill(
        &mut rgba,
        &BadgePillLayout {
            bx0,
            by0,
            bx1,
            by1,
            border_thickness: 1.5,
            glyph_w,
            glyph_h,
            scale,
            gap,
            use_compact,
        },
        &chars,
    );

    rgba.into_raw()
}

/// Encodes `render_overlay_badge_rgba` output as a PNG byte buffer for Win32 overlay `HICON` creation.
pub fn render_overlay_badge_png(size: u32, count: usize) -> Option<Vec<u8>> {
    let rgba = render_overlay_badge_rgba(size, count);
    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(&rgba, size, size, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(png_bytes)
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};

    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, EVENT_MODIFY_STATE, GetCurrentThreadId, INFINITE, OpenEventW, SetEvent,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, DestroyIcon, DispatchMessageW, HICON, MSG,
        MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT,
        TranslateMessage, WM_QUIT,
    };
    use windows_sys::core::{GUID, HRESULT};

    use super::{TrayAction, bus, render_badged_rgba, render_overlay_badge_png};

    const SHOW_EVENT_NAME: &str = "Local\\WowRustShowWindowEvent\0";
    const WM_UPDATE_BADGE: u32 = 0x0400 + 1;

    pub const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090);
    pub const IID_ITASKBAR_LIST3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf);

    #[repr(C)]
    pub struct ITaskbarList3Vtbl {
        pub query_interface: *const c_void,
        pub add_ref: *const c_void,
        pub release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub hr_init: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        pub add_tab: *const c_void,
        pub delete_tab: *const c_void,
        pub activate_tab: *const c_void,
        pub set_active_alt: *const c_void,
        pub mark_fullscreen_window: *const c_void,
        pub set_progress_value: *const c_void,
        pub set_progress_state: *const c_void,
        pub register_tab: *const c_void,
        pub unregister_tab: *const c_void,
        pub set_tab_order: *const c_void,
        pub set_tab_active: *const c_void,
        pub thumb_bar_add_buttons: *const c_void,
        pub thumb_bar_update_buttons: *const c_void,
        pub thumb_bar_set_image_list: *const c_void,
        pub set_overlay_icon:
            unsafe extern "system" fn(*mut c_void, HWND, HICON, *const u16) -> HRESULT,
    }

    #[repr(C)]
    pub struct ITaskbarList3 {
        pub lp_vtbl: *const ITaskbarList3Vtbl,
    }

    static TRAY_THREAD_ID: AtomicU32 = AtomicU32::new(0);
    static PENDING_BADGE_COUNT: AtomicU32 = AtomicU32::new(0);

    pub fn start(icon_png: &'static [u8]) {
        let tx = bus().tx.clone();
        let _ = std::thread::Builder::new()
            .name("wowrust-tray".to_string())
            .spawn(move || unsafe { run_tray_loop(icon_png, tx) });
    }

    pub fn set_badge_count(count: usize) {
        let clamped = count.min(u32::MAX as usize) as u32;
        PENDING_BADGE_COUNT.store(clamped, Ordering::SeqCst);
        let tid = TRAY_THREAD_ID.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_UPDATE_BADGE, 0, 0);
            }
        }
    }

    pub fn apply_taskbar_badge_for_hwnd(hwnd: isize, count: usize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let hr = CoCreateInstance(
                &CLSID_TASKBAR_LIST,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ITASKBAR_LIST3,
                &mut ptr,
            );
            if hr < 0 || ptr.is_null() {
                return;
            }

            let tb = ptr as *mut ITaskbarList3;
            let vtbl = (*tb).lp_vtbl;
            if ((*vtbl).hr_init)(ptr) >= 0 {
                if count == 0 {
                    let _ = ((*vtbl).set_overlay_icon)(
                        ptr,
                        hwnd as HWND,
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                } else if let Some(png) = render_overlay_badge_png(32, count) {
                    let hicon = CreateIconFromResourceEx(
                        png.as_ptr(),
                        png.len() as u32,
                        1,
                        0x0003_0000,
                        32,
                        32,
                        0,
                    );
                    if !hicon.is_null() {
                        let desc: Vec<u16> = format!("{count} addon update(s) available\0")
                            .encode_utf16()
                            .collect();
                        let _ = ((*vtbl).set_overlay_icon)(ptr, hwnd as HWND, hicon, desc.as_ptr());
                        DestroyIcon(hicon);
                    }
                }
            }
            let _ = ((*vtbl).release)(ptr);
        }
    }

    pub fn signal_existing_instance() {
        let name: Vec<u16> = SHOW_EVENT_NAME.encode_utf16().collect();
        unsafe {
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if !h.is_null() {
                SetEvent(h);
                CloseHandle(h);
            }
        }
    }

    pub fn shutdown() {
        let tid = TRAY_THREAD_ID.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
    }

    pub fn show_notification(title: &str, body: &str) {
        let title = title.to_string();
        let body = body.to_string();
        let _ = std::thread::Builder::new()
            .name("wowrust-toast".to_string())
            .spawn(move || show_winrt_toast(&title, &body));
    }

    fn show_winrt_toast(title: &str, body: &str) {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = "\
            function XmlEnc([string]$s) { \
                ($s -replace '&','&amp;' -replace '<','&lt;' -replace '>','&gt;' -replace '\"','&quot;') \
            }; \
            $title = XmlEnc $env:WOWRUST_TOAST_TITLE; \
            $body = XmlEnc $env:WOWRUST_TOAST_BODY; \
            $xml = \"<toast><visual><binding template='ToastGeneric'><text>$title</text><text>$body</text></binding></visual></toast>\"; \
            $doc = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]::New(); \
            $doc.LoadXml($xml); \
            $toast = [Windows.UI.Notifications.ToastNotification, Windows.UI.Notifications, ContentType = WindowsRuntime]::New($doc); \
            $notifier = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]::CreateToastNotifier('WowRust'); \
            $notifier.Show($toast);";
        let _ = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                script,
            ])
            .env("WOWRUST_TOAST_TITLE", title)
            .env("WOWRUST_TOAST_BODY", body)
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }

    fn apply_tray_badge(tray: &Option<TrayIcon>, icon_png: &[u8], count: usize) {
        let Some(tray) = tray else {
            return;
        };
        if let Some(rgba) = render_badged_rgba(icon_png, 32, count)
            && let Ok(ic) = tray_icon::Icon::from_rgba(rgba, 32, 32)
        {
            let _ = tray.set_icon(Some(ic));
        }
        let tip = if count > 0 {
            format!("WowRust — {count} update(s) available")
        } else {
            "WowRust — WoW Addon Updater".to_string()
        };
        let _ = tray.set_tooltip(Some(tip));
    }

    unsafe fn run_tray_loop(
        icon_png: &'static [u8],
        tx: tokio::sync::mpsc::UnboundedSender<TrayAction>,
    ) {
        let tid = unsafe { GetCurrentThreadId() };
        TRAY_THREAD_ID.store(tid, Ordering::SeqCst);

        let initial_count = PENDING_BADGE_COUNT.load(Ordering::SeqCst) as usize;
        let icon = render_badged_rgba(icon_png, 32, initial_count)
            .and_then(|rgba| tray_icon::Icon::from_rgba(rgba, 32, 32).ok());

        let menu = Menu::new();
        let open_item = MenuItem::new("Open WowRust", true, None);
        let check_item = MenuItem::new("Check for Updates", true, None);
        let sep = PredefinedMenuItem::separator();
        let quit_item = MenuItem::new("Quit WowRust", true, None);

        let open_id = open_item.id().clone();
        let check_id = check_item.id().clone();
        let quit_id = quit_item.id().clone();

        let _ = menu.append(&open_item);
        let _ = menu.append(&check_item);
        let _ = menu.append(&sep);
        let _ = menu.append(&quit_item);

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("WowRust — WoW Addon Updater");
        if let Some(ic) = icon {
            builder = builder.with_icon(ic);
        }
        let tray = builder.build().ok();
        if initial_count > 0 {
            apply_tray_badge(&tray, icon_png, initial_count);
        }

        let tx_click = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let _ = tx_click.send(TrayAction::Show);
            }
            _ => {}
        }));

        let tx_menu = tx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == open_id {
                let _ = tx_menu.send(TrayAction::Show);
            } else if event.id == check_id {
                let _ = tx_menu.send(TrayAction::CheckUpdates);
            } else if event.id == quit_id {
                let _ = tx_menu.send(TrayAction::Quit);
            }
        }));

        let event_name: Vec<u16> = SHOW_EVENT_NAME.encode_utf16().collect();
        let show_event: HANDLE =
            unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()) };

        let mut msg: MSG = unsafe { std::mem::zeroed() };
        'msg_loop: loop {
            while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == WM_QUIT {
                    break 'msg_loop;
                }
                if msg.message == WM_UPDATE_BADGE {
                    let count = PENDING_BADGE_COUNT.load(Ordering::SeqCst) as usize;
                    apply_tray_badge(&tray, icon_png, count);
                    continue;
                }
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            if !show_event.is_null() {
                let handles = [show_event];
                let wait = unsafe {
                    MsgWaitForMultipleObjects(1, handles.as_ptr(), 0, INFINITE, QS_ALLINPUT)
                };
                if wait == WAIT_OBJECT_0 {
                    let _ = tx.send(TrayAction::Show);
                }
            } else {
                unsafe {
                    MsgWaitForMultipleObjects(0, std::ptr::null(), 0, INFINITE, QS_ALLINPUT);
                }
            }
        }

        if !show_event.is_null() {
            unsafe {
                CloseHandle(show_event);
            }
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub fn start(_icon_png: &'static [u8]) {}
    pub fn set_badge_count(_count: usize) {}
    pub fn apply_taskbar_badge_for_hwnd(_hwnd: isize, _count: usize) {}
    pub fn signal_existing_instance() {}
    pub fn shutdown() {}
    pub fn show_notification(_title: &str, _body: &str) {}
}

pub use win::{
    apply_taskbar_badge_for_hwnd, set_badge_count, shutdown, signal_existing_instance, start,
};

/// Stable identity for an available update, used to avoid duplicate toast spam.
pub fn update_identity_key(provider: &str, identity: &str, latest_version: Option<&str>) -> String {
    format!(
        "{}|{}|{}",
        provider.trim().to_ascii_lowercase(),
        identity.trim().to_ascii_lowercase(),
        latest_version.unwrap_or("").trim()
    )
}

/// Builds Windows notification title/body for newly available addon updates.
/// Returns `None` when there is nothing to announce.
pub fn format_updates_available_notification(
    count: usize,
    names: &[String],
) -> Option<(String, String)> {
    if count == 0 {
        return None;
    }
    let title = "WowRust".to_string();
    let body = match (count, names.first().map(String::as_str)) {
        (1, Some(name)) => format!("{name} has an update available."),
        (1, None) => "1 addon update is available.".to_string(),
        (n, _) if n <= 3 && !names.is_empty() => {
            let listed = names.iter().take(n).cloned().collect::<Vec<_>>().join(", ");
            format!("{n} addon updates available: {listed}.")
        }
        (n, _) => format!("{n} addon updates are available."),
    };
    Some((title, body))
}

/// Shows a native Windows toast with no console window flash.
pub fn show_notification(title: &str, body: &str) {
    #[cfg(windows)]
    win::show_notification(title, body);
    #[cfg(not(windows))]
    {
        let _ = (title, body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_tray_and_taskbar_overlay_badges_with_com_check() {
        let icon_png = include_bytes!("../assets/wowrust.png");
        let clean = render_badged_rgba(icon_png, 32, 0).expect("clean 32x32");
        let badged = render_badged_rgba(icon_png, 32, 5).expect("badged 32x32");
        assert_eq!(clean.len(), 32 * 32 * 4);
        assert_eq!(badged.len(), 32 * 32 * 4);
        assert_ne!(clean, badged);

        let overlay_1 = render_overlay_badge_png(32, 1).expect("overlay 1 png");
        assert!(overlay_1.starts_with(b"\x89PNG"));
        let overlay_99plus = render_overlay_badge_png(32, 125).expect("overlay 99+ png");
        assert!(overlay_99plus.starts_with(b"\x89PNG"));

        let rgba = render_overlay_badge_rgba(32, 1);
        let center_offset = ((16 * 32) + 16) * 4;
        assert_eq!(
            &rgba[center_offset..center_offset + 4],
            &[255, 255, 255, 255]
        );

        #[cfg(windows)]
        unsafe {
            use std::ffi::c_void;
            use windows_sys::Win32::System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CreateIconFromResourceEx, DestroyIcon,
            };

            let hicon = CreateIconFromResourceEx(
                overlay_1.as_ptr(),
                overlay_1.len() as u32,
                1,
                0x0003_0000,
                32,
                32,
                0,
            );
            assert!(
                !hicon.is_null(),
                "CreateIconFromResourceEx should accept overlay PNG"
            );
            DestroyIcon(hicon);

            let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let hr = CoCreateInstance(
                &win::CLSID_TASKBAR_LIST,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &win::IID_ITASKBAR_LIST3,
                &mut ptr,
            );
            assert!(
                hr >= 0 && !ptr.is_null(),
                "CoCreateInstance(ITaskbarList3) failed: hr={hr:#x}"
            );
            let tb = ptr as *mut win::ITaskbarList3;
            let vtbl = (*tb).lp_vtbl;
            let hr_init = ((*vtbl).hr_init)(ptr);
            assert!(
                hr_init >= 0,
                "ITaskbarList3::HrInit failed: hr={hr_init:#x}"
            );
            let _ = ((*vtbl).release)(ptr);
        }
    }

    #[test]
    fn formats_toast_text_for_single_and_multiple_updates() {
        assert!(format_updates_available_notification(0, &[]).is_none());

        let one = format_updates_available_notification(1, &["WeakAuras".to_string()]).unwrap();
        assert_eq!(one.0, "WowRust");
        assert_eq!(one.1, "WeakAuras has an update available.");

        let few = format_updates_available_notification(
            2,
            &["WeakAuras".to_string(), "Details".to_string()],
        )
        .unwrap();
        assert!(few.1.contains("2 addon updates available"));
        assert!(few.1.contains("WeakAuras"));

        let many = format_updates_available_notification(12, &["A".to_string()]).unwrap();
        assert_eq!(many.1, "12 addon updates are available.");

        assert_eq!(
            update_identity_key("CurseForge", "WeakAuras", Some("5.0.0")),
            "curseforge|weakauras|5.0.0"
        );
    }
}
