//! GPU-rendered Liquid Glass surfaces and ornate fantasy filigree borders/buttons via Iced Canvas.

use iced::border::Radius;
use iced::mouse;
use iced::widget::canvas::{self, gradient};
use iced::widget::{canvas as canvas_widget, stack};
use iced::{Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};

use crate::ui::theme::ThemePalette;

#[derive(Debug, Clone, Copy)]
pub enum OrnateKind {
    LiquidGlassSidebar,
    LiquidGlassCard,
    UpdateCard { is_manual: bool },
    ActiveNav,
    OrnateButton { disabled: bool },
}

#[derive(Debug, Default)]
pub struct HoverState {
    hovered: bool,
}

pub struct OrnateSurface {
    pub kind: OrnateKind,
    pub palette: ThemePalette,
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
    let backdrop = canvas_widget(OrnateSurface { kind, palette })
        .width(Length::Fill)
        .height(Length::Fill);

    stack![content]
        .push_under(backdrop)
        .width(width)
        .height(height)
        .into()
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
        if matches!(self.kind, OrnateKind::LiquidGlassSidebar) {
            return None;
        }
        match event {
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. })
            | canvas::Event::Mouse(mouse::Event::CursorLeft) => {
                // `Stack` levitates the cursor while hovering interactive child buttons/pickers,
                // so land it before testing bounds so the whole card stays highlighted.
                let now = cursor.land().is_over(bounds);
                if now != state.hovered {
                    state.hovered = now;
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
            OrnateKind::LiquidGlassSidebar => {
                draw_liquid_glass_sidebar(&mut frame, w, h, self.palette);
            }
            OrnateKind::LiquidGlassCard => {
                draw_liquid_glass_card(&mut frame, w, h, self.palette, state.hovered);
            }
            OrnateKind::UpdateCard { is_manual } => {
                draw_update_card(&mut frame, w, h, self.palette, is_manual, state.hovered);
            }
            OrnateKind::ActiveNav => {
                draw_active_nav(&mut frame, w, h, self.palette, state.hovered);
            }
            OrnateKind::OrnateButton { disabled } => {
                draw_ornate_button(&mut frame, w, h, self.palette, disabled, state.hovered);
            }
        }

        vec![frame.into_geometry()]
    }
}

fn draw_liquid_glass_sidebar(frame: &mut canvas::Frame, w: f32, h: f32, p: ThemePalette) {
    let rect = canvas::Path::rectangle(Point::ORIGIN, Size::new(w, h));

    // Translucent frosted Liquid Glass allowing full-bleed expansion keyart to show through.
    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w * 0.65, h))
        .add_stop(0.0, Color { a: 0.36, ..p.bg_elevated })
        .add_stop(0.50, Color { a: 0.38, ..p.bg_sidebar })
        .add_stop(1.0, Color { a: 0.48, ..p.bg_card });
    frame.fill(&rect, bg_grad);

    // Subtle inner diagonal accent bounce glow along lower-right glass edge.
    let bounce_grad = gradient::Linear::new(Point::new(w * 0.25, h * 0.45), Point::new(w, h))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(1.0, Color { a: 0.12, ..p.accent });
    frame.fill(&rect, bounce_grad);

    // Top specular glass highlight edge.
    if w > 8.0 {
        let top_line = canvas::Path::line(Point::new(0.0, 0.5), Point::new(w - 1.0, 0.5));
        frame.stroke(
            &top_line,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.22))
                .with_width(1.0),
        );
    }

    // Crisp translucent right-edge glass divider + soft inner edge reflection.
    let inner_ref = canvas::Path::line(Point::new(w - 2.0, 0.0), Point::new(w - 2.0, h));
    frame.stroke(
        &inner_ref,
        canvas::Stroke::default()
            .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))
            .with_width(1.0),
    );
    let right_edge = canvas::Path::line(Point::new(w - 0.5, 0.0), Point::new(w - 0.5, h));
    frame.stroke(
        &right_edge,
        canvas::Stroke::default()
            .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.18))
            .with_width(1.0),
    );
}

