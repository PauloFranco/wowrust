//! Embedded Warcraft UI textures and runtime-tinted 9-slice button assets.

use std::collections::HashMap;
use std::sync::OnceLock;

use iced::Color;
use iced::widget::image::Handle;
use image::RgbaImage;
use image::imageops::FilterType;

use crate::ui::theme::ExpansionTheme;

const SIDEBAR_STONE_JPG: &[u8] = include_bytes!("../../assets/wc/sidebar_stone.jpg");
const SIDEBAR_HEADER_JPG: &[u8] = include_bytes!("../../assets/wc/sidebar_header.jpg");
const MAIN_STONE_FRAME_JPG: &[u8] = include_bytes!("../../assets/wc/main_stone_frame.jpg");
const WOOD_CARD_JPG: &[u8] = include_bytes!("../../assets/wc/wood_card.jpg");
const WOOD_CARD_ORNATE_JPG: &[u8] = include_bytes!("../../assets/wc/wood_card_ornate.jpg");
const WOOD_BAR_JPG: &[u8] = include_bytes!("../../assets/wc/wood_bar.jpg");
const STONE_TILE_JPG: &[u8] = include_bytes!("../../assets/wc/stone_tile.jpg");
const BUTTON_BG_SM_WEBP: &[u8] = include_bytes!("../../assets/wc/button-bg-sm.webp");

const BTN_WIDTH: u32 = 388;
const BTN_HEIGHT: u32 = 120;
const SLICE_X: u32 = 38;
const SLICE_Y: u32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WcButtonTone {
    HeroMidnight, // #6D28D9 -> #4C1D95, border #D4B483, text #FFFFFF
    HeroForever,  // #0F766E -> #115E59, border #D4B483, text #FFFFFF
    HeroClassic,  // #2563EB -> #1E3A8A, border #D4B483, text #FFFFFF
    Bronze,       // Check for Updates: #6E5023 -> #473213, border #B89352, text #F5E6C8
    Iron,         // Re-Scan:           #2F3136 -> #1D1E22, border #5E5A52, text #D8D2C5
    Blue,         // Update / Download: #2255A4 -> #14356E, border #5C8AD6, text #FFFFFF
    Slate,        // Ignore / neutral:  #36383E -> #23252A, border #6B645A, text #E5E0D8
    Crimson,      // Remove / Confirm:  #7F1D1D -> #4C1111, border #A8443A, text #FFFFFF
    Brass,        // Open folder:       #7D5D2B -> #523B18, border #C7A35D, text #FAF0DC
}

impl WcButtonTone {
    pub const ALL: [Self; 9] = [
        Self::HeroMidnight,
        Self::HeroForever,
        Self::HeroClassic,
        Self::Bronze,
        Self::Iron,
        Self::Blue,
        Self::Slate,
        Self::Crimson,
        Self::Brass,
    ];

    pub fn hero_for(exp: ExpansionTheme) -> Self {
        match exp {
            ExpansionTheme::Midnight => Self::HeroMidnight,
            ExpansionTheme::Forever => Self::HeroForever,
            ExpansionTheme::Classic => Self::HeroClassic,
        }
    }

    pub fn text_color(self) -> Color {
        match self {
            Self::HeroMidnight
            | Self::HeroForever
            | Self::HeroClassic
            | Self::Blue
            | Self::Crimson => Color::WHITE,
            Self::Bronze => Color::from_rgb8(0xF5, 0xE6, 0xC8),
            Self::Iron => Color::from_rgb8(0xD8, 0xD2, 0xC5),
            Self::Slate => Color::from_rgb8(0xE5, 0xE0, 0xD8),
            Self::Brass => Color::from_rgb8(0xFA, 0xF0, 0xDC),
        }
    }

