//! Warcraft textured stone, carved wood, filigree & 9-slice button surfaces via Iced Canvas.

use iced::border::Radius;
use iced::mouse;
use iced::widget::canvas::{self, gradient};
use iced::widget::image::FilterMethod;
use iced::widget::{button, canvas as canvas_widget, image as image_widget, stack};
use iced::{Color, ContentFit, Element, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::ui::theme::{self, ExpansionTheme, ThemePalette};
use crate::ui::warcraft_assets::{self, WcButtonTone};

const BRONZE_FRAME: Color = Color::from_rgb8(0x59, 0x44, 0x2A);
const BRONZE_SIDEBAR: Color = Color::from_rgb8(0x5C, 0x46, 0x29);
const BRONZE_RECESSED: Color = Color::from_rgb8(0x6C, 0x53, 0x32);
const BRONZE_BRAND: Color = Color::from_rgb8(0x8A, 0x6B, 0x3D);
const BRONZE_HOVER: Color = Color::from_rgb8(0x9E, 0x7C, 0x48);
const GOLD_ACTIVE_NAV: Color = Color::from_rgb8(0xD4, 0xA6, 0x52);
const AMBER_MANUAL_GLOW: Color = Color::from_rgb8(0xD9, 0x77, 0x06);
const AMBER_MANUAL_BORDER: Color = Color::from_rgb8(0xD9, 0x9B, 0x38);
const AMBER_GEM_LIGHT: Color = Color::from_rgb8(0xFE, 0xF3, 0xC7);

#[derive(Debug, Clone, Copy)]
pub enum OrnateKind {
    WarcraftSidebar,
    BrandPlaque,
    MainStoneFrame {
        show_atmosphere: bool,
    },
    WoodCard,
    StonePanel,
    WoodBar,
    UpdateCard {
        is_manual: bool,
    },
    ActiveNav,
    ActiveClient,
    WarcraftButton {
        tone: WcButtonTone,
        disabled: bool,
        hero_glow: bool,
    },
}

#[derive(Debug, Default)]
pub struct HoverState {
    hovered: bool,
    pressed: bool,
}

pub struct OrnateSurface {
    pub kind: OrnateKind,
    pub palette: ThemePalette,
}

fn texture_for(kind: OrnateKind) -> Option<iced::widget::image::Handle> {
    let a = warcraft_assets::assets();
    match kind {
        OrnateKind::WarcraftSidebar => Some(a.sidebar_stone.clone()),
        OrnateKind::BrandPlaque => Some(a.sidebar_header.clone()),
        OrnateKind::MainStoneFrame { .. } => Some(a.main_stone_frame.clone()),
        OrnateKind::WoodCard => Some(a.wood_card.clone()),
        OrnateKind::StonePanel => Some(a.stone_tile.clone()),
        OrnateKind::WoodBar => Some(a.wood_bar.clone()),
        OrnateKind::UpdateCard { .. } => Some(a.wood_card_ornate.clone()),
        OrnateKind::ActiveNav | OrnateKind::ActiveClient | OrnateKind::WarcraftButton { .. } => {
            None
        }
    }
}

pub fn wrap_ornate<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    kind: OrnateKind,
    palette: ThemePalette,
    width: Length,
) -> Element<'a, M> {
    wrap_ornate_sized(content, kind, palette, width, Length::Shrink)
}

pub fn wrap_ornate_sized<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    kind: OrnateKind,
    palette: ThemePalette,
    width: Length,
    height: Length,
) -> Element<'a, M> {
    let content: Element<'a, M> = content.into();
    let overlay = canvas_widget(OrnateSurface { kind, palette })
        .width(Length::Fill)
        .height(Length::Fill);

    // Strictly separate raster texture (layer 0) under vector canvas (layer 1)
    // because Iced 0.14 wgpu draws frame.draw_image above frame.fill/stroke in one Frame.
    let mut s = stack![content].push_under(overlay);
    if let Some(handle) = texture_for(kind) {
        let bg_tex = image_widget(handle)
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Fill);
        s = s.push_under(bg_tex);
    }

    s.width(width).height(height).into()
}