fn draw_liquid_glass_card(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    hovered: bool,
) {
    let inset = 1.5;
    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new((w - 2.0 * inset).max(1.0), (h - 2.0 * inset).max(1.0)),
        Radius::from(10.0),
    );

    if hovered {
        let halo_rect = canvas::Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new((w - 1.0).max(1.0), (h - 1.0).max(1.0)),
            Radius::from(11.0),
        );
        frame.stroke(
            &halo_rect,
            canvas::Stroke::default()
                .with_color(Color { a: 0.22, ..p.accent })
                .with_width(3.2),
        );
    }

    let (top_a, bot_a, bounce_a, rim_col, rim_w, spec_a) = if hovered {
        (
            0.56,
            0.70,
            0.26,
            Color { a: 0.62, ..p.accent },
            1.4,
            0.38,
        )
    } else {
        (
            0.42,
            0.58,
            0.12,
            Color::from_rgba(1.0, 1.0, 1.0, 0.13),
            1.0,
            0.22,
        )
    };

    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(0.0, Color { a: top_a, ..p.bg_elevated })
        .add_stop(1.0, Color { a: bot_a, ..p.bg_card });
    frame.fill(&rect, bg_grad);

    // Subtle bottom inner bounce glow tinted with the active expansion accent.
    let bounce_grad = gradient::Linear::new(Point::new(0.0, h * 0.50), Point::new(0.0, h))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(1.0, Color { a: bounce_a, ..p.accent });
    frame.fill(&rect, bounce_grad);

    // Crisp outer glass rim (illuminates cleanly across full card on hover).
    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(rim_col)
            .with_width(rim_w),
    );

    // Top specular liquid highlight line.
    if w > 24.0 {
        let top_line = canvas::Path::line(Point::new(11.0, 2.5), Point::new(w - 11.0, 2.5));
        frame.stroke(
            &top_line,
            canvas::Stroke::default()
                .with_color(Color::from_rgba(1.0, 1.0, 1.0, spec_a))
                .with_width(1.0),
        );
    }
}

fn draw_update_card(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    is_manual: bool,
    hovered: bool,
) {
    let inset = 4.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);
    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(10.0),
    );

    // Keep rich expansion-themed glass interior for both automatic and manual updates.
    let trim_col = p.trim;
    let accent_col = p.accent;
    let hover_boost = if hovered { 0.08 } else { 0.0 };

    // Multi-layered outer ambient glow halo around the ornate border.
    let outer_halo = canvas::Path::rounded_rectangle(
        Point::new(1.5, 1.5),
        Size::new((w - 3.0).max(1.0), (h - 3.0).max(1.0)),
        Radius::from(12.0),
    );
    frame.stroke(
        &outer_halo,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 0.22 } else { 0.14 },
                ..accent_col
            })
            .with_width(5.0),
    );
    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 0.36 } else { 0.24 },
                ..accent_col
            })
            .with_width(2.4),
    );

    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(0.0, Color { a: 0.54 + hover_boost, ..p.update_bg })
        .add_stop(0.55, Color { a: 0.62 + hover_boost, ..p.bg_elevated })
        .add_stop(1.0, Color { a: 0.68 + hover_boost, ..p.bg_card });
    frame.fill(&rect, bg_grad);

    // Subtle faint concentric arcane rune rings tucked in the lower-left interior.
    if cw > 90.0 && ch > 70.0 {
        let ring_center = Point::new(inset + 52.0, h - inset - 32.0);
        for radius in [34.0, 48.0] {
            let circle = canvas::Path::circle(ring_center, radius);
            frame.stroke(
                &circle,
                canvas::Stroke::default()
                    .with_color(Color {
                        a: if is_manual { 0.05 } else { 0.075 },
                        ..accent_col
                    })
                    .with_width(1.0),
            );
        }
    }

    // Upper liquid sheen + bottom inner theme refraction glow.
    let sheen = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h * 0.45))
        .add_stop(
            0.0,
            Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.16 } else { 0.11 }),
        )
        .add_stop(1.0, Color::TRANSPARENT);
    frame.fill(&rect, sheen);

    let glow = gradient::Linear::new(Point::new(0.0, h * 0.50), Point::new(0.0, h))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(
            1.0,
            Color {
                a: if hovered { 0.32 } else { 0.24 },
                ..accent_col
            },
        );
    frame.fill(&rect, glow);

    // Inner hairline filigree frame.
    if cw > 14.0 && ch > 14.0 {
        let inner = canvas::Path::rounded_rectangle(
            Point::new(inset + 4.0, inset + 4.0),
            Size::new(cw - 8.0, ch - 8.0),
            Radius::from(7.0),
        );
        frame.stroke(
            &inner,
            canvas::Stroke::default()
                .with_color(Color { a: 0.30, ..trim_col })
                .with_width(0.85),
        );
    }

    // Crisp outer champagne gold frame.
    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 1.0 } else { 0.92 },
                ..trim_col
            })
            .with_width(1.6),
    );

    draw_corner_filigree(frame, inset, inset, w - inset, h - inset, 12.0, trim_col);
    draw_center_notches(frame, w, h, inset, trim_col);

    // 4 faceted glowing diamond gems (top, bottom, left, right).
    let gem_r = if hovered { 4.2 } else { 3.8 };
    draw_diamond_gem(frame, Point::new(w * 0.5, inset), gem_r, trim_col, accent_col);
    draw_diamond_gem(
        frame,
        Point::new(w * 0.5, h - inset),
        gem_r,
        trim_col,
        accent_col,
    );
    draw_diamond_gem(
        frame,
        Point::new(inset, h * 0.5),
        gem_r * 0.88,
        trim_col,
        accent_col,
    );
    draw_diamond_gem(
        frame,
        Point::new(w - inset, h * 0.5),
        gem_r * 0.88,
        trim_col,
        accent_col,
    );
}

