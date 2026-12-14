//! Dynamic per-expansion Liquid Glass + metallic champagne trim theme for Iced 0.14.

use iced::border::Radius;
use iced::gradient;
use iced::theme::Palette;
use iced::widget::{button, container, pick_list, progress_bar, scrollable, text_input};
use iced::{Background, Border, Color, Gradient, Radians, Shadow, Theme, Vector};

pub const TEXT_PRIMARY: Color = Color::from_rgb(0.953, 0.961, 0.980);
pub const ACCENT_GOLD: Color = Color::from_rgb(0.831, 0.706, 0.514); // #D4B483 Champagne gold
pub const ACCENT_CRIMSON: Color = Color::from_rgb(0.937, 0.267, 0.267);
pub const ACCENT_EMERALD: Color = Color::from_rgb(0.063, 0.725, 0.506);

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
            "classic_era" | "classic" => Self::Classic,
            _ => Self::Midnight,
        }
    }

    pub fn badge_label(self, flavor: &str) -> &'static str {
        match (self, flavor.trim().to_ascii_lowercase().as_str()) {
            (Self::Midnight, "xptr") => "PTR",
            (Self::Midnight, "beta") => "Beta",
            (Self::Midnight, _) => "Midnight",
            (Self::Forever, _) => "WoW: Forever",
            (Self::Classic, "classic_era") => "Classic Era",
            (Self::Classic, _) => "Classic",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            Self::Midnight => ThemePalette {
                bg_root: Color::from_rgb(0.039, 0.031, 0.086), // #0A0816
                bg_sidebar: Color::from_rgba(0.082, 0.063, 0.165, 0.56),
                bg_card: Color::from_rgba(0.118, 0.094, 0.227, 0.48),
                bg_elevated: Color::from_rgba(0.149, 0.118, 0.278, 0.58),
                border: Color::from_rgba(1.0, 1.0, 1.0, 0.13),
                accent: Color::from_rgb(0.545, 0.361, 0.965), // #8B5CF6
                accent_deep: Color::from_rgb(0.345, 0.110, 0.529), // #581C87
                trim: Color::from_rgb(0.831, 0.706, 0.514), // #D4B483 Champagne Gold
                update_bg: Color::from_rgba(0.227, 0.133, 0.412, 0.74),
                update_border: Color::from_rgba(0.831, 0.706, 0.514, 0.88),
                text_primary: TEXT_PRIMARY,
                text_muted: Color::from_rgb(0.675, 0.659, 0.788),
            },
            Self::Forever => ThemePalette {
                bg_root: Color::from_rgb(0.024, 0.067, 0.094),
                bg_sidebar: Color::from_rgba(0.043, 0.114, 0.157, 0.58),
                bg_card: Color::from_rgba(0.067, 0.153, 0.208, 0.48),
                bg_elevated: Color::from_rgba(0.094, 0.200, 0.267, 0.58),
                border: Color::from_rgba(1.0, 1.0, 1.0, 0.13),
                accent: Color::from_rgb(0.078, 0.722, 0.651),
                accent_deep: Color::from_rgb(0.059, 0.463, 0.431),
                trim: Color::from_rgb(0.831, 0.686, 0.216),
                update_bg: Color::from_rgba(0.094, 0.247, 0.298, 0.74),
                update_border: Color::from_rgba(0.831, 0.686, 0.216, 0.88),
                text_primary: TEXT_PRIMARY,
                text_muted: Color::from_rgb(0.612, 0.741, 0.792),
            },
            Self::Classic => ThemePalette {
                bg_root: Color::from_rgb(0.031, 0.055, 0.110),
                bg_sidebar: Color::from_rgba(0.059, 0.098, 0.184, 0.58),
                bg_card: Color::from_rgba(0.086, 0.133, 0.239, 0.48),
                bg_elevated: Color::from_rgba(0.118, 0.173, 0.298, 0.58),
                border: Color::from_rgba(1.0, 1.0, 1.0, 0.13),
                accent: Color::from_rgb(0.220, 0.741, 0.973),
                accent_deep: Color::from_rgb(0.114, 0.306, 0.847),
                trim: Color::from_rgb(0.961, 0.620, 0.043),
                update_bg: Color::from_rgba(0.125, 0.216, 0.380, 0.74),
                update_border: Color::from_rgba(0.961, 0.620, 0.043, 0.88),
                text_primary: TEXT_PRIMARY,
                text_muted: Color::from_rgb(0.620, 0.682, 0.792),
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
    pub accent_deep: Color,
    pub trim: Color,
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
            a: 0.52,
            ..p.bg_sidebar
        };
        let bottom = Color {
            a: 0.72,
            ..p.bg_root
        };
        let lin = gradient::Linear::new(Radians(std::f32::consts::PI))
            .add_stop(0.0, top)
            .add_stop(1.0, bottom);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: Some(p.text_primary),
            border: Border {
                color: p.border,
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
            a: 0.44,
            ..p.bg_elevated
        };
        let bottom = Color {
            a: 0.62,
            ..p.bg_card
        };
        let lin = gradient::Linear::new(Radians(2.356))
            .add_stop(0.0, top)
            .add_stop(1.0, bottom);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: Some(p.text_primary),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(10.0),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.32),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 14.0,
            },
            ..Default::default()
        }
    }
}