    fn palette_rgb(self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        match self {
            Self::HeroMidnight => (
                [0x6D as f32, 0x28 as f32, 0xD9 as f32],
                [0x4C as f32, 0x1D as f32, 0x95 as f32],
                [0xD4 as f32, 0xB4 as f32, 0x83 as f32],
            ),
            Self::HeroForever => (
                [0x0F as f32, 0x76 as f32, 0x6E as f32],
                [0x11 as f32, 0x5E as f32, 0x59 as f32],
                [0xD4 as f32, 0xB4 as f32, 0x83 as f32],
            ),
            Self::HeroClassic => (
                [0x25 as f32, 0x63 as f32, 0xEB as f32],
                [0x1E as f32, 0x3A as f32, 0x8A as f32],
                [0xD4 as f32, 0xB4 as f32, 0x83 as f32],
            ),
            Self::Bronze => (
                [0x6E as f32, 0x50 as f32, 0x23 as f32],
                [0x47 as f32, 0x32 as f32, 0x13 as f32],
                [0xB8 as f32, 0x93 as f32, 0x52 as f32],
            ),
            Self::Iron => (
                [0x2F as f32, 0x31 as f32, 0x36 as f32],
                [0x1D as f32, 0x1E as f32, 0x22 as f32],
                [0x82 as f32, 0x7B as f32, 0x70 as f32],
            ),
            Self::Blue => (
                [0x28 as f32, 0x64 as f32, 0xC4 as f32],
                [0x16 as f32, 0x3F as f32, 0x86 as f32],
                [0x6A as f32, 0xA6 as f32, 0xF8 as f32],
            ),
            Self::Slate => (
                [0x36 as f32, 0x38 as f32, 0x3E as f32],
                [0x23 as f32, 0x25 as f32, 0x2A as f32],
                [0x8C as f32, 0x82 as f32, 0x73 as f32],
            ),
            Self::Crimson => (
                [0x7F as f32, 0x1D as f32, 0x1D as f32],
                [0x4C as f32, 0x11 as f32, 0x11 as f32],
                [0xC4 as f32, 0x5A as f32, 0x4C as f32],
            ),
            Self::Brass => (
                [0x7D as f32, 0x5D as f32, 0x2B as f32],
                [0x52 as f32, 0x3B as f32, 0x18 as f32],
                [0xC7 as f32, 0xA3 as f32, 0x5D as f32],
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NineSlice {
    pub tl: Handle,
    pub t: Handle,
    pub tr: Handle,
    pub l: Handle,
    pub c: Handle,
    pub r: Handle,
    pub bl: Handle,
    pub b: Handle,
    pub br: Handle,
}

#[derive(Debug, Clone)]
pub struct WarcraftAssets {
    pub sidebar_stone: Handle,
    pub sidebar_header: Handle,
    pub main_stone_frame: Handle,
    pub wood_card: Handle,
    pub wood_card_ornate: Handle,
    pub wood_bar: Handle,
    pub stone_tile: Handle,
    pub buttons: HashMap<WcButtonTone, NineSlice>,
    pub buttons_hover: HashMap<WcButtonTone, NineSlice>,
    pub buttons_pressed: HashMap<WcButtonTone, NineSlice>,
}

static ASSETS: OnceLock<WarcraftAssets> = OnceLock::new();

pub fn assets() -> &'static WarcraftAssets {
    ASSETS.get_or_init(build_assets)
}

fn decode_rgba_handle(bytes: &[u8], label: &str) -> Handle {
    let img = image::load_from_memory(bytes)
        .unwrap_or_else(|err| panic!("failed to decode embedded Warcraft texture {label}: {err}"));
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Handle::from_rgba(w, h, rgba.into_raw())
}

fn build_assets() -> WarcraftAssets {
    let base_btn = image::load_from_memory(BUTTON_BG_SM_WEBP)
        .expect("failed to decode embedded button-bg-sm.webp")
        .resize_exact(BTN_WIDTH, BTN_HEIGHT, FilterType::Triangle)
        .to_rgba8();

    let mut buttons = HashMap::with_capacity(WcButtonTone::ALL.len());
    let mut buttons_hover = HashMap::with_capacity(WcButtonTone::ALL.len());
    let mut buttons_pressed = HashMap::with_capacity(WcButtonTone::ALL.len());
    for tone in WcButtonTone::ALL {
        let recolored = recolor_button(&base_btn, tone);
        let hovered = brighten_button(&recolored, 1.15);
        let pressed = depress_button(&recolored);
        buttons.insert(tone, slice_nine(&recolored));
        buttons_hover.insert(tone, slice_nine(&hovered));
        buttons_pressed.insert(tone, slice_nine(&pressed));
    }

    WarcraftAssets {
        sidebar_stone: decode_rgba_handle(SIDEBAR_STONE_JPG, "sidebar_stone.jpg"),
        sidebar_header: decode_rgba_handle(SIDEBAR_HEADER_JPG, "sidebar_header.jpg"),
        main_stone_frame: decode_rgba_handle(MAIN_STONE_FRAME_JPG, "main_stone_frame.jpg"),
        wood_card: decode_rgba_handle(WOOD_CARD_JPG, "wood_card.jpg"),
        wood_card_ornate: decode_rgba_handle(WOOD_CARD_ORNATE_JPG, "wood_card_ornate.jpg"),
        wood_bar: decode_rgba_handle(WOOD_BAR_JPG, "wood_bar.jpg"),
        stone_tile: decode_rgba_handle(STONE_TILE_JPG, "stone_tile.jpg"),
        buttons,
        buttons_hover,
        buttons_pressed,
    }
}

fn recolor_button(base: &RgbaImage, tone: WcButtonTone) -> RgbaImage {
    let (top_rgb, bot_rgb, border_rgb) = tone.palette_rgb();
    let (w, h) = base.dimensions();
    let mut out = RgbaImage::new(w, h);

    // Measure mean BT.601 interior luminance so hammered grain preserves exact target colors.
    let mut lum_sum = 0.0_f32;
    let mut lum_count = 0_u32;
    for y in 28..92.min(h) {
        for x in 48..340.min(w) {
            let p = base.get_pixel(x, y);
            if p[3] > 0 {
                lum_sum += (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
                lum_count += 1;
            }
        }
    }
    let mean_int_lum = (lum_sum / lum_count.max(1) as f32).max(0.08);

    for y in 0..h {
        let gt = ((y as f32 - 14.0) / 92.0).clamp(0.0, 1.0);
        let base_int = [
            top_rgb[0] + (bot_rgb[0] - top_rgb[0]) * gt,
            top_rgb[1] + (bot_rgb[1] - top_rgb[1]) * gt,
            top_rgb[2] + (bot_rgb[2] - top_rgb[2]) * gt,
        ];

        for x in 0..w {
            let p = base.get_pixel(x, y);
            let lum = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;

            let edge_dist = x.min(387 - x).min(y).min(119 - y);
            let in_corner_notch = (x < 34 || x > 353) && (y < 22 || y > 97);

            let mut border_weight = if edge_dist <= 13 || in_corner_notch {
                1.0
            } else if edge_dist < 22 {
                1.0 - (edge_dist as f32 - 13.0) / 9.0
            } else {
                0.0
            };

            if lum > 0.32 && edge_dist < 34 {
                border_weight = (border_weight + (lum - 0.32) * 1.4).clamp(0.0, 1.0);
            }

            let grain = (0.74 + (lum / mean_int_lum) * 0.36).clamp(0.62, 1.28);
            let int_rgb = [
                base_int[0] * grain,
                base_int[1] * grain,
                base_int[2] * grain,
            ];

            let border_scale = (lum / 0.42).clamp(0.18, 1.55);
            let mut brd = [
                border_rgb[0] * border_scale,
                border_rgb[1] * border_scale,
                border_rgb[2] * border_scale,
            ];

            if lum > 0.56 {
                let spec = ((lum - 0.56) / 0.44).clamp(0.0, 1.0) * 0.62;
                brd[0] += (255.0 - brd[0]) * spec;
                brd[1] += (250.0 - brd[1]) * spec;
                brd[2] += (238.0 - brd[2]) * spec;
            } else if lum < 0.14 {
                let dark = ((0.14 - lum) / 0.14).clamp(0.0, 1.0);
                brd[0] += (16.0 - brd[0]) * dark;
                brd[1] += (13.0 - brd[1]) * dark;
                brd[2] += (15.0 - brd[2]) * dark;
            }

            let r = (int_rgb[0] * (1.0 - border_weight) + brd[0] * border_weight)
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = (int_rgb[1] * (1.0 - border_weight) + brd[1] * border_weight)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (int_rgb[2] * (1.0 - border_weight) + brd[2] * border_weight)
                .round()
                .clamp(0.0, 255.0) as u8;

            out.put_pixel(x, y, image::Rgba([r, g, b, p[3]]));
        }
    }

    out
}

fn brighten_button(img: &RgbaImage, factor: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = RgbaImage::new(w, h);
    for (x, y, px) in img.enumerate_pixels() {
        let [r, g, b, a] = px.0;
        let nr = (r as f32 * factor).round().clamp(0.0, 255.0) as u8;
        let ng = (g as f32 * factor).round().clamp(0.0, 255.0) as u8;
        let nb = (b as f32 * factor).round().clamp(0.0, 255.0) as u8;
        out.put_pixel(x, y, image::Rgba([nr, ng, nb, a]));
    }
    out
}

fn depress_button(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = RgbaImage::new(w, h);
    let shade_rows = ((h as f32 * 0.28).max(1.0)).round();
    for (x, y, px) in img.enumerate_pixels() {
        let [r, g, b, a] = px.0;
        let top_shadow = if (y as f32) < shade_rows {
            let t = y as f32 / shade_rows;
            0.68 + (1.0 - 0.68) * t
        } else {
            1.0
        };
        let mul = 0.84 * top_shadow;
        let nr = (r as f32 * mul).round().clamp(0.0, 255.0) as u8;
        let ng = (g as f32 * mul).round().clamp(0.0, 255.0) as u8;
        let nb = (b as f32 * mul).round().clamp(0.0, 255.0) as u8;
        out.put_pixel(x, y, image::Rgba([nr, ng, nb, a]));
    }
    out
}

fn slice_region(img: &RgbaImage, x0: u32, y0: u32, rw: u32, rh: u32) -> Handle {
    let mut raw = Vec::with_capacity((rw * rh * 4) as usize);
    for y in y0..(y0 + rh) {
        for x in x0..(x0 + rw) {
            raw.extend_from_slice(&img.get_pixel(x, y).0);
        }
    }
    Handle::from_rgba(rw, rh, raw)
}

fn slice_nine(img: &RgbaImage) -> NineSlice {
    let mid_w = BTN_WIDTH - 2 * SLICE_X;
    let mid_h = BTN_HEIGHT - 2 * SLICE_Y;
    let x1 = SLICE_X;
    let x2 = BTN_WIDTH - SLICE_X;
    let y1 = SLICE_Y;
    let y2 = BTN_HEIGHT - SLICE_Y;

    NineSlice {
        tl: slice_region(img, 0, 0, SLICE_X, SLICE_Y),
        t: slice_region(img, x1, 0, mid_w, SLICE_Y),
        tr: slice_region(img, x2, 0, SLICE_X, SLICE_Y),
        l: slice_region(img, 0, y1, SLICE_X, mid_h),
        c: slice_region(img, x1, y1, mid_w, mid_h),
        r: slice_region(img, x2, y1, SLICE_X, mid_h),
        bl: slice_region(img, 0, y2, SLICE_X, SLICE_Y),
        b: slice_region(img, x1, y2, mid_w, SLICE_Y),
        br: slice_region(img, x2, y2, SLICE_X, SLICE_Y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_initializes_all_tones_and_slices() {
        let a = assets();
        assert_eq!(a.buttons.len(), 9);
        assert_eq!(a.buttons_hover.len(), 9);
        assert_eq!(a.buttons_pressed.len(), 9);
        for tone in WcButtonTone::ALL {
            let slice = a
                .buttons
                .get(&tone)
                .unwrap_or_else(|| panic!("missing button nine-slice for {tone:?}"));
            match &slice.tl {
                Handle::Rgba { width, height, pixels, .. } => {
                    assert_eq!((*width, *height), (38, 24));
                    assert_eq!(pixels.len(), 38 * 24 * 4);
                }
                other => panic!("expected Rgba handle for tl, got {other:?}"),
            }
            match &slice.c {
                Handle::Rgba { width, height, pixels, .. } => {
                    assert_eq!((*width, *height), (312, 72));
                    assert_eq!(pixels.len(), 312 * 72 * 4);
                }
                other => panic!("expected Rgba handle for c, got {other:?}"),
            }
        }
        assert_eq!(WcButtonTone::hero_for(ExpansionTheme::Midnight), WcButtonTone::HeroMidnight);
        assert_eq!(WcButtonTone::hero_for(ExpansionTheme::Forever), WcButtonTone::HeroForever);
        assert_eq!(WcButtonTone::hero_for(ExpansionTheme::Classic), WcButtonTone::HeroClassic);
    }

    #[test]
    fn recolored_blue_and_hero_buttons_preserve_vivid_colors() {
        let a = assets();
        let center_avg = |slice: &NineSlice| -> (f32, f32, f32) {
            match &slice.c {
                Handle::Rgba { pixels, .. } => {
                    let count = (pixels.len() / 4) as f32;
                    let (mut rs, mut gs, mut bs) = (0.0_f32, 0.0_f32, 0.0_f32);
                    for px in pixels.chunks_exact(4) {
                        rs += px[0] as f32;
                        gs += px[1] as f32;
                        bs += px[2] as f32;
                    }
                    (rs / count, gs / count, bs / count)
                }
                other => panic!("expected Rgba handle, got {other:?}"),
            }
        };

        let (br, _bg, bb) = center_avg(&a.buttons[&WcButtonTone::Blue]);
        assert!(
            bb > 145.0 && bb > br * 2.4,
            "expected vivid Warcraft III Royal Blue center fill, got r={br:.1} b={bb:.1}"
        );

        let (_tr_r, _tr_g, tr_b) = match &a.buttons[&WcButtonTone::Blue].t {
            Handle::Rgba { pixels, .. } => {
                let count = (pixels.len() / 4) as f32;
                let (mut rs, mut gs, mut bs) = (0.0_f32, 0.0_f32, 0.0_f32);
                for px in pixels.chunks_exact(4) {
                    rs += px[0] as f32;
                    gs += px[1] as f32;
                    bs += px[2] as f32;
                }
                (rs / count, gs / count, bs / count)
            }
            other => panic!("expected Rgba handle, got {other:?}"),
        };
        assert!(
            tr_b > 145.0,
            "expected bright Steel Blue top bevel on Warcraft III Blue button, got b={tr_b:.1}"
        );

        let (hr, _hg, hb) = center_avg(&a.buttons[&WcButtonTone::HeroMidnight]);
        assert!(
            hr > 75.0 && hb > 155.0,
            "expected vivid Midnight Hero center fill, got r={hr:.1} b={hb:.1}"
        );
    }
}
