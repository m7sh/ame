use std::f32::consts::TAU;

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2,
};

use crate::models::{LoopMode, Track, format_seconds};
use crate::theme::{ThemeColors, c32, c32a, lerp_rgb};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Shuffle,
    Loop,
    LoopOne,
    StopAfterOne,
    Heart,
    HeartFilled,
    VolumeHigh,
    VolumeMute,
    Search,
    Home,
    Explore,
    Radio,
    Library,
    Queue,
    Stats,
    Eq,
    Settings,
    Back,
    Forward,
    Plus,
    Trash,
    Close,
    Info,
    Sidebar,
    RightPanel,
    ArrowUp,
    ArrowDown,
    Refresh,
    Help,
    Expand,
    Collapse,
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    let sw = (r * 0.22).clamp(1.3, 2.2);
    let st = Stroke::new(sw, color);

    match icon {
        Icon::Play => {
            let pts = vec![
                pos2(c.x - r * 0.55, c.y - r * 0.85),
                pos2(c.x + r * 0.85, c.y),
                pos2(c.x - r * 0.55, c.y + r * 0.85),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Pause => {
            let w = r * 0.42;
            let h = r * 1.55;
            painter.rect_filled(
                Rect::from_center_size(pos2(c.x - r * 0.42, c.y), vec2(w, h)),
                CornerRadius::same(2),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(pos2(c.x + r * 0.42, c.y), vec2(w, h)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::Next => {
            let pts = vec![
                pos2(c.x - r * 0.72, c.y - r * 0.72),
                pos2(c.x + r * 0.35, c.y),
                pos2(c.x - r * 0.72, c.y + r * 0.72),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.rect_filled(
                Rect::from_center_size(pos2(c.x + r * 0.58, c.y), vec2(r * 0.26, r * 1.44)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::Prev => {
            let pts = vec![
                pos2(c.x + r * 0.72, c.y - r * 0.72),
                pos2(c.x - r * 0.35, c.y),
                pos2(c.x + r * 0.72, c.y + r * 0.72),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.rect_filled(
                Rect::from_center_size(pos2(c.x - r * 0.58, c.y), vec2(r * 0.26, r * 1.44)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::Shuffle => {
            painter.line_segment([pos2(c.x - r, c.y + r * 0.48), pos2(c.x - r * 0.25, c.y + r * 0.48)], st);
            painter.line_segment([pos2(c.x - r * 0.25, c.y + r * 0.48), pos2(c.x + r * 0.28, c.y - r * 0.48)], st);
            painter.line_segment([pos2(c.x + r * 0.28, c.y - r * 0.48), pos2(c.x + r * 0.9, c.y - r * 0.48)], st);
            painter.line_segment([pos2(c.x - r, c.y - r * 0.48), pos2(c.x - r * 0.25, c.y - r * 0.48)], st);
            painter.line_segment([pos2(c.x - r * 0.25, c.y - r * 0.48), pos2(c.x + r * 0.28, c.y + r * 0.48)], st);
            painter.line_segment([pos2(c.x + r * 0.28, c.y + r * 0.48), pos2(c.x + r * 0.9, c.y + r * 0.48)], st);
            // Arrowheads
            painter.line_segment([pos2(c.x + r * 0.58, c.y - r * 0.78), pos2(c.x + r * 0.92, c.y - r * 0.48)], st);
            painter.line_segment([pos2(c.x + r * 0.58, c.y - r * 0.18), pos2(c.x + r * 0.92, c.y - r * 0.48)], st);
            painter.line_segment([pos2(c.x + r * 0.58, c.y + r * 0.18), pos2(c.x + r * 0.92, c.y + r * 0.48)], st);
            painter.line_segment([pos2(c.x + r * 0.58, c.y + r * 0.78), pos2(c.x + r * 0.92, c.y + r * 0.48)], st);
        }
        Icon::Loop | Icon::LoopOne | Icon::StopAfterOne => {
            let b = Rect::from_center_size(c, vec2(r * 1.75, r * 1.15));
            painter.rect_stroke(b, CornerRadius::same(4), st, StrokeKind::Middle);
            if matches!(icon, Icon::LoopOne) {
                painter.text(c, Align2::CENTER_CENTER, "1", FontId::proportional(r * 1.05), color);
            } else if matches!(icon, Icon::StopAfterOne) {
                painter.rect_filled(Rect::from_center_size(c, vec2(r * 0.55, r * 0.55)), CornerRadius::same(1), color);
            }
        }
        Icon::Heart | Icon::HeartFilled => {
            let filled = matches!(icon, Icon::HeartFilled);
            let pts: Vec<Pos2> = (0..24)
                .map(|i| {
                    let t = (i as f32 / 24.0) * TAU;
                    let x = 16.0 * t.sin().powi(3);
                    let y = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                    pos2(c.x + x * r * 0.056, c.y + y * r * 0.056)
                })
                .collect();
            if filled {
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                painter.add(egui::Shape::closed_line(pts, st));
            }
        }
        Icon::VolumeHigh => {
            let body = vec![
                pos2(c.x - r * 0.85, c.y - r * 0.36),
                pos2(c.x - r * 0.38, c.y - r * 0.36),
                pos2(c.x + r * 0.12, c.y - r * 0.82),
                pos2(c.x + r * 0.12, c.y + r * 0.82),
                pos2(c.x - r * 0.38, c.y + r * 0.36),
                pos2(c.x - r * 0.85, c.y + r * 0.36),
            ];
            painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
            for rad in [r * 0.45, r * 0.82] {
                let arc: Vec<Pos2> = (-4..=4)
                    .map(|i| {
                        let a = i as f32 * 0.22;
                        pos2(c.x + r * 0.18 + a.cos() * rad, c.y + a.sin() * rad)
                    })
                    .collect();
                painter.add(egui::Shape::line(arc, st));
            }
        }
        Icon::VolumeMute => {
            let body = vec![
                pos2(c.x - r * 0.85, c.y - r * 0.36),
                pos2(c.x - r * 0.38, c.y - r * 0.36),
                pos2(c.x + r * 0.10, c.y - r * 0.80),
                pos2(c.x + r * 0.10, c.y + r * 0.80),
                pos2(c.x - r * 0.38, c.y + r * 0.36),
                pos2(c.x - r * 0.85, c.y + r * 0.36),
            ];
            painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
            painter.line_segment([pos2(c.x + r * 0.38, c.y - r * 0.38), pos2(c.x + r * 0.92, c.y + r * 0.38)], st);
            painter.line_segment([pos2(c.x + r * 0.92, c.y - r * 0.38), pos2(c.x + r * 0.38, c.y + r * 0.38)], st);
        }
        Icon::Search => {
            let cc = pos2(c.x - r * 0.15, c.y - r * 0.15);
            painter.circle_stroke(cc, r * 0.62, st);
            painter.line_segment([pos2(cc.x + r * 0.44, cc.y + r * 0.44), pos2(c.x + r * 0.85, c.y + r * 0.85)], st);
        }
        Icon::Home => {
            let roof = vec![
                pos2(c.x, c.y - r * 0.85),
                pos2(c.x + r * 0.88, c.y - r * 0.05),
                pos2(c.x - r * 0.88, c.y - r * 0.05),
            ];
            painter.add(egui::Shape::closed_line(roof, st));
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - r * 0.62, c.y - r * 0.05), pos2(c.x + r * 0.62, c.y + r * 0.78)),
                CornerRadius::same(1),
                st,
                StrokeKind::Middle,
            );
        }
        Icon::Explore => {
            painter.circle_stroke(c, r * 0.84, st);
            let needle = vec![
                pos2(c.x + r * 0.38, c.y - r * 0.38),
                pos2(c.x + r * 0.15, c.y + r * 0.15),
                pos2(c.x - r * 0.38, c.y + r * 0.38),
                pos2(c.x - r * 0.15, c.y - r * 0.15),
            ];
            painter.add(egui::Shape::closed_line(needle, st));
        }
        Icon::Radio => {
            painter.circle_filled(c, r * 0.24, color);
            for rad in [r * 0.56, r * 0.88] {
                for sign in [-1.0f32, 1.0f32] {
                    let pts: Vec<Pos2> = (-4..=4)
                        .map(|i| {
                            let a = i as f32 * 0.20;
                            pos2(c.x + sign * a.cos() * rad, c.y + a.sin() * rad)
                        })
                        .collect();
                    painter.add(egui::Shape::line(pts, st));
                }
            }
        }
        Icon::Library => {
            for dx in [-r * 0.58, 0.0, r * 0.52] {
                painter.line_segment([pos2(c.x + dx, c.y - r * 0.78), pos2(c.x + dx, c.y + r * 0.78)], st);
            }
            painter.line_segment([pos2(c.x + r * 0.52, c.y - r * 0.78), pos2(c.x + r * 0.88, c.y + r * 0.78)], st);
        }
        Icon::Queue => {
            for dy in [-r * 0.55, 0.0, r * 0.55] {
                painter.line_segment([pos2(c.x - r * 0.82, c.y + dy), pos2(c.x + r * 0.82, c.y + dy)], st);
            }
        }
        Icon::Stats => {
            let hs = [0.55, 1.0, 0.75];
            let xs = [-r * 0.58, 0.0, r * 0.58];
            for (dx, h) in xs.into_iter().zip(hs) {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(c.x + dx - r * 0.2, c.y + r * 0.78 - r * 1.55 * h),
                        pos2(c.x + dx + r * 0.2, c.y + r * 0.78),
                    ),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        Icon::Eq => {
            let xs = [-r * 0.62, 0.0, r * 0.62];
            let knobs = [-r * 0.25, r * 0.30, -r * 0.10];
            for (dx, ky) in xs.into_iter().zip(knobs) {
                painter.line_segment([pos2(c.x + dx, c.y - r * 0.8), pos2(c.x + dx, c.y + r * 0.8)], st);
                painter.circle_filled(pos2(c.x + dx, c.y + ky), r * 0.22, color);
            }
        }
        Icon::Settings => {
            painter.circle_stroke(c, r * 0.42, st);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                painter.line_segment(
                    [
                        pos2(c.x + a.cos() * r * 0.58, c.y + a.sin() * r * 0.58),
                        pos2(c.x + a.cos() * r * 0.86, c.y + a.sin() * r * 0.86),
                    ],
                    st,
                );
            }
        }
        Icon::Back => {
            painter.line_segment([pos2(c.x + r * 0.35, c.y - r * 0.72), pos2(c.x - r * 0.45, c.y)], st);
            painter.line_segment([pos2(c.x - r * 0.45, c.y), pos2(c.x + r * 0.35, c.y + r * 0.72)], st);
        }
        Icon::Forward => {
            painter.line_segment([pos2(c.x - r * 0.35, c.y - r * 0.72), pos2(c.x + r * 0.45, c.y)], st);
            painter.line_segment([pos2(c.x + r * 0.45, c.y), pos2(c.x - r * 0.35, c.y + r * 0.72)], st);
        }
        Icon::Plus => {
            painter.line_segment([pos2(c.x - r * 0.72, c.y), pos2(c.x + r * 0.72, c.y)], st);
            painter.line_segment([pos2(c.x, c.y - r * 0.72), pos2(c.x, c.y + r * 0.72)], st);
        }
        Icon::Trash => {
            painter.line_segment([pos2(c.x - r * 0.72, c.y - r * 0.42), pos2(c.x + r * 0.72, c.y - r * 0.42)], st);
            painter.line_segment([pos2(c.x - r * 0.32, c.y - r * 0.70), pos2(c.x + r * 0.32, c.y - r * 0.70)], st);
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - r * 0.52, c.y - r * 0.36), pos2(c.x + r * 0.52, c.y + r * 0.78)),
                CornerRadius::same(2),
                st,
                StrokeKind::Middle,
            );
        }
        Icon::Close => {
            painter.line_segment([pos2(c.x - r * 0.65, c.y - r * 0.65), pos2(c.x + r * 0.65, c.y + r * 0.65)], st);
            painter.line_segment([pos2(c.x + r * 0.65, c.y - r * 0.65), pos2(c.x - r * 0.65, c.y + r * 0.65)], st);
        }
        Icon::Info => {
            painter.circle_stroke(c, r * 0.84, st);
            painter.circle_filled(pos2(c.x, c.y - r * 0.34), r * 0.13, color);
            painter.line_segment([pos2(c.x, c.y - r * 0.05), pos2(c.x, c.y + r * 0.48)], st);
        }
        Icon::Sidebar | Icon::RightPanel => {
            let b = Rect::from_center_size(c, vec2(r * 1.75, r * 1.38));
            painter.rect_stroke(b, CornerRadius::same(2), st, StrokeKind::Middle);
            let split_x = if matches!(icon, Icon::Sidebar) {
                b.left() + b.width() * 0.36
            } else {
                b.right() - b.width() * 0.36
            };
            painter.line_segment([pos2(split_x, b.top()), pos2(split_x, b.bottom())], st);
        }
        Icon::ArrowUp => {
            painter.line_segment([pos2(c.x - r * 0.6, c.y + r * 0.25), pos2(c.x, c.y - r * 0.4)], st);
            painter.line_segment([pos2(c.x, c.y - r * 0.4), pos2(c.x + r * 0.6, c.y + r * 0.25)], st);
        }
        Icon::ArrowDown => {
            painter.line_segment([pos2(c.x - r * 0.6, c.y - r * 0.25), pos2(c.x, c.y + r * 0.4)], st);
            painter.line_segment([pos2(c.x, c.y + r * 0.4), pos2(c.x + r * 0.6, c.y - r * 0.25)], st);
        }
        Icon::Refresh => {
            let pts: Vec<Pos2> = (0..18)
                .map(|i| {
                    let a = -0.3 + i as f32 * 0.27;
                    pos2(c.x + a.cos() * r * 0.72, c.y + a.sin() * r * 0.72)
                })
                .collect();
            painter.add(egui::Shape::line(pts, st));
            painter.line_segment([pos2(c.x + r * 0.45, c.y - r * 0.58), pos2(c.x + r * 0.80, c.y - r * 0.16)], st);
            painter.line_segment([pos2(c.x + r * 0.34, c.y - r * 0.12), pos2(c.x + r * 0.80, c.y - r * 0.16)], st);
        }
        Icon::Help => {
            painter.circle_stroke(c, r * 0.84, st);
            painter.text(c, Align2::CENTER_CENTER, "?", FontId::proportional(r * 1.25), color);
        }
        Icon::Expand => {
            painter.line_segment([pos2(c.x + r * 0.15, c.y - r * 0.72), pos2(c.x + r * 0.72, c.y - r * 0.72)], st);
            painter.line_segment([pos2(c.x + r * 0.72, c.y - r * 0.72), pos2(c.x + r * 0.72, c.y - r * 0.15)], st);
            painter.line_segment([pos2(c.x + r * 0.72, c.y - r * 0.72), pos2(c.x + r * 0.1, c.y - r * 0.1)], st);
            painter.line_segment([pos2(c.x - r * 0.15, c.y + r * 0.72), pos2(c.x - r * 0.72, c.y + r * 0.72)], st);
            painter.line_segment([pos2(c.x - r * 0.72, c.y + r * 0.72), pos2(c.x - r * 0.72, c.y + r * 0.15)], st);
            painter.line_segment([pos2(c.x - r * 0.72, c.y + r * 0.72), pos2(c.x - r * 0.1, c.y + r * 0.1)], st);
        }
        Icon::Collapse => {
            painter.line_segment([pos2(c.x - r * 0.72, c.y - r * 0.25), pos2(c.x, c.y + r * 0.42)], st);
            painter.line_segment([pos2(c.x, c.y + r * 0.42), pos2(c.x + r * 0.72, c.y - r * 0.25)], st);
        }
    }
}

/// Draws BitChord's frosted Liquid Glass pill surface with soft drop shadow
/// and subtle 1px inner light stroke.
pub fn paint_glass_pill(painter: &Painter, rect: Rect, rounding: u8, theme: &ThemeColors) {
    let is_light = theme.mode == "light";
    // Multi-step soft drop shadow
    for (expand, alpha) in [(10.0, 18u8), (5.0, 26), (2.0, 34)] {
        painter.rect_filled(
            rect.expand(expand).translate(vec2(0.0, 4.0)),
            CornerRadius::same(rounding.saturating_add(expand as u8)),
            Color32::from_rgba_unmultiplied(0, 0, 0, if is_light { alpha / 2 } else { alpha }),
        );
    }
    let fill = if is_light {
        c32a(theme.panel, 232)
    } else {
        c32a(theme.panel, 236)
    };
    painter.rect_filled(rect, CornerRadius::same(rounding), fill);
    let inner_stroke = if is_light {
        Color32::from_rgba_unmultiplied(0, 0, 0, 24)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 42)
    };
    painter.rect_stroke(
        rect,
        CornerRadius::same(rounding),
        Stroke::new(1.0, inner_stroke),
        StrokeKind::Inside,
    );
}

/// Procedural multi-blob blurred ambient mesh backdrop derived from album art colors
/// (mirrors BitChord's `MeshBackdrop.tsx` in pure egui vector painting).
pub fn paint_mesh_backdrop(
    painter: &Painter,
    rect: Rect,
    palette: [(u8, u8, u8); 4],
    time_sec: f64,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(12, 12, 14));
    let t = (time_sec * 0.16) as f32;
    let max_d = rect.width().max(rect.height());
    let centers = [
        pos2(
            rect.left() + rect.width() * (0.24 + 0.08 * t.sin()),
            rect.top() + rect.height() * (0.28 + 0.07 * (t * 0.8).cos()),
        ),
        pos2(
            rect.left() + rect.width() * (0.78 + 0.07 * (t * 1.1).cos()),
            rect.top() + rect.height() * (0.26 + 0.08 * (t * 0.7).sin()),
        ),
        pos2(
            rect.left() + rect.width() * (0.30 + 0.08 * (t * 0.9).cos()),
            rect.top() + rect.height() * (0.78 + 0.06 * (t * 1.2).sin()),
        ),
        pos2(
            rect.left() + rect.width() * (0.74 + 0.07 * (t * 0.75).sin()),
            rect.top() + rect.height() * (0.76 + 0.07 * (t * 1.05).cos()),
        ),
    ];
    for (center, rgb) in centers.into_iter().zip(palette) {
        // Layered translucent concentric discs approximate a smooth Gaussian radial glow
        for step in (1..=10).rev() {
            let frac = step as f32 / 10.0;
            let rad = max_d * 0.56 * frac;
            let alpha = ((1.0 - frac * 0.72) * 34.0) as u8;
            painter.circle_filled(
                center,
                rad,
                Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, alpha),
            );
        }
    }
    // Subtle dark vignette for crisp white typography contrast
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 8, 10, 72),
    );
}

/// Razor-thin BitChord LCD seek line (2px resting, 4px hovered/dragged) along the bottom
/// edge of the pill LCD, revealing elapsed/remaining times cleanly on hover/drag.
pub fn draw_lcd_scrubber(
    ui: &mut Ui,
    rect: Rect,
    pos: f64,
    duration: f64,
    is_buffering: bool,
    dragging_frac: &mut Option<f64>,
    theme: &ThemeColors,
    time_sec: f64,
) -> (Option<f64>, bool) {
    let mut seek_to = None;
    let hit = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 14.0), rect.max);
    let resp = ui.allocate_rect(hit, Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();

    let cy = rect.bottom() - 4.0;
    let h = if active { 4.0 } else { 2.0 };
    let track = Rect::from_min_max(pos2(rect.left(), cy - h * 0.5), pos2(rect.right(), cy + h * 0.5));
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(2), c32a(theme.foreground, 46));

    let frac = if duration > 0.5 {
        dragging_frac.unwrap_or_else(|| (pos / duration).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    };
    if is_buffering {
        let phase = (time_sec * 1.4).fract() as f32;
        let x0 = track.left() + phase * track.width() * 0.7;
        let x1 = (x0 + track.width() * 0.3).min(track.right());
        p.rect_filled(
            Rect::from_min_max(pos2(x0, track.top()), pos2(x1, track.bottom())),
            CornerRadius::same(2),
            c32a(theme.foreground, 120),
        );
    } else if frac > 0.002 {
        p.rect_filled(
            Rect::from_min_max(track.min, pos2(track.left() + track.width() * frac, track.max.y)),
            CornerRadius::same(2),
            c32(if active { theme.foreground } else { theme.subtext }),
        );
    }

    if resp.dragged() && duration > 0.5 {
        if let Some(pt) = resp.interact_pointer_pos() {
            *dragging_frac = Some(((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64);
        }
    }
    if active && duration > 0.5 {
        let show_pos = dragging_frac.map(|f| f * duration).unwrap_or(pos);
        let rem = (duration - show_pos).max(0.0);
        p.text(
            pos2(track.left(), track.top() - 4.0),
            Align2::LEFT_BOTTOM,
            format_seconds(show_pos),
            FontId::monospace(9.5),
            c32(theme.foreground),
        );
        p.text(
            pos2(track.right(), track.top() - 4.0),
            Align2::RIGHT_BOTTOM,
            format!("-{}", format_seconds(rem)),
            FontId::monospace(9.5),
            c32(theme.foreground),
        );
    }

    if resp.drag_stopped() && duration > 0.5 {
        if let Some(f) = dragging_frac.take() {
            seek_to = Some(f * duration);
        }
    } else if resp.clicked() && duration > 0.5 {
        if let Some(pt) = resp.interact_pointer_pos() {
            let f = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
            *dragging_frac = None;
            seek_to = Some(f * duration);
        }
    } else if !resp.dragged() {
        *dragging_frac = None;
    }

    (seek_to, active)
}

/// BitChord Full-Screen Player scrubber with centered Quality Badge between elapsed & remaining.
pub fn draw_fullscreen_scrubber(
    ui: &mut Ui,
    pos: f64,
    duration: f64,
    is_buffering: bool,
    quality_badge: &str,
    dragging_frac: &mut Option<f64>,
    theme: &ThemeColors,
    time_sec: f64,
) -> Option<f64> {
    let mut seek_to = None;
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    let cy = rect.center().y;
    let h = if active { 7.0 } else { 4.0 };
    let track = Rect::from_min_max(pos2(rect.left(), cy - h * 0.5), pos2(rect.right(), cy + h * 0.5));
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(4), Color32::from_rgba_unmultiplied(255, 255, 255, 48));

    let frac = if duration > 0.5 {
        dragging_frac.unwrap_or_else(|| (pos / duration).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    };
    if is_buffering {
        let phase = (time_sec * 1.4).fract() as f32;
        let x0 = track.left() + phase * track.width() * 0.7;
        let x1 = (x0 + track.width() * 0.3).min(track.right());
        p.rect_filled(
            Rect::from_min_max(pos2(x0, track.top()), pos2(x1, track.bottom())),
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 130),
        );
    } else if frac > 0.002 {
        p.rect_filled(
            Rect::from_min_max(track.min, pos2(track.left() + track.width() * frac, track.max.y)),
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, if active { 245 } else { 180 }),
        );
    }

    if resp.dragged() && duration > 0.5 {
        if let Some(pt) = resp.interact_pointer_pos() {
            *dragging_frac = Some(((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64);
        }
    }
    if resp.drag_stopped() && duration > 0.5 {
        if let Some(f) = dragging_frac.take() {
            seek_to = Some(f * duration);
        }
    } else if resp.clicked() && duration > 0.5 {
        if let Some(pt) = resp.interact_pointer_pos() {
            let f = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
            *dragging_frac = None;
            seek_to = Some(f * duration);
        }
    } else if !resp.dragged() {
        *dragging_frac = None;
    }

    let show_pos = dragging_frac.map(|f| f * duration).unwrap_or(pos);
    let rem = (duration - show_pos).max(0.0);
    let (row_r, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
    let rp = ui.painter();
    rp.text(
        pos2(row_r.left(), row_r.center().y),
        Align2::LEFT_CENTER,
        format_seconds(show_pos),
        FontId::monospace(10.5),
        Color32::from_rgba_unmultiplied(255, 255, 255, 145),
    );
    if !quality_badge.is_empty() {
        let _ = theme;
        let q_text = truncate_to_width(quality_badge, 26.0);
        let q_rect = Rect::from_center_size(row_r.center(), vec2((q_text.len() as f32 * 6.2 + 14.0).min(width * 0.55), 16.0));
        rp.rect_filled(q_rect, CornerRadius::same(4), Color32::from_rgba_unmultiplied(255, 255, 255, 26));
        rp.text(
            q_rect.center(),
            Align2::CENTER_CENTER,
            q_text,
            FontId::monospace(9.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, 200),
        );
    }
    rp.text(
        pos2(row_r.right(), row_r.center().y),
        Align2::RIGHT_CENTER,
        format!("-{}", format_seconds(rem)),
        FontId::monospace(10.5),
        Color32::from_rgba_unmultiplied(255, 255, 255, 145),
    );
    seek_to
}

pub fn icon_button(
    ui: &mut Ui,
    size: f32,
    icon: Icon,
    color: Color32,
    bg_hover: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same((size * 0.3) as u8), bg_hover);
    }
    let ir = rect.shrink(size * 0.24);
    paint_icon(ui.painter(), ir, icon, color);
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn circle_play_button(
    ui: &mut Ui,
    size: f32,
    is_playing: bool,
    bg: Color32,
    fg: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let draw_r = if resp.is_pointer_button_down_on() {
        size * 0.46
    } else if resp.hovered() {
        size * 0.51
    } else {
        size * 0.48
    };
    ui.painter().circle_filled(rect.center(), draw_r, bg);
    let icon_rect = Rect::from_center_size(rect.center(), vec2(size * 0.48, size * 0.48));
    let shifted = if is_playing {
        icon_rect
    } else {
        icon_rect.translate(vec2(size * 0.03, 0.0))
    };
    paint_icon(
        ui.painter(),
        shifted,
        if is_playing { Icon::Pause } else { Icon::Play },
        fg,
    );
    resp
}

pub fn paint_rounded_texture(
    ui: &Ui,
    rect: Rect,
    tex: &TextureHandle,
    rounding: u8,
) {
    egui::Image::from_texture((tex.id(), rect.size()))
        .corner_radius(CornerRadius::same(rounding))
        .paint_at(ui, rect);
}

pub fn draw_artwork(
    ui: &mut Ui,
    size: Vec2,
    tex: Option<&TextureHandle>,
    theme: &ThemeColors,
    rounding: u8,
    label: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if let Some(t) = tex {
        paint_rounded_texture(ui, rect, t, rounding);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(rounding),
            Stroke::new(1.0, c32a(theme.border, 70)),
            StrokeKind::Inside,
        );
    } else {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(rounding), c32(theme.surface));
        p.rect_stroke(
            rect,
            CornerRadius::same(rounding),
            Stroke::new(1.0, c32a(theme.border, 90)),
            StrokeKind::Inside,
        );
        let rad = size.x.min(size.y) * 0.28;
        p.circle_stroke(rect.center(), rad, Stroke::new(2.0, c32a(theme.accent, 110)));
        p.circle_filled(rect.center(), rad * 0.34, c32a(theme.accent, 140));
        if !label.is_empty() && size.x >= 72.0 {
            let ch = label.chars().next().unwrap_or('♪').to_uppercase().to_string();
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                ch,
                FontId::proportional((size.x * 0.2).clamp(12.0, 32.0)),
                c32a(theme.foreground, 200),
            );
        }
    }
    resp
}