fn draw_active_nav(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    hovered: bool,
) {
    let inset = 3.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);
    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(8.0),
    );

    let boost = if hovered { 0.08 } else { 0.0 };
    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(w, h))
        .add_stop(0.0, Color { a: 0.52 + boost, ..p.accent })
        .add_stop(0.55, Color { a: 0.68 + boost, ..p.accent_deep })
        .add_stop(1.0, Color { a: 0.56 + boost, ..p.bg_elevated });
    frame.fill(&rect, bg_grad);

    let top_sheen = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h * 0.5))
        .add_stop(
            0.0,
            Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.28 } else { 0.22 }),
        )
        .add_stop(1.0, Color::TRANSPARENT);
    frame.fill(&rect, top_sheen);

    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(Color {
                a: if hovered { 1.0 } else { 0.92 },
                ..p.trim
            })
            .with_width(1.3),
    );

    draw_corner_filigree(frame, inset, inset, w - inset, h - inset, 8.0, p.trim);

    let gem_r = 3.1;
    draw_diamond_gem(frame, Point::new(w * 0.5, inset), gem_r, p.trim, p.accent);
    draw_diamond_gem(
        frame,
        Point::new(w * 0.5, h - inset),
        gem_r,
        p.trim,
        p.accent,
    );
    draw_diamond_gem(
        frame,
        Point::new(inset, h * 0.5),
        gem_r * 0.88,
        p.trim,
        p.accent,
    );
    draw_diamond_gem(
        frame,
        Point::new(w - inset, h * 0.5),
        gem_r * 0.88,
        p.trim,
        p.accent,
    );
}