pub fn wc_button<'a, M: 'a + Clone>(
    content: impl Into<Element<'a, M>>,
    tone: WcButtonTone,
    disabled: bool,
    hero_glow: bool,
    padding: [u16; 2],
    on_press: Option<M>,
) -> Element<'a, M> {
    let effective_on_press = if disabled { None } else { on_press };
    let btn = button(content)
        .padding(padding)
        .style(theme::wc_button_overlay_style(tone.text_color(), disabled))
        .on_press_maybe(effective_on_press);

    let palette = match tone {
        WcButtonTone::HeroForever => ExpansionTheme::Forever.palette(),
        WcButtonTone::HeroClassic => ExpansionTheme::Classic.palette(),
        _ => ExpansionTheme::Midnight.palette(),
    };

    wrap_ornate(
        btn,
        OrnateKind::WarcraftButton {
            tone,
            disabled,
            hero_glow,
        },
        palette,
        Length::Shrink,
    )
}

impl<Message> canvas::Program<Message> for OrnateSurface {
    type State = HoverState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let tracks_hover = matches!(
            self.kind,
            OrnateKind::WoodCard
                | OrnateKind::UpdateCard { .. }
                | OrnateKind::ActiveNav
                | OrnateKind::WarcraftButton {
                    disabled: false,
                    ..
                }
        );
        if !tracks_hover {
            return None;
        }
        match event {
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // `Stack` levitates the cursor while hovering interactive child buttons/pickers,
                // so land it before testing bounds so the whole card stays highlighted.
                let now = cursor.land().is_over(bounds);
                if now != state.hovered {
                    state.hovered = now;
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::CursorLeft) => {
                let changed = state.hovered || state.pressed;
                state.hovered = false;
                state.pressed = false;
                if changed {
                    Some(canvas::Action::request_redraw())
                } else {
                    None
                }
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if matches!(
                    self.kind,
                    OrnateKind::WarcraftButton {
                        disabled: false,
                        ..
                    }
                ) =>
            {
                if cursor.land().is_over(bounds) && !state.pressed {
                    state.pressed = true;
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if matches!(
                    self.kind,
                    OrnateKind::WarcraftButton {
                        disabled: false,
                        ..
                    }
                ) =>
            {
                if state.pressed {
                    state.pressed = false;
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        if w < 4.0 || h < 4.0 {
            return vec![frame.into_geometry()];
        }

        match self.kind {
            OrnateKind::WarcraftSidebar => {
                draw_warcraft_sidebar(&mut frame, w, h, self.palette);
            }
            OrnateKind::BrandPlaque => {
                draw_brand_plaque(&mut frame, w, h, self.palette);
            }
            OrnateKind::MainStoneFrame { show_atmosphere } => {
                draw_main_stone_frame(&mut frame, w, h, self.palette, show_atmosphere);
            }
            OrnateKind::WoodCard => {
                draw_wood_card(&mut frame, w, h, self.palette, state.hovered);
            }
            OrnateKind::StonePanel => {
                draw_stone_panel(&mut frame, w, h, self.palette);
            }
            OrnateKind::WoodBar => {
                draw_wood_bar(&mut frame, w, h);
            }
            OrnateKind::UpdateCard { is_manual } => {
                draw_update_card(&mut frame, w, h, self.palette, is_manual, state.hovered);
            }
            OrnateKind::ActiveNav => {
                draw_active_nav(&mut frame, w, h, self.palette, state.hovered);
            }
            OrnateKind::ActiveClient => {
                draw_active_client(&mut frame, w, h, self.palette);
            }
            OrnateKind::WarcraftButton {
                tone,
                disabled,
                hero_glow,
            } => {
                draw_warcraft_button(
                    &mut frame,
                    w,
                    h,
                    self.palette,
                    tone,
                    disabled,
                    hero_glow,
                    state.hovered,
                    state.pressed,
                );
            }
        }

        vec![frame.into_geometry()]
    }
}

fn draw_radial_glow(
    frame: &mut canvas::Frame,
    center: Point,
    rx: f32,
    ry: f32,
    color: Color,
    peak_alpha: f32,
) {
    if rx < 2.0 || ry < 2.0 || peak_alpha <= 0.001 {
        return;
    }
    const STEPS: usize = 10;
    frame.with_save(|frame| {
        frame.translate(Vector::new(center.x, center.y));
        frame.scale_nonuniform(Vector::new(rx, ry));
        for i in (1..=STEPS).rev() {
            let frac = i as f32 / STEPS as f32;
            let falloff = (1.15 - frac * 0.65).clamp(0.15, 1.0);
            let a = ((peak_alpha / 6.5) * falloff).clamp(0.0, 0.25);
            let disk = canvas::Path::circle(Point::ORIGIN, frac);
            frame.fill(&disk, Color { a, ..color });
        }
    });
}

fn draw_warcraft_sidebar(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette) {
    let rect = canvas::Path::rectangle(Point::ORIGIN, Size::new(w, h));

    // Light vignette so sidebar typography stays sharp while cracked stone stays natural.
    let vig = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(0.0, Color::from_rgba(0.03, 0.025, 0.04, 0.10))
        .add_stop(0.48, Color::from_rgba(0.03, 0.025, 0.04, 0.16))
        .add_stop(1.0, Color::from_rgba(0.02, 0.015, 0.03, 0.26));
    frame.fill(&rect, vig);

    // Subtle expansion stone wash & soft radial blooms.
    frame.fill(
        &rect,
        Color {
            a: 0.06,
            ..p.accent_deep
        },
    );

    draw_radial_glow(
        frame,
        Point::new(w * 0.50, h * 0.24),
        w * 0.72,
        h * 0.25,
        p.accent,
        0.14,
    );
    draw_radial_glow(
        frame,
        Point::new(w * 0.52, h * 0.75),
        w * 0.68,
        h * 0.25,
        p.accent,
        0.18,
    );

    // Subtle bronze divider on right edge.
    let right_border = canvas::Path::line(Point::new(w - 0.6, 0.0), Point::new(w - 0.6, h));
    frame.stroke(
        &right_border,
        canvas::Stroke::default()
            .with_color(BRONZE_SIDEBAR)
            .with_width(1.2),
    );
}

fn draw_brand_plaque(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette) {
    let inset = 1.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);

    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );

    // Light darkening veil + subtle ambient radial expansion glow (no lightning bolts).
    let veil = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(0.0, Color::from_rgba(0.04, 0.03, 0.05, 0.06))
        .add_stop(1.0, Color::from_rgba(0.02, 0.015, 0.03, 0.14));
    frame.fill(&rect, veil);

    draw_radial_glow(
        frame,
        Point::new(w * 0.65, h * 0.50),
        cw * 0.48,
        ch * 0.55,
        p.accent,
        0.13,
    );

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(Color {
                a: 0.55,
                ..BRONZE_BRAND
            })
            .with_width(1.0),
    );
}

fn draw_main_stone_frame(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    show_atmosphere: bool,
) {
    let full_rect = canvas::Path::rectangle(Point::ORIGIN, Size::new(w, h));

    // Very light veil so the real painted stone frame & corner filigree shine just like v1.
    let veil = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(0.0, Color::from_rgba(0.03, 0.025, 0.04, 0.08))
        .add_stop(0.5, Color::from_rgba(0.03, 0.025, 0.04, 0.12))
        .add_stop(1.0, Color::from_rgba(0.02, 0.018, 0.03, 0.18));
    frame.fill(&full_rect, veil);

    // Subtle expansion stone wash.
    frame.fill(
        &full_rect,
        Color {
            a: 0.05,
            ..p.accent_deep
        },
    );

    if show_atmosphere {
        draw_radial_glow(
            frame,
            Point::new(w * 0.50, 24.0),
            w * 0.44,
            h * 0.26,
            p.accent,
            0.15,
        );
        draw_radial_glow(
            frame,
            Point::new(w * 0.16, h * 0.46),
            w * 0.34,
            h * 0.30,
            p.accent,
            0.09,
        );
        draw_radial_glow(
            frame,
            Point::new(w * 0.84, h * 0.70),
            w * 0.36,
            h * 0.32,
            p.accent,
            0.10,
        );
        draw_radial_glow(
            frame,
            Point::new(w * 0.50, h - 22.0),
            w * 0.36,
            h * 0.20,
            p.accent,
            0.12,
        );
    }
}

fn draw_wood_card(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette, hovered: bool) {
    let inset = 1.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);

    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );

    // Darken the weathered wood grain cleanly so white addon titles and Warcraft slots pop.
    let veil = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(
            0.0,
            Color::from_rgba8(0x14, 0x0F, 0x0C, if hovered { 0.22 } else { 0.30 }),
        )
        .add_stop(
            1.0,
            Color::from_rgba8(0x0B, 0x08, 0x07, if hovered { 0.40 } else { 0.50 }),
        );
    frame.fill(&rect, veil);

    if cw > 12.0 {
        let top_bevel = canvas::Path::line(
            Point::new(inset + 3.0, inset + 1.0),
            Point::new(w - inset - 3.0, inset + 1.0),
        );
        frame.stroke(
            &top_bevel,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(1.0, 0.88, 0.64, 0.10))
                .with_width(0.8),
        );
    }

    if hovered {
        let hover_wash = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
            .add_stop(0.0, Color { a: 0.06, ..p.trim })
            .add_stop(
                1.0,
                Color {
                    a: 0.06,
                    ..p.accent
                },
            );
        frame.fill(&rect, hover_wash);
    }

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(if hovered { BRONZE_HOVER } else { BRONZE_FRAME })
            .with_width(1.2),
    );
}

fn draw_stone_panel(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette) {
    let inset = 1.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);

    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );
    let veil = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(0.0, Color::from_rgba(0.04, 0.035, 0.045, 0.10))
        .add_stop(1.0, Color::from_rgba(0.025, 0.02, 0.03, 0.18));
    frame.fill(&rect, veil);
    frame.fill(
        &rect,
        Color {
            a: 0.06,
            ..p.accent_deep
        },
    );

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(BRONZE_FRAME)
            .with_width(1.0),
    );
}