pub fn draw_spectrum(
    ui: &mut Ui,
    height: f32,
    bands: &[f32],
    peaks: &[f32],
    theme: &ThemeColors,
) {
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), c32a(theme.surface, 150));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, c32a(theme.border, 65)),
        StrokeKind::Inside,
    );

    let inner = rect.shrink2(vec2(8.0, 8.0));
    let n = 32usize;
    let gap = 3.0;
    let bar_w = ((inner.width() - gap * (n as f32 - 1.0)) / n as f32).max(2.0);
    for i in 0..n {
        let val = bands.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let pk = peaks.get(i).copied().unwrap_or(val).clamp(0.0, 1.0);
        let x0 = inner.left() + i as f32 * (bar_w + gap);
        let h = (val * inner.height()).max(2.0);
        let col = c32(lerp_rgb(theme.accent, theme.primary, i as f32 / n as f32));
        let bar = Rect::from_min_max(pos2(x0, inner.bottom() - h), pos2(x0 + bar_w, inner.bottom()));
        p.rect_filled(bar, CornerRadius::same(2), col);

        if pk > 0.04 {
            let py = inner.bottom() - (pk * inner.height());
            p.rect_filled(
                Rect::from_min_max(pos2(x0, py - 2.0), pos2(x0 + bar_w, py)),
                CornerRadius::same(1),
                c32a(theme.foreground, 200),
            );
        }
    }
}

