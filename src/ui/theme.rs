//! Dynamic per-expansion Warcraft stone, carved wood & beveled bronze theme for Iced 0.14.

use iced::border::Radius;
use iced::gradient;
use iced::theme::Palette;
use iced::widget::{button, container, pick_list, progress_bar, scrollable, text_input};
use iced::{Background, Border, Color, Gradient, Radians, Shadow, Theme, Vector};

pub const TEXT_PRIMARY: Color = Color::from_rgb(0.957, 0.902, 0.784); // #F4E6C8 Warm parchment
pub const TEXT_WHITE: Color = Color::from_rgb8(0xFF, 0xFD, 0xFA);
pub const ACCENT_GOLD: Color = Color::from_rgb(0.831, 0.706, 0.514); // #D4B483 Champagne gold
pub const ACCENT_CRIMSON: Color = Color::from_rgb(0.937, 0.267, 0.267);
pub const ACCENT_EMERALD: Color = Color::from_rgb(0.063, 0.725, 0.506);
pub const ACCENT_AZURE: Color = Color::from_rgb8(0x38, 0xBD, 0xF8);

const BRONZE_BORDER: Color = Color::from_rgb8(0x59, 0x44, 0x2A);
const BRONZE_BORDER_BRIGHT: Color = Color::from_rgb8(0x6B, 0x53, 0x33);
const PLAQUE_DARK: Color = Color::from_rgba8(0x16, 0x11, 0x18, 0.90);
const PLAQUE_ELEVATED: Color = Color::from_rgba8(0x21, 0x19, 0x24, 0.92);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExpansionTheme {
    Midnight,
    Forever,
    Classic,
}

impl ExpansionTheme {
    pub fn from_flavor(flavor: &str) -> Self {
        match flavor.trim().to_ascii_lowercase().as_str() {
            "forever" => Self::Forever,
            "classic_era" | "classic" | "xptr" | "ptr" | "beta" => Self::Classic,
            _ => Self::Midnight,
        }
    }