fn draw_ornate_button(
    frame: &mut canvas::Frame,
    w: f32,
    h: f32,
    p: ThemePalette,
    disabled: bool,
    hovered: bool,
) {
    let inset = 3.0;
    let cw = (w - 2.0 * inset).max(1.0);
    let ch = (h - 2.0 * inset).max(1.0);
    let rect = canvas::Path::rounded_rectangle(
        Point::new(inset, inset),
        Size::new(cw, ch),
        Radius::from(7.0),
    );

    let alpha_mul: f32 = if disabled {
        0.42
    } else if hovered {
        1.14
    } else {
        1.0
    };

    if !disabled && hovered {
        frame.stroke(
            &rect,
            canvas::Stroke::default()
                .with_color(Color { a: 0.36, ..p.accent })
                .with_width(3.2),
        );
    }

    let bg_grad = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h))
        .add_stop(0.0, Color { a: (0.62 * alpha_mul).min(1.0), ..p.accent })
        .add_stop(0.55, Color { a: (0.78 * alpha_mul).min(1.0), ..p.accent_deep })
        .add_stop(1.0, Color { a: (0.68 * alpha_mul).min(1.0), ..p.accent });
    frame.fill(&rect, bg_grad);

    if !disabled {
        let sheen = gradient::Linear::new(Point::new(0.0, 0.0), Point::new(0.0, h * 0.52))
            .add_stop(
                0.0,
                Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.42 } else { 0.30 }),
            )
            .add_stop(0.85, Color::from_rgba(1.0, 1.0, 1.0, 0.05))
            .add_stop(1.0, Color::TRANSPARENT);
        frame.fill(&rect, sheen);

        let bottom_glow = gradient::Linear::new(Point::new(0.0, h * 0.60), Point::new(0.0, h))
            .add_stop(0.0, Color::TRANSPARENT)
            .add_stop(
                1.0,
                Color {
                    a: if hovered { 0.42 } else { 0.32 },
                    ..p.trim
                },
            );
        frame.fill(&rect, bottom_glow);
    }

    let trim_col = Color {
        a: if disabled {
            0.45
        } else if hovered {
            1.0
        } else {
            0.94
        },
        ..p.trim
    };
    frame.stroke(
        &rect,
        canvas::Stroke::default()
            .with_color(trim_col)
            .with_width(1.4),
    );

    draw_corner_filigree(frame, inset, inset, w - inset, h - inset, 7.0, trim_col);

    if !disabled {
        let gem_r = if hovered { 3.1 } else { 2.9 };
        draw_diamond_gem(frame, Point::new(w * 0.5, inset), gem_r, trim_col, p.accent);
        draw_diamond_gem(
            frame,
            Point::new(w * 0.5, h - inset),
            gem_r,
            trim_col,
            p.accent,
        );
        draw_diamond_gem(
            frame,
            Point::new(inset, h * 0.5),
            gem_r * 0.88,
            trim_col,
            p.accent,
        );
        draw_diamond_gem(
            frame,
            Point::new(w - inset, h * 0.5),
            gem_r * 0.88,
            trim_col,
            p.accent,
        );
    }
}

fn draw_corner_filigree(
    frame: &mut canvas::Frame,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    len: f32,
    color: Color,
) {
    if (x1 - x0) < len * 2.5 || (y1 - y0) < len * 2.0 {
        return;
    }
    let stroke = canvas::Stroke::default()
        .with_color(Color { a: 0.96, ..color })
        .with_width(1.45);
    let inner_stroke = canvas::Stroke::default()
        .with_color(Color { a: 0.55, ..color })
        .with_width(1.0);

    let tl = canvas::Path::new(|b| {
        b.move_to(Point::new(x0 + 2.0, y0 + len));
        b.line_to(Point::new(x0 + 2.0, y0 + 2.0));
        b.line_to(Point::new(x0 + len, y0 + 2.0));
    });
    let tl_in = canvas::Path::new(|b| {
        b.move_to(Point::new(x0 + 5.0, y0 + len * 0.6));
        b.line_to(Point::new(x0 + 5.0, y0 + 5.0));
        b.line_to(Point::new(x0 + len * 0.6, y0 + 5.0));
    });

    let tr = canvas::Path::new(|b| {
        b.move_to(Point::new(x1 - len, y0 + 2.0));
        b.line_to(Point::new(x1 - 2.0, y0 + 2.0));
        b.line_to(Point::new(x1 - 2.0, y0 + len));
    });
    let tr_in = canvas::Path::new(|b| {
        b.move_to(Point::new(x1 - len * 0.6, y0 + 5.0));
        b.line_to(Point::new(x1 - 5.0, y0 + 5.0));
        b.line_to(Point::new(x1 - 5.0, y0 + len * 0.6));
    });

    let bl = canvas::Path::new(|b| {
        b.move_to(Point::new(x0 + 2.0, y1 - len));
        b.line_to(Point::new(x0 + 2.0, y1 - 2.0));
        b.line_to(Point::new(x0 + len, y1 - 2.0));
    });
    let bl_in = canvas::Path::new(|b| {
        b.move_to(Point::new(x0 + 5.0, y1 - len * 0.6));
        b.line_to(Point::new(x0 + 5.0, y1 - 5.0));
        b.line_to(Point::new(x0 + len * 0.6, y1 - 5.0));
    });

    let br = canvas::Path::new(|b| {
        b.move_to(Point::new(x1 - len, y1 - 2.0));
        b.line_to(Point::new(x1 - 2.0, y1 - 2.0));
        b.line_to(Point::new(x1 - 2.0, y1 - len));
    });
    let br_in = canvas::Path::new(|b| {
        b.move_to(Point::new(x1 - len * 0.6, y1 - 5.0));
        b.line_to(Point::new(x1 - 5.0, y1 - 5.0));
        b.line_to(Point::new(x1 - 5.0, y1 - len * 0.6));
    });

    frame.stroke(&tl, stroke);
    frame.stroke(&tr, stroke);
    frame.stroke(&bl, stroke);
    frame.stroke(&br, stroke);
    frame.stroke(&tl_in, inner_stroke);
    frame.stroke(&tr_in, inner_stroke);
    frame.stroke(&bl_in, inner_stroke);
    frame.stroke(&br_in, inner_stroke);
}