fn draw_wood_bar(frame: &mut canvas::Frame, w: f32, h: f32) {
    let inset = 1.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);

    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );
    let recessed_veil = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(0.0, Color::from_rgba8(0x10, 0x0C, 0x0A, 0.46))
        .add_stop(1.0, Color::from_rgba8(0x0A, 0x08, 0x07, 0.60));
    frame.fill(&rect, recessed_veil);

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(BRONZE_RECESSED)
            .with_width(1.0),
    );
}

fn draw_update_card(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    is_manual: bool,
    hovered: bool,
) {
    let inset = 3.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);

    let (glow_col, border_col, gem_trim, gem_core, gem_light) = if is_manual {
        (
            AMBER_MANUAL_GLOW,
            AMBER_MANUAL_BORDER,
            AMBER_MANUAL_BORDER,
            AMBER_MANUAL_GLOW,
            AMBER_GEM_LIGHT,
        )
    } else {
        (p.accent, p.accent_bright, p.trim, p.accent, p.gem_light)
    };

    // Subtle outer glow halo.
    let outer_halo = canvas::Path::rounded_rectangle(
        Point::new(1.5, 1.5),
        Size::new((w - 3.0).max(1.0), (h - 3.0).max(1.0)),
        Radius::from(5.0),
    );
    frame.stroke(
        &outer_halo,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 0.26 } else { 0.18 },
                ..glow_col
            })
            .with_width(2.5),
    );

    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );

    // Deepen weathered wood grain + subtle warm glow wash while keeping ornate corners sharp.
    let veil = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(
            0.0,
            Color::from_rgba8(0x14, 0x0F, 0x0D, if hovered { 0.20 } else { 0.28 }),
        )
        .add_stop(
            1.0,
            Color::from_rgba8(0x0B, 0x08, 0x08, if hovered { 0.38 } else { 0.46 }),
        );
    frame.fill(&rect, veil);

    let wash = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(
            0.0,
            Color {
                a: if hovered { 0.18 } else { 0.12 },
                ..glow_col
            },
        )
        .add_stop(
            0.5,
            Color {
                a: 0.04,
                ..glow_col
            },
        )
        .add_stop(
            1.0,
            Color {
                a: if hovered { 0.20 } else { 0.14 },
                ..glow_col
            },
        );
    frame.fill(&rect, wash);

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 0.96 } else { 0.86 },
                ..border_col
            })
            .with_width(1.4),
    );

    // Subtle corner diamond gems.
    if cw > 24.0 && ch > 24.0 {
        let gem_r = 3.0;
        let g_off = inset + 4.5;
        for pt in [
            Point::new(g_off, g_off),
            Point::new(w - g_off, g_off),
            Point::new(g_off, h - g_off),
            Point::new(w - g_off, h - g_off),
        ] {
            draw_diamond_gem(frame, pt, gem_r, gem_trim, gem_core, gem_light);
        }
    }
}