    pub fn badge_label(self, flavor: &str) -> &'static str {
        match flavor.trim().to_ascii_lowercase().as_str() {
            "xptr" | "ptr" => "PTR",
            "beta" => "Beta",
            "forever" => "WoW: Forever",
            "classic_era" => "Classic Era",
            "classic" => "Classic",
            _ => match self {
                Self::Forever => "WoW: Forever",
                Self::Classic => "Classic",
                Self::Midnight => "Midnight",
            },
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            Self::Midnight => ThemePalette {
                bg_root: Color::from_rgb8(0x0B, 0x09, 0x0E),
                bg_sidebar: Color::from_rgba8(0x14, 0x10, 0x1A, 0.86),
                bg_card: Color::from_rgba8(0x1B, 0x14, 0x20, 0.88),
                bg_elevated: Color::from_rgba8(0x25, 0x1B, 0x2D, 0.92),
                border: BRONZE_BORDER,
                accent: Color::from_rgb8(0x93, 0x33, 0xEA),
                accent_bright: Color::from_rgb8(0xC0, 0x84, 0xFC),
                accent_deep: Color::from_rgb8(0x3B, 0x07, 0x64),
                trim: ACCENT_GOLD,
                gem_light: Color::from_rgb8(0xE9, 0xD5, 0xFF),
                update_bg: Color::from_rgba8(0x2B, 0x16, 0x3E, 0.88),
                update_border: Color::from_rgb8(0xC0, 0x84, 0xFC),
                text_primary: TEXT_PRIMARY,
                text_muted: Color::from_rgb8(0xC3, 0xB2, 0x93),
            },
            Self::Forever => ThemePalette {
                bg_root: Color::from_rgb8(0x08, 0x0E, 0x0E),
                bg_sidebar: Color::from_rgba8(0x0E, 0x17, 0x17, 0.86),
                bg_card: Color::from_rgba8(0x13, 0x1E, 0x1E, 0.88),
                bg_elevated: Color::from_rgba8(0x1A, 0x29, 0x28, 0.92),
                border: BRONZE_BORDER,
                accent: Color::from_rgb8(0x0D, 0x94, 0x88),
                accent_bright: Color::from_rgb8(0x5E, 0xEA, 0xD4),
                accent_deep: Color::from_rgb8(0x04, 0x2F, 0x2E),
                trim: ACCENT_GOLD,
                gem_light: Color::from_rgb8(0xCC, 0xFB, 0xF1),
                update_bg: Color::from_rgba8(0x0C, 0x2C, 0x2B, 0.88),
                update_border: Color::from_rgb8(0x5E, 0xEA, 0xD4),
                text_primary: TEXT_PRIMARY,
                text_muted: Color::from_rgb8(0xB9, 0xC8, 0xC4),
            },
            Self::Classic => ThemePalette {
                bg_root: Color::from_rgb8(0x08, 0x0B, 0x12),
                bg_sidebar: Color::from_rgba8(0x0F, 0x14, 0x20, 0.86),
                bg_card: Color::from_rgba8(0x14, 0x1B, 0x29, 0.88),
                bg_elevated: Color::from_rgba8(0x1B, 0x24, 0x36, 0.92),
                border: BRONZE_BORDER,
                accent: Color::from_rgb8(0x25, 0x63, 0xEB),
                accent_bright: Color::from_rgb8(0x60, 0xA5, 0xFA),
                accent_deep: Color::from_rgb8(0x17, 0x25, 0x54),
                trim: ACCENT_GOLD,
                gem_light: Color::from_rgb8(0xDB, 0xEA, 0xFE),
                update_bg: Color::from_rgba8(0x15, 0x24, 0x44, 0.88),
                update_border: Color::from_rgb8(0x60, 0xA5, 0xFA),
                text_primary: TEXT_PRIMARY,
                text_muted: Color::from_rgb8(0xB8, 0xC2, 0xD6),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg_root: Color,
    pub bg_sidebar: Color,
    pub bg_card: Color,
    pub bg_elevated: Color,
    pub border: Color,
    pub accent: Color,
    pub accent_bright: Color,
    pub accent_deep: Color,
    pub trim: Color,
    pub gem_light: Color,
    pub update_bg: Color,
    pub update_border: Color,
    pub text_primary: Color,
    pub text_muted: Color,
}

pub fn wowrust_theme_for(p: ThemePalette) -> Theme {
    Theme::custom(
        "WowRustExpansion",
        Palette {
            background: p.bg_root,
            text: p.text_primary,
            primary: p.accent,
            success: ACCENT_EMERALD,
            danger: ACCENT_CRIMSON,
            warning: p.trim,
        },
    )
}

pub fn solid_bg_box(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(color)),
        ..Default::default()
    }
}

pub fn scrim_overlay(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        let top = Color {
            a: 0.24,
            ..p.bg_root
        };
        let mid = Color {
            a: 0.44,
            ..p.bg_root
        };
        let bottom = Color {
            a: 0.58,
            ..p.bg_root
        };
        let lin = gradient::Linear::new(Radians(std::f32::consts::PI))
            .add_stop(0.0, top)
            .add_stop(0.55, mid)
            .add_stop(1.0, bottom);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: Some(p.text_primary),
            ..Default::default()
        }
    }
}

pub fn sidebar_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        let top = Color {
            a: 0.72,
            ..p.bg_sidebar
        };
        let bottom = Color {
            a: 0.88,
            ..p.bg_root
        };
        let lin = gradient::Linear::new(Radians(std::f32::consts::PI))
            .add_stop(0.0, top)
            .add_stop(1.0, bottom);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: Some(p.text_primary),
            border: Border {
                color: BRONZE_BORDER,
                width: 1.0,
                radius: Radius::from(0.0),
            },
            ..Default::default()
        }
    }
}

pub fn card_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        let top = Color {
            a: 0.84,
            ..p.bg_elevated
        };
        let bottom = Color {
            a: 0.90,
            ..p.bg_card
        };
        let lin = gradient::Linear::new(Radians(2.356))
            .add_stop(0.0, top)
            .add_stop(1.0, bottom);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: Some(p.text_primary),
            border: Border {
                color: BRONZE_BORDER,
                width: 1.2,
                radius: Radius::from(4.0),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.42),
                offset: Vector::new(0.0, 3.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        }
    }
}