pub fn draw_vu_meters(
    ui: &mut Ui,
    left_db: f32,
    right_db: f32,
    peak_l: f32,
    peak_r: f32,
    theme: &ThemeColors,
) {
    let width = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 38.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), c32a(theme.surface, 150));

    let norm = |db: f32| ((db + 54.0) / 54.0).clamp(0.0, 1.0);
    for (row, (lbl, db, pk)) in [("L", left_db, peak_l), ("R", right_db, peak_r)].into_iter().enumerate() {
        let y = rect.top() + 8.0 + row as f32 * 16.0;
        p.text(
            pos2(rect.left() + 10.0, y + 3.0),
            Align2::LEFT_CENTER,
            lbl,
            FontId::monospace(10.0),
            c32(theme.muted),
        );
        let track = Rect::from_min_max(pos2(rect.left() + 26.0, y), pos2(rect.right() - 48.0, y + 7.0));
        p.rect_filled(track, CornerRadius::same(3), c32(theme.background));

        let frac = norm(db);
        let segs = 28usize;
        let seg_w = (track.width() - (segs as f32 - 1.0) * 1.5) / segs as f32;
        let lit = (frac * segs as f32).round() as usize;
        for s in 0..lit.min(segs) {
            let t = s as f32 / segs as f32;
            let col = if t > 0.85 {
                c32(theme.danger)
            } else if t > 0.65 {
                c32(theme.warning)
            } else {
                c32(theme.success)
            };
            let x0 = track.left() + s as f32 * (seg_w + 1.5);
            p.rect_filled(
                Rect::from_min_max(pos2(x0, track.top()), pos2(x0 + seg_w, track.bottom())),
                CornerRadius::same(1),
                col,
            );
        }
        let pk_x = track.left() + norm(pk) * track.width();
        if norm(pk) > 0.05 {
            p.rect_filled(
                Rect::from_min_max(pos2(pk_x - 1.0, track.top() - 1.0), pos2(pk_x + 1.0, track.bottom() + 1.0)),
                CornerRadius::same(1),
                c32(theme.foreground),
            );
        }
        p.text(
            pos2(rect.right() - 8.0, y + 3.0),
            Align2::RIGHT_CENTER,
            format!("{db:+.0}"),
            FontId::monospace(9.5),
            c32(theme.muted),
        );
    }
}