fn draw_center_notches(frame: &mut canvas::Frame, w: f32, h: f32, inset: f32, color: Color) {
    if w < 60.0 {
        return;
    }
    let cx = w * 0.5;
    let stroke = canvas::Stroke::default()
        .with_color(Color { a: 0.90, ..color })
        .with_width(1.3);

    let top_notch = canvas::Path::new(|b| {
        b.move_to(Point::new(cx - 12.0, inset));
        b.line_to(Point::new(cx - 6.0, inset + 3.0));
        b.move_to(Point::new(cx + 12.0, inset));
        b.line_to(Point::new(cx + 6.0, inset + 3.0));
    });
    let bot_notch = canvas::Path::new(|b| {
        b.move_to(Point::new(cx - 12.0, h - inset));
        b.line_to(Point::new(cx - 6.0, h - inset - 3.0));
        b.move_to(Point::new(cx + 12.0, h - inset));
        b.line_to(Point::new(cx + 6.0, h - inset - 3.0));
    });
    frame.stroke(&top_notch, stroke);
    frame.stroke(&bot_notch, stroke);
}

fn draw_diamond_gem(
    frame: &mut canvas::Frame,
    center: Point,
    radius: f32,
    trim: Color,
    core: Color,
) {
    // Champagne gold outer diamond bezel.
    let outer = canvas::Path::new(|b| {
        b.move_to(Point::new(center.x, center.y - radius));
        b.line_to(Point::new(center.x + radius, center.y));
        b.line_to(Point::new(center.x, center.y + radius));
        b.line_to(Point::new(center.x - radius, center.y));
        b.close();
    });
    frame.fill(&outer, Color { a: 0.98, ..trim });

    // Vibrant colored gemstone core.
    let r_mid = (radius * 0.66).max(1.1);
    let mid = canvas::Path::new(|b| {
        b.move_to(Point::new(center.x, center.y - r_mid));
        b.line_to(Point::new(center.x + r_mid, center.y));
        b.line_to(Point::new(center.x, center.y + r_mid));
        b.line_to(Point::new(center.x - r_mid, center.y));
        b.close();
    });
    let gem_col = Color::from_rgba(
        (core.r + 0.16).min(1.0),
        (core.g + 0.14).min(1.0),
        (core.b + 0.22).min(1.0),
        0.98,
    );
    frame.fill(&mid, gem_col);

    // Crisp specular sparkle center facet.
    let r_spec = (radius * 0.34).max(0.8);
    let spec = canvas::Path::new(|b| {
        b.move_to(Point::new(center.x, center.y - r_spec));
        b.line_to(Point::new(center.x + r_spec, center.y));
        b.line_to(Point::new(center.x, center.y + r_spec));
        b.line_to(Point::new(center.x - r_spec, center.y));
        b.close();
    });
    frame.fill(&spec, Color::from_rgba(0.98, 0.95, 1.0, 0.95));
}