pub fn accent_bar_box(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            radius: Radius::from(2.0),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn elevated_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        let lin = gradient::Linear::new(Radians(std::f32::consts::PI))
            .add_stop(0.0, Color { a: 0.92, ..p.bg_elevated })
            .add_stop(1.0, Color { a: 0.92, ..p.bg_card });
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: Some(p.text_primary),
            border: Border {
                color: BRONZE_BORDER_BRIGHT,
                width: 1.2,
                radius: Radius::from(4.0),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.36),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 8.0,
            },
            ..Default::default()
        }
    }
}

pub fn status_footer_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.84,
            ..p.bg_sidebar
        })),
        text_color: Some(p.text_muted),
        border: Border {
            color: BRONZE_BORDER,
            width: 1.0,
            radius: Radius::from(4.0),
        },
        ..Default::default()
    }
}

pub fn banner_style(is_error: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        let accent = if is_error {
            ACCENT_CRIMSON
        } else {
            Color::from_rgb(0.220, 0.741, 0.973)
        };
        container::Style {
            background: Some(Background::Color(Color { a: 0.24, ..accent })),
            text_color: Some(TEXT_PRIMARY),
            border: Border {
                color: Color { a: 0.68, ..accent },
                width: 1.2,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

fn blend_rgb(a: Color, b: Color, t: f32, alpha: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        alpha,
    )
}

pub fn badge_text_color(accent: Color) -> Color {
    let warm_white = Color::from_rgb(1.0, 0.984, 0.96);
    blend_rgb(accent, warm_white, 0.70, 1.0)
}

fn badge_surface_color(accent: Color, alpha: f32) -> Color {
    let obsidian = Color::from_rgb8(0x12, 0x0E, 0x14);
    blend_rgb(obsidian, accent, 0.24, alpha)
}

fn badge_border_color(accent: Color, alpha: f32) -> Color {
    let warm_white = Color::from_rgb(1.0, 0.984, 0.96);
    blend_rgb(accent, warm_white, 0.25, alpha)
}

pub fn badge_style(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(badge_surface_color(color, 0.86))),
        text_color: Some(badge_text_color(color)),
        border: Border {
            color: badge_border_color(color, 0.62),
            width: 1.0,
            radius: Radius::from(4.0),
        },
        ..Default::default()
    }
}

pub fn status_badge_style(color: Color, warm_glow: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        if warm_glow {
            container::Style {
                background: Some(Background::Color(badge_surface_color(color, 0.90))),
                text_color: Some(badge_text_color(color)),
                border: Border {
                    color: badge_border_color(color, 0.88),
                    width: 1.2,
                    radius: Radius::from(4.0),
                },
                shadow: Shadow {
                    color: Color { a: 0.34, ..color },
                    offset: Vector::new(0.0, 0.0),
                    blur_radius: 10.0,
                },
                ..Default::default()
            }
        } else {
            container::Style {
                background: Some(Background::Color(badge_surface_color(color, 0.86))),
                text_color: Some(badge_text_color(color)),
                border: Border {
                    color: badge_border_color(color, 0.58),
                    width: 1.0,
                    radius: Radius::from(4.0),
                },
                ..Default::default()
            }
        }
    }
}

pub fn manual_update_badge_button(
    color: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg_a, brd_a) = match status {
            button::Status::Hovered => (0.94, 1.0),
            button::Status::Pressed => (0.96, 1.0),
            _ => (0.88, 0.88),
        };
        button::Style {
            background: Some(Background::Color(badge_surface_color(color, bg_a))),
            text_color: badge_text_color(color),
            border: Border {
                color: badge_border_color(color, brd_a),
                width: 1.2,
                radius: Radius::from(4.0),
            },
            shadow: Shadow {
                color: Color { a: 0.34, ..color },
                offset: Vector::new(0.0, 0.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        }
    }
}

pub fn tag_pill_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(PLAQUE_DARK)),
        text_color: Some(p.text_muted),
        border: Border {
            color: BRONZE_BORDER,
            width: 1.0,
            radius: Radius::from(4.0),
        },
        ..Default::default()
    }
}

pub fn flat_transparent_button(
    p: ThemePalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, _status: button::Status| button::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        text_color: p.text_primary,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::from(0.0),
        },
        ..Default::default()
    }
}