/// Interactive seek bar. Tracks drag smoothly without snapping back until release.
pub fn draw_seek_bar(
    ui: &mut Ui,
    pos: f64,
    duration: f64,
    is_buffering: bool,
    dragging_frac: &mut Option<f64>,
    theme: &ThemeColors,
    time_sec: f64,
) -> Option<f64> {
    let mut seek_to = None;
    let display_pos = dragging_frac
        .map(|f| (f * duration).clamp(0.0, duration))
        .unwrap_or(pos);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            egui::RichText::new(format_seconds(display_pos))
                .font(FontId::monospace(11.0))
                .color(c32(theme.subtext)),
        );
        let avail = (ui.available_width() - 56.0).max(80.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(avail, 16.0), Sense::click_and_drag());
        let cy = rect.center().y;
        let track_h = if resp.hovered() || resp.dragged() { 5.0 } else { 3.5 };
        let track = Rect::from_min_max(
            pos2(rect.left(), cy - track_h * 0.5),
            pos2(rect.right(), cy + track_h * 0.5),
        );
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same(3), c32(theme.chip));

        let frac = if duration > 0.5 {
            dragging_frac.unwrap_or_else(|| (pos / duration).clamp(0.0, 1.0)) as f32
        } else {
            0.0
        };
        if is_buffering {
            let phase = (time_sec * 1.4).fract() as f32;
            let x0 = track.left() + phase * track.width() * 0.7;
            let x1 = (x0 + track.width() * 0.3).min(track.right());
            p.rect_filled(
                Rect::from_min_max(pos2(x0, track.top()), pos2(x1, track.bottom())),
                CornerRadius::same(3),
                c32a(theme.accent, 110),
            );
        }

        let fill_w = track.width() * frac;
        if fill_w > 0.5 {
            p.rect_filled(
                Rect::from_min_max(track.min, pos2(track.left() + fill_w, track.max.y)),
                CornerRadius::same(3),
                c32(theme.accent),
            );
        }

        if resp.dragged() && duration > 0.5 {
            if let Some(pt) = resp.interact_pointer_pos() {
                *dragging_frac = Some(((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64);
            }
        }

        let active_ptr = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
        if (resp.hovered() || resp.dragged()) && duration > 0.5 {
            let thumb_x = track.left() + fill_w;
            p.circle_filled(pos2(thumb_x, cy), 6.0, c32(theme.foreground));
            if let Some(pt) = active_ptr {
                let hf = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
                let preview = format_seconds(hf * duration);
                let fg = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("seek_preview_tip"),
                ));
                let tip_pos = pos2(pt.x.clamp(track.left() + 22.0, track.right() - 22.0), rect.top() - 10.0);
                let tip_rect = Rect::from_center_size(tip_pos, vec2(44.0, 18.0));
                fg.rect_filled(tip_rect, CornerRadius::same(5), c32(theme.surface));
                fg.rect_stroke(tip_rect, CornerRadius::same(5), Stroke::new(1.0, c32a(theme.accent, 140)), StrokeKind::Inside);
                fg.text(tip_pos, Align2::CENTER_CENTER, preview, FontId::monospace(10.0), c32(theme.foreground));
            }
        }

        if resp.drag_stopped() && duration > 0.5 {
            if let Some(f) = dragging_frac.take() {
                seek_to = Some(f * duration);
            }
        } else if resp.clicked() && duration > 0.5 {
            if let Some(pt) = resp.interact_pointer_pos() {
                let f = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64;
                *dragging_frac = None;
                seek_to = Some(f * duration);
            }
        } else if !resp.dragged() {
            *dragging_frac = None;
        }

        ui.label(
            egui::RichText::new(format_seconds(duration))
                .font(FontId::monospace(11.0))
                .color(c32(theme.muted)),
        );
    });
    seek_to
}