fn draw_active_nav(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette, hovered: bool) {
    let inset = 2.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);
    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );

    // Expansion glow halo.
    let halo = canvas::Path::rounded_rectangle(
        Point::new(0.5, 0.5),
        Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
        Radius::from(5.0),
    );
    frame.stroke(
        &halo,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 0.34 } else { 0.24 },
                ..p.accent
            })
            .with_width(3.0),
    );

    let boost = if hovered { 0.08 } else { 0.0 };
    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(
            0.0,
            Color {
                a: 0.44 + boost,
                ..p.accent
            },
        )
        .add_stop(
            0.55,
            Color {
                a: 0.72 + boost,
                ..p.accent_deep
            },
        )
        .add_stop(
            1.0,
            Color {
                a: 0.84 + boost,
                ..p.bg_elevated
            },
        );
    frame.fill(&rect, bg_grad);

    if cw > 12.0 {
        let sheen = canvas::Path::line(
            Point::new(inset + 4.0, inset + 1.5),
            Point::new(w - inset - 4.0, inset + 1.5),
        );
        frame.stroke(
            &sheen,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(1.0, 0.94, 0.80, 0.28))
                .with_width(1.0),
        );
    }

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 1.0 } else { 0.94 },
                ..GOLD_ACTIVE_NAV
            })
            .with_width(1.4),
    );

    // Side diamond gems.
    if ch > 10.0 {
        let gem_r = 3.0;
        draw_diamond_gem(
            frame,
            Point::new(inset + 1.0, h * 0.5),
            gem_r,
            GOLD_ACTIVE_NAV,
            p.accent,
            p.gem_light,
        );
        draw_diamond_gem(
            frame,
            Point::new(w - inset - 1.0, h * 0.5),
            gem_r,
            GOLD_ACTIVE_NAV,
            p.accent,
            p.gem_light,
        );
    }
}

fn draw_active_client(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette) {
    let inset = 2.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);
    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(4.0),
    );

    let halo = canvas::Path::rounded_rectangle(
        Point::new(0.5, 0.5),
        Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
        Radius::from(5.0),
    );
    frame.stroke(
        &halo,
        canvas::Stroke::default()
            .with_color(Color {
                a: 0.26,
                ..p.accent
            })
            .with_width(3.0),
    );

    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(
            0.0,
            Color {
                a: 0.34,
                ..p.accent
            },
        )
        .add_stop(
            0.6,
            Color {
                a: 0.62,
                ..p.accent_deep
            },
        )
        .add_stop(
            1.0,
            Color {
                a: 0.80,
                ..p.bg_elevated
            },
        );
    frame.fill(&rect, bg_grad);

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(p.accent_bright)
            .with_width(1.4),
    );
}

fn draw_image_rect(
    frame: &mut canvas::Frame,
    handle: &iced::widget::image::Handle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
) {
    if w <= 0.2 || h <= 0.2 {
        return;
    }
    let img = canvas::Image::new(handle.clone())
        .filter_method(FilterMethod::Linear)
        .opacity(opacity);
    frame.draw_image(Rectangle::new(Point::new(x, y), Size::new(w, h)), img);
}