pub fn wc_button_overlay_style(
    text_color: Color,
    disabled: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let is_disabled = disabled || matches!(status, button::Status::Disabled);
        let bg = if is_disabled {
            Color::TRANSPARENT
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => Color::TRANSPARENT,
                _ => Color::TRANSPARENT,
            }
        };
        let fg = if is_disabled {
            Color {
                a: text_color.a * 0.50,
                ..text_color
            }
        } else {
            text_color
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn primary_glow_button(p: ThemePalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (start, end, border_col, text_col) = match status {
            button::Status::Disabled => (
                Color {
                    a: 0.35,
                    ..p.accent_deep
                },
                Color {
                    a: 0.35,
                    ..p.accent
                },
                Color { a: 0.25, ..p.trim },
                Color {
                    a: 0.45,
                    ..p.text_primary
                },
            ),
            button::Status::Hovered => (p.accent, p.trim, p.trim, p.text_primary),
            button::Status::Pressed => (p.accent_deep, p.accent_deep, p.trim, p.text_primary),
            _ => (p.accent_deep, p.accent, Color { a: 0.78, ..p.trim }, p.text_primary),
        };
        let lin = gradient::Linear::new(Radians(1.57))
            .add_stop(0.0, start)
            .add_stop(1.0, end);
        button::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: text_col,
            border: Border {
                color: border_col,
                width: 1.2,
                radius: Radius::from(4.0),
            },
            shadow: Shadow {
                color: Color {
                    a: 0.30,
                    ..p.accent
                },
                offset: Vector::new(0.0, 2.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        }
    }
}

pub fn transparent_hover_button(
    p: ThemePalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = match status {
            button::Status::Hovered => Color::from_rgba(1.0, 0.96, 0.86, 0.10),
            button::Status::Pressed => Color::from_rgba(0.0, 0.0, 0.0, 0.18),
            _ => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                Color {
                    a: 0.50,
                    ..p.text_primary
                }
            } else {
                p.text_primary
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn secondary_button(p: ThemePalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = match status {
            button::Status::Hovered => Color {
                a: 0.92,
                ..p.bg_elevated
            },
            button::Status::Pressed => Color {
                a: 0.88,
                ..p.bg_card
            },
            button::Status::Disabled => Color {
                a: 0.40,
                ..p.bg_elevated
            },
            _ => PLAQUE_ELEVATED,
        };
        let border_col = match status {
            button::Status::Hovered => Color { a: 0.85, ..p.trim },
            _ => BRONZE_BORDER_BRIGHT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                Color {
                    a: 0.45,
                    ..p.text_primary
                }
            } else {
                p.text_primary
            },
            border: Border {
                color: border_col,
                width: 1.2,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color {
            a: 0.34,
            ..ACCENT_CRIMSON
        },
        button::Status::Pressed => Color {
            a: 0.46,
            ..ACCENT_CRIMSON
        },
        _ => Color {
            a: 0.22,
            ..ACCENT_CRIMSON
        },
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::from_rgb(0.988, 0.720, 0.720),
        border: Border {
            color: Color {
                a: 0.58,
                ..ACCENT_CRIMSON
            },
            width: 1.2,
            radius: Radius::from(4.0),
        },
        ..Default::default()
    }
}

pub fn nav_button(
    p: ThemePalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = if active {
            match status {
                button::Status::Hovered => Color::from_rgba(1.0, 0.96, 0.86, 0.14),
                button::Status::Pressed => Color::from_rgba(0.0, 0.0, 0.0, 0.16),
                _ => Color::TRANSPARENT,
            }
        } else if matches!(status, button::Status::Hovered) {
            Color::from_rgba(0.831, 0.706, 0.514, 0.09)
        } else {
            Color::TRANSPARENT
        };
        let border_col = if !active && matches!(status, button::Status::Hovered) {
            BRONZE_BORDER
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active || matches!(status, button::Status::Hovered) {
                p.text_primary
            } else {
                p.text_muted
            },
            border: Border {
                color: border_col,
                width: 1.0,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn client_button(
    p: ThemePalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = if active {
            Color {
                a: 0.28,
                ..p.accent_deep
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.82,
                ..p.bg_elevated
            }
        } else {
            Color::TRANSPARENT
        };
        let border_col = if active {
            p.accent_bright
        } else if matches!(status, button::Status::Hovered) {
            BRONZE_BORDER_BRIGHT
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active || matches!(status, button::Status::Hovered) {
                p.text_primary
            } else {
                p.text_muted
            },
            border: Border {
                color: border_col,
                width: if active { 1.4 } else { 1.0 },
                radius: Radius::from(4.0),
            },
            shadow: if active {
                Shadow {
                    color: Color { a: 0.34, ..p.accent },
                    offset: Vector::new(0.0, 0.0),
                    blur_radius: 8.0,
                }
            } else {
                Shadow::default()
            },
            ..Default::default()
        }
    }
}

pub fn filter_pill_button(
    p: ThemePalette,
    active: bool,
    is_updates_pill: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let highlight = if is_updates_pill {
            p.trim
        } else {
            p.accent_bright
        };
        let glow_col = if is_updates_pill { p.trim } else { p.accent };
        let bg = if active {
            Color {
                a: 0.30,
                ..glow_col
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.90,
                ..p.bg_elevated
            }
        } else {
            PLAQUE_DARK
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                p.text_primary
            } else if matches!(status, button::Status::Hovered) {
                p.text_primary
            } else {
                p.text_muted
            },
            border: Border {
                color: if active {
                    highlight
                } else if matches!(status, button::Status::Hovered) {
                    BRONZE_BORDER_BRIGHT
                } else {
                    BRONZE_BORDER
                },
                width: if active { 1.3 } else { 1.0 },
                radius: Radius::from(4.0),
            },
            shadow: if active {
                Shadow {
                    color: Color {
                        a: 0.28,
                        ..glow_col
                    },
                    offset: Vector::new(0.0, 0.0),
                    blur_radius: 7.0,
                }
            } else {
                Shadow::default()
            },
            ..Default::default()
        }
    }
}

pub fn view_toggle_button(
    p: ThemePalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = if active {
            Color {
                a: 0.34,
                ..p.accent_deep
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.85,
                ..p.bg_elevated
            }
        } else {
            PLAQUE_DARK
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: if active {
                    p.accent_bright
                } else if matches!(status, button::Status::Hovered) {
                    BRONZE_BORDER_BRIGHT
                } else {
                    BRONZE_BORDER
                },
                width: 1.0,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn dark_input(p: ThemePalette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme: &Theme, status: text_input::Status| {
        let border_color = match status {
            text_input::Status::Focused { .. } => p.trim,
            text_input::Status::Hovered => BRONZE_BORDER_BRIGHT,
            _ => BRONZE_BORDER,
        };
        text_input::Style {
            background: Background::Color(Color {
                a: 0.78,
                ..p.bg_sidebar
            }),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(4.0),
            },
            icon: p.text_muted,
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: Color {
                a: 0.35,
                ..p.accent
            },
        }
    }
}

pub fn transparent_input(
    p: ThemePalette,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme: &Theme, _status: text_input::Status| text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::from(4.0),
        },
        icon: p.text_muted,
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: Color {
            a: 0.35,
            ..p.accent
        },
    }
}

pub fn dark_pick_list(p: ThemePalette) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_theme: &Theme, status: pick_list::Status| {
        let border_color = match status {
            pick_list::Status::Hovered | pick_list::Status::Opened { .. } => p.trim,
            _ => BRONZE_BORDER_BRIGHT,
        };
        pick_list::Style {
            text_color: p.text_primary,
            placeholder_color: p.text_muted,
            handle_color: p.trim,
            background: Background::Color(PLAQUE_ELEVATED),
            border: Border {
                color: border_color,
                width: 1.2,
                radius: Radius::from(4.0),
            },
        }
    }
}

pub fn icon_placeholder_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.84,
            ..p.bg_sidebar
        })),
        text_color: Some(p.trim),
        border: Border {
            color: BRONZE_BORDER,
            width: 1.0,
            radius: Radius::from(4.0),
        },
        ..Default::default()
    }
}