pub fn draw_volume_slider(ui: &mut Ui, volume: u8, theme: &ThemeColors) -> Option<u8> {
    let mut new_vol = None;
    let (rect, resp) = ui.allocate_exact_size(vec2(88.0, 18.0), Sense::click_and_drag());
    let cy = rect.center().y;
    let h = if resp.hovered() || resp.dragged() { 5.0 } else { 3.5 };
    let track = Rect::from_min_max(pos2(rect.left(), cy - h * 0.5), pos2(rect.right(), cy + h * 0.5));
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(3), c32(theme.chip));
    let frac = (volume.min(100) as f32) / 100.0;
    let fill_x = track.left() + track.width() * frac;
    p.rect_filled(
        Rect::from_min_max(track.min, pos2(fill_x, track.max.y)),
        CornerRadius::same(3),
        c32(theme.accent),
    );
    if resp.hovered() || resp.dragged() {
        p.circle_filled(pos2(fill_x, cy), 5.5, c32(theme.foreground));
    }
    if resp.clicked() || resp.dragged() {
        if let Some(pt) = resp.interact_pointer_pos() {
            let f = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0);
            new_vol = Some((f * 100.0).round() as u8);
        }
    }
    new_vol
}

pub enum TrackRowAction {
    Play,
    PlayNext,
    AddToQueue,
    ToggleFav,
    StartRadio,
    OpenArtist,
    OpenAlbum,
    MoveUp,
    MoveDown,
    Remove,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_track_row(
    ui: &mut Ui,
    idx: usize,
    track: &Track,
    is_current: bool,
    is_playing: bool,
    is_fav: bool,
    is_queue: bool,
    queue_len: usize,
    thumb: Option<&TextureHandle>,
    theme: &ThemeColors,
    time_sec: f64,
) -> Option<TrackRowAction> {
    let mut action = None;
    let row_h = 52.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, row_h), Sense::click());
    let hovered = resp.hovered() || ui.rect_contains_pointer(rect);

    let bg = if is_current {
        c32a(theme.accent, 34)
    } else if hovered {
        c32a(theme.hover, 185)
    } else if idx % 2 == 1 {
        c32a(theme.surface, 48)
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    }

    // Left index or playing mini-bars
    let num_rect = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top()), vec2(26.0, row_h));
    if is_current && is_playing {
        let p = ui.painter();
        let base_y = num_rect.center().y + 6.0;
        for b in 0..3 {
            let phase = (time_sec * 6.0 + b as f64 * 1.9).sin().abs() as f32;
            let bh = 3.0 + phase * 10.0;
            let bx = num_rect.left() + 6.0 + b as f32 * 5.0;
            p.rect_filled(
                Rect::from_min_max(pos2(bx, base_y - bh), pos2(bx + 3.0, base_y)),
                CornerRadius::same(1),
                c32(theme.accent),
            );
        }
    } else if hovered {
        paint_icon(
            ui.painter(),
            Rect::from_center_size(num_rect.center(), vec2(14.0, 14.0)),
            Icon::Play,
            c32(theme.foreground),
        );
    } else {
        ui.painter().text(
            num_rect.center(),
            Align2::CENTER_CENTER,
            format!("{}", idx + 1),
            FontId::monospace(11.5),
            c32(if is_current { theme.accent } else { theme.muted }),
        );
    }

    // Active-row accent bar
    if is_current {
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(rect.left(), rect.top() + 10.0), vec2(3.0, row_h - 20.0)),
            CornerRadius::same(2),
            c32(theme.accent),
        );
    }

    // Thumbnail with true rounded clipping
    let art_rect = Rect::from_center_size(pos2(rect.left() + 56.0, rect.center().y), vec2(36.0, 36.0));
    if let Some(t) = thumb {
        paint_rounded_texture(ui, art_rect, t, 6);
    } else {
        ui.painter().rect_filled(art_rect, CornerRadius::same(6), c32(theme.surface));
        ui.painter().text(
            art_rect.center(),
            Align2::CENTER_CENTER,
            "♪",
            FontId::proportional(14.0),
            c32a(theme.muted, 160),
        );
    }

    // Right side reserved width for duration + quick actions
    let right_reserve = if is_queue { 180.0 } else if hovered { 150.0 } else { 96.0 };
    let text_left = rect.left() + 84.0;
    let text_right = (rect.right() - right_reserve).max(text_left + 80.0);
    let title_color = if is_current { c32(theme.accent) } else { c32(theme.foreground) };

    let title_clipped = truncate_to_width(&track.title, (text_right - text_left) / 7.2);
    ui.painter().text(
        pos2(text_left, rect.center().y - 8.5),
        Align2::LEFT_CENTER,
        title_clipped,
        FontId::proportional(13.5),
        title_color,
    );

    let sub = if track.album.is_empty() {
        track.artist.clone()
    } else {
        format!("{} · {}", track.artist, track.album)
    };
    let sub_clipped = truncate_to_width(&sub, (text_right - text_left) / 6.3);
    ui.painter().text(
        pos2(text_left, rect.center().y + 9.5),
        Align2::LEFT_CENTER,
        sub_clipped,
        FontId::proportional(11.5),
        c32(theme.muted),
    );

    // Duration
    ui.painter().text(
        pos2(rect.right() - 12.0, rect.center().y),
        Align2::RIGHT_CENTER,
        track.display_duration(),
        FontId::monospace(11.0),
        c32(theme.muted),
    );

    // Interactive right-side buttons (overlaid cleanly on hover/current/queue)
    let mut bx = rect.right() - 64.0;
    let mut hit_child = false;

    let mut mini_btn = |icon: Icon, col: Color32, tip: &str, act: TrackRowAction| {
        let br = Rect::from_center_size(pos2(bx, rect.center().y), vec2(26.0, 26.0));
        let bresp = ui.allocate_rect(br, Sense::click());
        if bresp.hovered() {
            ui.painter().rect_filled(br, CornerRadius::same(6), c32a(theme.chip, 220));
        }
        paint_icon(ui.painter(), br.shrink(6.0), icon, col);
        if bresp.on_hover_text(tip).clicked() {
            action = Some(act);
            hit_child = true;
        }
        bx -= 28.0;
    };

    if is_fav || hovered {
        mini_btn(
            if is_fav { Icon::HeartFilled } else { Icon::Heart },
            if is_fav { c32(theme.accent) } else { c32(theme.muted) },
            if is_fav { "Remove from Liked" } else { "Like song" },
            TrackRowAction::ToggleFav,
        );
    }
    if is_queue {
        mini_btn(Icon::Trash, c32(theme.danger), "Remove from queue", TrackRowAction::Remove);
        if idx + 1 < queue_len {
            mini_btn(Icon::ArrowDown, c32(theme.subtext), "Move down", TrackRowAction::MoveDown);
        }
        if idx > 0 {
            mini_btn(Icon::ArrowUp, c32(theme.subtext), "Move up", TrackRowAction::MoveUp);
        }
    } else if hovered {
        mini_btn(Icon::Plus, c32(theme.subtext), "Add to queue", TrackRowAction::AddToQueue);
        mini_btn(Icon::Radio, c32(theme.subtext), "Start radio", TrackRowAction::StartRadio);
    }

    if resp.clicked() && !hit_child {
        action = Some(TrackRowAction::Play);
    }

    resp.context_menu(|ui| {
        if ui.button("Play now").clicked() {
            action = Some(TrackRowAction::Play);
            ui.close();
        }
        if ui.button("Play next").clicked() {
            action = Some(TrackRowAction::PlayNext);
            ui.close();
        }
        if ui.button("Add to queue").clicked() {
            action = Some(TrackRowAction::AddToQueue);
            ui.close();
        }
        if ui.button("Start song radio").clicked() {
            action = Some(TrackRowAction::StartRadio);
            ui.close();
        }
        ui.separator();
        if ui.button(if is_fav { "Remove from Liked" } else { "Save to Liked" }).clicked() {
            action = Some(TrackRowAction::ToggleFav);
            ui.close();
        }
        if !track.artist_id.is_empty() && ui.button("Go to artist").clicked() {
            action = Some(TrackRowAction::OpenArtist);
            ui.close();
        }
        if !track.album_id.is_empty() && ui.button("Go to album").clicked() {
            action = Some(TrackRowAction::OpenAlbum);
            ui.close();
        }
        if is_queue {
            ui.separator();
            if ui.button("Remove from queue").clicked() {
                action = Some(TrackRowAction::Remove);
                ui.close();
            }
        }
    });

    action
}

pub fn loop_icon(mode: LoopMode) -> Icon {
    match mode {
        LoopMode::Off | LoopMode::LoopAll => Icon::Loop,
        LoopMode::LoopOne => Icon::LoopOne,
        LoopMode::StopAfterOne => Icon::StopAfterOne,
    }
}

pub fn truncate_to_width(s: &str, max_chars: f32) -> String {
    let cap = max_chars.max(8.0) as usize;
    if s.chars().count() <= cap {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(cap.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