pub fn accent_bar_box(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            radius: Radius::from(3.0),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn elevated_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.56,
            ..p.bg_elevated
        })),
        text_color: Some(p.text_primary),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: Radius::from(8.0),
        },
        ..Default::default()
    }
}

pub fn status_footer_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.58,
            ..p.bg_sidebar
        })),
        text_color: Some(p.text_muted),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: Radius::from(8.0),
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
            background: Some(Background::Color(Color { a: 0.22, ..accent })),
            text_color: Some(TEXT_PRIMARY),
            border: Border {
                color: Color { a: 0.60, ..accent },
                width: 1.0,
                radius: Radius::from(8.0),
            },
            ..Default::default()
        }
    }
}

pub fn badge_style(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color { a: 0.18, ..color })),
        text_color: Some(color),
        border: Border {
            color: Color { a: 0.48, ..color },
            width: 1.0,
            radius: Radius::from(999.0),
        },
        ..Default::default()
    }
}

pub fn status_badge_style(color: Color, warm_glow: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        if warm_glow {
            container::Style {
                background: Some(Background::Color(Color { a: 0.24, ..color })),
                text_color: Some(color),
                border: Border {
                    color: Color { a: 0.85, ..color },
                    width: 1.2,
                    radius: Radius::from(999.0),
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
                background: Some(Background::Color(Color { a: 0.18, ..color })),
                text_color: Some(color),
                border: Border {
                    color: Color { a: 0.48, ..color },
                    width: 1.0,
                    radius: Radius::from(999.0),
                },
                ..Default::default()
            }
        }
    }
}

pub fn tag_pill_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
        text_color: Some(p.text_muted),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            width: 1.0,
            radius: Radius::from(6.0),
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
            _ => (p.accent_deep, p.accent, Color { a: 0.72, ..p.trim }, p.text_primary),
        };
        let lin = gradient::Linear::new(Radians(1.57))
            .add_stop(0.0, start)
            .add_stop(1.0, end);
        button::Style {
            background: Some(Background::Gradient(Gradient::Linear(lin))),
            text_color: text_col,
            border: Border {
                color: border_col,
                width: 1.0,
                radius: Radius::from(7.0),
            },
            shadow: Shadow {
                color: Color {
                    a: 0.28,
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
            button::Status::Hovered => Color::from_rgba(1.0, 1.0, 1.0, 0.12),
            button::Status::Pressed => Color::from_rgba(0.0, 0.0, 0.0, 0.18),
            _ => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if matches!(status, button::Status::Disabled) {
                Color {
                    a: 0.55,
                    ..p.text_primary
                }
            } else {
                p.text_primary
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(7.0),
            },
            ..Default::default()
        }
    }
}

pub fn secondary_button(p: ThemePalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let bg = match status {
            button::Status::Hovered => Color {
                a: 0.78,
                ..p.bg_elevated
            },
            button::Status::Pressed => Color {
                a: 0.68,
                ..p.bg_card
            },
            button::Status::Disabled => Color {
                a: 0.34,
                ..p.bg_elevated
            },
            _ => Color {
                a: 0.52,
                ..p.bg_card
            },
        };
        let border_col = match status {
            button::Status::Hovered => Color { a: 0.70, ..p.trim },
            _ => p.border,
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
                width: 1.0,
                radius: Radius::from(7.0),
            },
            ..Default::default()
        }
    }
}

pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color {
            a: 0.30,
            ..ACCENT_CRIMSON
        },
        button::Status::Pressed => Color {
            a: 0.42,
            ..ACCENT_CRIMSON
        },
        _ => Color {
            a: 0.18,
            ..ACCENT_CRIMSON
        },
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::from_rgb(0.988, 0.647, 0.647),
        border: Border {
            color: Color {
                a: 0.45,
                ..ACCENT_CRIMSON
            },
            width: 1.0,
            radius: Radius::from(7.0),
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
                button::Status::Hovered => Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                button::Status::Pressed => Color::from_rgba(0.0, 0.0, 0.0, 0.16),
                _ => Color::TRANSPARENT,
            }
        } else if matches!(status, button::Status::Hovered) {
            Color::from_rgba(1.0, 1.0, 1.0, 0.08)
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
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(8.0),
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
                a: 0.24,
                ..p.accent
            }
        } else if matches!(status, button::Status::Hovered) {
            Color::from_rgba(1.0, 1.0, 1.0, 0.08)
        } else {
            Color::TRANSPARENT
        };
        let border_col = if active {
            Color { a: 0.78, ..p.trim }
        } else if matches!(status, button::Status::Hovered) {
            p.border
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
                width: if active { 1.25 } else { 1.0 },
                radius: Radius::from(8.0),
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
        let highlight = if is_updates_pill { p.trim } else { p.accent };
        let bg = if active {
            Color {
                a: 0.28,
                ..highlight
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.65,
                ..p.bg_elevated
            }
        } else {
            Color {
                a: 0.45,
                ..p.bg_card
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: if active { highlight } else { p.border },
                width: 1.0,
                radius: Radius::from(999.0),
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
                a: 0.30,
                ..p.accent
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.62,
                ..p.bg_elevated
            }
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: if active {
                    Color { a: 0.72, ..p.trim }
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: Radius::from(6.0),
            },
            ..Default::default()
        }
    }
}

pub fn dark_input(p: ThemePalette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme: &Theme, status: text_input::Status| {
        let border_color = match status {
            text_input::Status::Focused { .. } => p.trim,
            text_input::Status::Hovered => p.accent,
            _ => p.border,
        };
        text_input::Style {
            background: Background::Color(Color {
                a: 0.52,
                ..p.bg_sidebar
            }),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(7.0),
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
            radius: Radius::from(6.0),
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
            _ => p.border,
        };
        pick_list::Style {
            text_color: p.text_primary,
            placeholder_color: p.text_muted,
            handle_color: p.text_muted,
            background: Background::Color(Color {
                a: 0.64,
                ..p.bg_elevated
            }),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(6.0),
            },
        }
    }
}

pub fn icon_placeholder_box(p: ThemePalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.65,
            ..p.bg_sidebar
        })),
        text_color: Some(p.trim),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: Radius::from(8.0),
        },
        ..Default::default()
    }
}

pub fn icon_card_box(p: ThemePalette, highlighted: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(Color {
            a: 0.72,
            ..p.bg_sidebar
        })),
        text_color: Some(p.trim),
        border: Border {
            color: if highlighted {
                Color { a: 0.78, ..p.trim }
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.16)
            },
            width: if highlighted { 1.3 } else { 1.0 },
            radius: Radius::from(10.0),
        },
        shadow: Shadow {
            color: if highlighted {
                Color { a: 0.36, ..p.accent }
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.36)
            },
            offset: Vector::new(0.0, 3.0),
            blur_radius: if highlighted { 12.0 } else { 8.0 },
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
                a: 0.28,
                ..p.accent
            }
        } else if matches!(status, button::Status::Hovered) {
            Color {
                a: 0.55,
                ..p.bg_elevated
            }
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: if active { p.trim } else { p.border },
                width: if active { 1.5 } else { 1.0 },
                radius: Radius::from(7.0),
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
            p.accent
        } else {
            p.border
        };
        button::Style {
            background: Some(Background::Color(Color {
                a: 0.65,
                ..p.bg_elevated
            })),
            text_color: p.text_primary,
            border: Border {
                color: border_color,
                width: if selected { 2.0 } else { 1.0 },
                radius: Radius::from(7.0),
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
            } => p.accent,
            _ => p.border,
        };

        let rail = scrollable::Rail {
            background: Some(Background::Color(Color {
                a: 0.45,
                ..p.bg_sidebar
            })),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(6.0),
            },
            scroller: scrollable::Scroller {
                background: Background::Color(scroller_color),
                border: Border {
                    color: p.border,
                    width: 1.0,
                    radius: Radius::from(5.0),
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
                    color: p.border,
                    width: 1.0,
                    radius: Radius::from(6.0),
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
            a: 0.65,
            ..p.bg_sidebar
        }),
        bar: Background::Color(p.accent),
        border: Border {
            color: Color { a: 0.55, ..p.trim },
            width: 1.0,
            radius: Radius::from(999.0),
        },
    }
}