pub fn icon_card_box(p: ThemePalette, highlighted: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.88,
            ..p.bg_sidebar
        })),
        text_color: Some(p.trim),
        border: Border {
            color: if highlighted {
                p.trim
            } else {
                BRONZE_BORDER_BRIGHT
            },
            width: if highlighted { 1.4 } else { 1.0 },
            radius: Radius::from(4.0),
        },
        shadow: Shadow {
            color: if highlighted {
                Color { a: 0.36, ..p.accent }
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.40)
            },
            offset: Vector::new(0.0, 2.0),
            blur_radius: if highlighted { 10.0 } else { 6.0 },
        },
        ..Default::default()
    }
}

pub fn tab_button(
    p: ThemePalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = if active {
            Color {
                a: 0.32,
                ..p.accent_deep
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.82,
                ..p.bg_elevated
            }
        } else {
            PLAQUE_DARK
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: if active { p.trim } else { BRONZE_BORDER },
                width: if active { 1.4 } else { 1.0 },
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn preview_thumb_button(
    p: ThemePalette,
    selected: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let border_color = if selected {
            p.trim
        } else if matches!(status, button::Status::Hovered) {
            p.accent_bright
        } else {
            BRONZE_BORDER
        };
        button::Style {
            background: Some(Background::Color(Color {
                a: 0.85,
                ..p.bg_elevated
            })),
            text_color: p.text_primary,
            border: Border {
                color: border_color,
                width: if selected { 2.0 } else { 1.0 },
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn dark_scrollable(
    p: ThemePalette,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |_theme: &Theme, status: scrollable::Status| {
        let scroller_color = match status {
            scrollable::Status::Dragged { .. } => p.trim,
            scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered: true,
                ..
            }
            | scrollable::Status::Hovered {
                is_horizontal_scrollbar_hovered: true,
                ..
            } => BRONZE_BORDER_BRIGHT,
            _ => BRONZE_BORDER,
        };

        let rail = scrollable::Rail {
            background: Some(Background::Color(Color {
                a: 0.65,
                ..p.bg_sidebar
            })),
            border: Border {
                color: BRONZE_BORDER,
                width: 1.0,
                radius: Radius::from(4.0),
            },
            scroller: scrollable::Scroller {
                background: Background::Color(scroller_color),
                border: Border {
                    color: Color { a: 0.50, ..p.trim },
                    width: 1.0,
                    radius: Radius::from(3.0),
                },
            },
        };

        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: Background::Color(p.bg_elevated),
                border: Border {
                    color: BRONZE_BORDER_BRIGHT,
                    width: 1.0,
                    radius: Radius::from(4.0),
                },
                shadow: Shadow::default(),
                icon: p.text_primary,
            },
        }
    }
}

pub fn download_progress_bar(
    p: ThemePalette,
) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_theme: &Theme| progress_bar::Style {
        background: Background::Color(Color {
            a: 0.80,
            ..p.bg_sidebar
        }),
        bar: Background::Color(p.accent_bright),
        border: Border {
            color: BRONZE_BORDER_BRIGHT,
            width: 1.0,
            radius: Radius::from(4.0),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_luminance(c: Color) -> f32 {
        fn linearize(v: f32) -> f32 {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linearize(c.r) + 0.7152 * linearize(c.g) + 0.0722 * linearize(c.b)
    }

    fn contrast_ratio(fg: Color, bg: Color) -> f32 {
        let l1 = relative_luminance(fg);
        let l2 = relative_luminance(bg);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn badge_text_and_surface_meet_wcag_aaa_contrast() {
        let samples = [
            ("crimson", ACCENT_CRIMSON),
            ("emerald", ACCENT_EMERALD),
            ("gold", ACCENT_GOLD),
            ("azure", ACCENT_AZURE),
            ("midnight_accent", ExpansionTheme::Midnight.palette().accent),
            ("forever_accent", ExpansionTheme::Forever.palette().accent),
            ("classic_accent", ExpansionTheme::Classic.palette().accent),
            ("midnight_muted", ExpansionTheme::Midnight.palette().text_muted),
        ];
        for (name, accent) in samples {
            let fg = badge_text_color(accent);
            let bg = badge_surface_color(accent, 1.0);
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 7.0,
                "expected contrast ratio >= 7.0 for {name} badge, got {ratio:.2}"
            );
        }
    }
}