#[allow(clippy::too_many_arguments)]
fn draw_warcraft_button(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    tone: WcButtonTone,
    disabled: bool,
    hero_glow: bool,
    hovered: bool,
    pressed: bool,
) {
    let halo_col = match tone {
        WcButtonTone::HeroMidnight => ExpansionTheme::Midnight.palette().accent,
        WcButtonTone::HeroForever => ExpansionTheme::Forever.palette().accent,
        WcButtonTone::HeroClassic => ExpansionTheme::Classic.palette().accent,
        WcButtonTone::Blue => Color::from_rgb8(0x3B, 0x82, 0xF6),
        WcButtonTone::Crimson => Color::from_rgb8(0xB9, 0x1C, 0x1C),
        WcButtonTone::Bronze | WcButtonTone::Brass => p.trim,
        _ => p.accent,
    };

    if hero_glow && !disabled {
        let outer = canvas::Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            Radius::from(4.5),
        );
        frame.stroke(
            &outer,
            canvas::Stroke::default()
                .with_color(Color {
                    a: if pressed {
                        0.16
                    } else if hovered {
                        0.45
                    } else {
                        0.30
                    },
                    ..halo_col
                })
                .with_width(4.0),
        );
    } else if matches!(tone, WcButtonTone::Blue) && !disabled {
        let outer = canvas::Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            Radius::from(4.5),
        );
        frame.stroke(
            &outer,
            canvas::Stroke::default()
                .with_color(Color::from_rgba8(
                    0x3B,
                    0x82,
                    0xF6,
                    if pressed {
                        0.12
                    } else if hovered {
                        0.38
                    } else {
                        0.24
                    },
                ))
                .with_width(2.8),
        );
    }

    // Carved outer recessed slot well so every button reads as seated inside a wooden/stone socket.
    let slot_bg =
        canvas::Path::rounded_rectangle(Point::ORIGIN, Size::new(w, h), Radius::from(4.5));
    frame.fill(&slot_bg, Color::from_rgba8(0x07, 0x05, 0x07, 0.94));

    let slot_rim = canvas::Path::rounded_rectangle(
        Point::new(0.5, 0.5),
        Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
        Radius::from(4.5),
    );
    frame.stroke(
        &slot_rim,
        canvas::Stroke::default()
            .with_color(Color::from_rgba8(0x52, 0x41, 0x2B, 0.80))
            .with_width(1.0),
    );

    if w > 12.0 {
        let bottom_lip = canvas::Path::line(Point::new(3.5, h - 0.5), Point::new(w - 3.5, h - 0.5));
        frame.stroke(
            &bottom_lip,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(0.86, 0.72, 0.48, 0.28))
                .with_width(0.9),
        );
    }

    // Raised vs depressed 9-slice cap seated inside the carved slot (physically enters on click).
    let bx = 2.0;
    let by = if pressed && !disabled { 2.5 } else { 1.0 };
    let bw = (w - 4.0).max(4.0);
    let bh = (h - 3.5).max(4.0);

    let a = warcraft_assets::assets();
    let slice = if disabled {
        &a.buttons[&tone]
    } else if pressed {
        &a.buttons_pressed[&tone]
    } else if hovered {
        &a.buttons_hover[&tone]
    } else {
        &a.buttons[&tone]
    };
    let opacity = if disabled { 0.55 } else { 1.0 };

    let sx = 11.0_f32.min(bw * 0.34).max(3.0);
    let sy = 6.5_f32.min(bh * 0.34).max(3.0);
    let mw = (bw - 2.0 * sx).max(0.0);
    let mh = (bh - 2.0 * sy).max(0.0);

    if mw > 0.0 && mh > 0.0 {
        draw_image_rect(
            frame,
            &slice.c,
            bx + sx - 0.5,
            by + sy - 0.5,
            mw + 1.0,
            mh + 1.0,
            opacity,
        );
    }
    if mw > 0.0 {
        draw_image_rect(
            frame,
            &slice.t,
            bx + sx - 0.5,
            by,
            mw + 1.0,
            sy + 0.5,
            opacity,
        );
        draw_image_rect(
            frame,
            &slice.b,
            bx + sx - 0.5,
            by + bh - sy - 0.5,
            mw + 1.0,
            sy + 0.5,
            opacity,
        );
    }
    if mh > 0.0 {
        draw_image_rect(
            frame,
            &slice.l,
            bx,
            by + sy - 0.5,
            sx + 0.5,
            mh + 1.0,
            opacity,
        );
        draw_image_rect(
            frame,
            &slice.r,
            bx + bw - sx - 0.5,
            by + sy - 0.5,
            sx + 0.5,
            mh + 1.0,
            opacity,
        );
    }

    draw_image_rect(frame, &slice.tl, bx, by, sx, sy, opacity);
    draw_image_rect(frame, &slice.tr, bx + bw - sx, by, sx, sy, opacity);
    draw_image_rect(frame, &slice.bl, bx, by + bh - sy, sx, sy, opacity);
    draw_image_rect(
        frame,
        &slice.br,
        bx + bw - sx,
        by + bh - sy,
        sx,
        sy,
        opacity,
    );
}

fn draw_diamond_gem(
    frame: &mut canvas::Frame,
    center: Point,
    radius: f32,
    trim: Color,
    core: Color,
    light: Color,
) {
    let outer = canvas::Path::new(|b| {
        b.move_to(Point::new(center.x, center.y - radius));
        b.line_to(Point::new(center.x + radius, center.y));
        b.line_to(Point::new(center.x, center.y + radius));
        b.line_to(Point::new(center.x - radius, center.y));
        b.close();
    });
    frame.fill(&outer, Color { a: 0.98, ..trim });

    let r_mid = (radius * 0.68).max(1.1);
    let mid = canvas::Path::new(|b| {
        b.move_to(Point::new(center.x, center.y - r_mid));
        b.line_to(Point::new(center.x + r_mid, center.y));
        b.line_to(Point::new(center.x, center.y + r_mid));
        b.line_to(Point::new(center.x - r_mid, center.y));
        b.close();
    });
    frame.fill(&mid, Color { a: 0.98, ..core });

    let r_spec = (radius * 0.34).max(0.7);
    let spec = canvas::Path::new(|b| {
        b.move_to(Point::new(center.x, center.y - r_spec));
        b.line_to(Point::new(center.x + r_spec, center.y));
        b.line_to(Point::new(center.x, center.y + r_spec));
        b.line_to(Point::new(center.x - r_spec, center.y));
        b.close();
    });
    frame.fill(&spec, Color { a: 0.95, ..light });
}
