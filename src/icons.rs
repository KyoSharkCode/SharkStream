//! The small icons of the window, drawn with lines and shapes instead of
//! characters of a font: every one is centred on its spot and none can be
//! missing from the font.

use eframe::egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

use sharkstream::scenes::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Plus,
    Close,
    Up,
    Down,
    Locked,
    Unlocked,
    /// The icon of a kind of source.
    Source(Kind),
}

/// Draws `icon` centred on `centre`, `size` pixels across.
pub fn paint(painter: &Painter, centre: Pos2, size: f32, icon: Icon, color: Color32) {
    // Everything is drawn on a grid of 16 x 16, centred on `centre`.
    let unit = size / 16.0;
    let at = |x: f32, y: f32| pos2(centre.x + (x - 8.0) * unit, centre.y + (y - 8.0) * unit);
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    let stroke = Stroke::new(1.5 * unit.max(0.8), color);
    let line = |points: &[(f32, f32)]| {
        painter.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    let outline = |r: Rect, round: f32| {
        painter.rect_stroke(r, round * unit, stroke, StrokeKind::Middle);
    };
    let arc = |cx: f32, cy: f32, radius: f32, from: f32, to: f32| {
        let steps = 16;
        let points = (0..=steps)
            .map(|step| {
                let angle = from + (to - from) * step as f32 / steps as f32;
                (cx + radius * angle.cos(), cy + radius * angle.sin())
            })
            .collect::<Vec<_>>();
        line(&points);
    };
    use std::f32::consts::PI;

    match icon {
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Close => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Up | Icon::Down => {
            // The same triangle, turned: both sit on the same centre.
            let (tip, base) = if icon == Icon::Up { (4.5, 11.5) } else { (11.5, 4.5) };
            let points = vec![at(8.0, tip), at(12.5, base), at(3.5, base)];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Locked | Icon::Unlocked => {
            painter.rect_filled(rect(3.5, 7.5, 12.5, 14.0), 1.5 * unit, color);
            if icon == Icon::Locked {
                line(&[(5.5, 7.5), (5.5, 5.5)]);
                line(&[(10.5, 7.5), (10.5, 5.5)]);
                arc(8.0, 5.5, 2.5, PI, 2.0 * PI);
            } else {
                // The shackle raised on the left, swung open.
                line(&[(10.5, 7.5), (10.5, 4.5)]);
                arc(8.0, 4.5, 2.5, PI, 2.0 * PI);
                line(&[(5.5, 4.5), (5.5, 5.5)]);
            }
        }
        Icon::Source(kind) => match kind {
            Kind::Screen => {
                outline(rect(2.0, 3.0, 14.0, 11.0), 1.0);
                line(&[(8.0, 11.0), (8.0, 13.5)]);
                line(&[(5.0, 13.5), (11.0, 13.5)]);
            }
            Kind::Window => {
                outline(rect(2.0, 3.0, 14.0, 13.0), 1.0);
                line(&[(2.0, 6.0), (14.0, 6.0)]);
            }
            Kind::Game => {
                outline(rect(1.5, 4.5, 14.5, 11.5), 3.5);
                line(&[(5.0, 6.5), (5.0, 9.5)]);
                line(&[(3.5, 8.0), (6.5, 8.0)]);
                let dot = 0.9 * unit;
                painter.circle_filled(at(10.5, 7.0), dot, color);
                painter.circle_filled(at(12.0, 9.0), dot, color);
            }
            Kind::Camera => {
                outline(rect(1.5, 4.5, 10.5, 11.5), 1.0);
                let lens = vec![at(10.5, 8.0), at(14.5, 5.0), at(14.5, 11.0)];
                painter.add(Shape::convex_polygon(lens, color, Stroke::NONE));
            }
            Kind::Image => {
                outline(rect(2.0, 3.0, 14.0, 13.0), 1.0);
                line(&[(2.5, 12.0), (6.5, 7.5), (9.5, 10.5), (11.0, 9.0), (13.5, 12.0)]);
                painter.circle_filled(at(10.5, 6.0), 1.2 * unit, color);
            }
            Kind::Spout => {
                // A person: head and shoulders.
                painter.circle_stroke(at(8.0, 5.5), 2.8 * unit, stroke);
                arc(8.0, 14.5, 5.5, PI, 2.0 * PI);
            }
            Kind::Browser => {
                // A globe.
                painter.circle_stroke(at(8.0, 8.0), 6.0 * unit, stroke);
                line(&[(2.0, 8.0), (14.0, 8.0)]);
                painter.add(Shape::ellipse_stroke(at(8.0, 8.0), vec2(2.6 * unit, 6.0 * unit), stroke));
            }
        },
    }
}
