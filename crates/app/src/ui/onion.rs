//! The look of Tor mode: an onion whose three layers are the three relays, and the way through them.
//! It only moves while something happens.

use std::f32::consts::TAU;

use eframe::egui::{Color32, Id, Painter, Pos2, Sense, Shape, Stroke, Ui, lerp, pos2, vec2};
use egui_phosphor::regular as icon;

use super::{motion, symbol, widgets as w};
use crate::i18n::tr;
use crate::theme::{self, regular};
use crate::tor::Status;

/// The color of light and action.
pub const LILAC: Color32 = Color32::from_rgb(181, 137, 255);
/// Headings.
pub const PALE: Color32 = Color32::from_rgb(222, 206, 255);
/// Controls on `DEEP`.
pub const DUSK: Color32 = Color32::from_rgb(45, 30, 70);
/// Areas, close to the black around them.
pub const DEEP: Color32 = Color32::from_rgb(20, 13, 32);

const LAYERS: usize = 3;

struct Look {
    color: Color32,
    /// How much of the way through the layers is done.
    done: f32,
    moving: bool,
}

fn look(s: Status) -> Look {
    let (color, done, moving) = match s {
        Status::Off => (theme::faint(), 0.0, false),
        Status::Connecting(k) => (LILAC, k, true),
        Status::Checking => (LILAC, 1.0, true),
        Status::Connected(_) => (LILAC, 1.0, false),
        Status::Blocked(_) | Status::GaveUp(_) => (theme::amber(), 0.0, false),
    };
    Look {
        color,
        done,
        moving: moving && !motion::still(),
    }
}

/// One layer from the bottom around to the bottom, with its tip at the middle of the points.
fn layer(center: Pos2, radius: f32, scale: f32) -> Vec<Pos2> {
    const STEPS: usize = 14;
    // From the bottom over the right side to the tip.
    const CURVES: [[(f32, f32); 4]; 2] = [
        [(0.0, 0.88), (0.52, 0.88), (0.92, 0.62), (0.92, 0.16)],
        [(0.92, 0.16), (0.92, -0.42), (0.16, -0.5), (0.0, -1.08)],
    ];
    let mut half = Vec::with_capacity(2 * STEPS + 1);
    for (n, c) in CURVES.iter().enumerate() {
        for i in usize::from(n > 0)..=STEPS {
            let t = i as f32 / STEPS as f32;
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let x: f32 = c.iter().zip(k).map(|(p, k)| p.0 * k).sum();
            let y: f32 = c.iter().zip(k).map(|(p, k)| p.1 * k).sum();
            // Layers share their base, like in a cut onion.
            // The outline reaches from -1.08 to 0.88, so it moves down by the difference.
            half.push(vec2(x * scale, (y - 0.7) * scale + 0.8) * radius);
        }
    }
    let left = half.iter().rev().skip(1).map(|v| center + vec2(-v.x, v.y));
    half.iter().map(|v| center + *v).chain(left).collect()
}

/// The part of a closed line between two fractions of its points.
fn part(points: &[Pos2], from: f32, to: f32) -> Vec<Pos2> {
    let last = (points.len() - 1) as f32;
    let at = |t: f32| {
        let x = t.clamp(0.0, 1.0) * last;
        let i = (x as usize).min(points.len() - 2);
        points[i].lerp(points[i + 1], x - i as f32)
    };
    let (a, b) = (from * last, to * last);
    let mut out = vec![at(from)];
    let between = |i: &usize| (*i as f32) > a && (*i as f32) < b;
    out.extend((0..points.len()).filter(between).map(|i| points[i]));
    out.push(at(to));
    out
}

pub fn onion(p: &Painter, id: Id, center: Pos2, radius: f32, s: Status) {
    let look = look(s);
    let ctx = p.ctx();
    let fade = |name: &str, on: bool| {
        ctx.animate_value_with_time(id.with(name), f32::from(u8::from(on)), motion::secs(0.5))
    };
    let lit = fade("lit", look.color == LILAC);
    let blocked = fade("blocked", look.color == theme::amber());
    let color = theme::faint()
        .lerp_to_gamma(LILAC, lit)
        .lerp_to_gamma(theme::amber(), blocked);
    let done = ctx.animate_value_with_time(id.with("done"), look.done, motion::secs(0.6));
    let safe = matches!(s, Status::Connected(_));

    // A soft light behind it, brighter once everything is through.
    let glow = lit * if safe { 0.055 } else { 0.03 };
    for k in [1.0, 1.22, 1.44] {
        p.circle_filled(center, radius * k, theme::alpha(color, glow));
    }
    // One wave outward when the connection stands.
    let wave = ctx.animate_value_with_time(id.with("wave"), f32::from(u8::from(safe)), {
        if safe { motion::secs(0.9) } else { 0.0 }
    });
    if safe && wave < 1.0 {
        let k = theme::ease_out(wave);
        let line = Stroke::new(1.5, theme::alpha(color, 0.6 * (1.0 - k)));
        p.circle_stroke(center, radius * lerp(1.0..=1.7, k), line);
    }

    // Small ones would turn into a blot.
    let small = radius < 18.0;
    let scales: &[f32] = if small { &[0.5, 1.0] } else { &[0.4, 0.7, 1.0] };
    let width = (radius * 0.06).max(1.4);
    let time = ctx.input(|i| i.time) as f32;
    let count = scales.len() as f32;
    for (i, scale) in scales.iter().enumerate() {
        let points = layer(center, radius, *scale);
        // From the inside out, each from its base to its tip.
        let k = (done * count - i as f32).clamp(0.0, 1.0);
        let quiet = if blocked > 0.5 { 0.6 } else { 0.28 };
        p.add(Shape::line(
            points.clone(),
            Stroke::new(width, theme::alpha(color, quiet)),
        ));
        if k > 0.01 {
            let bright = Stroke::new(width * 1.15, color);
            p.add(Shape::line(part(&points, 0.0, k / 2.0), bright));
            p.add(Shape::line(part(&points, 1.0 - k / 2.0, 1.0), bright));
        }
        let current = (done * count).min(count - 0.01) as usize == i;
        if look.moving && current {
            // A spark runs around the layer that is being built.
            let head = (time / 1.8).fract();
            let spark = Stroke::new(width * 1.5, PALE);
            p.add(Shape::line(part(&points, head, head + 0.09), spark));
            ctx.request_repaint();
        }
    }
    let core = center + vec2(0.0, radius * 0.42);
    if blocked > 0.5 && !small {
        symbol::paint(p, core, icon::LOCK, regular(radius * 0.42), color);
    } else if done > 0.99 && !small {
        p.circle_filled(core, radius * 0.07 * lit, PALE);
    }
}

/// This PC, three relays and the server, and how far it is open.
pub fn way(ui: &mut Ui, id: Id, s: Status) {
    let look = look(s);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    r.widget_info(|| {
        eframe::egui::WidgetInfo::labeled(
            eframe::egui::Role::Label,
            true,
            tr("This PC, three relays of Tor, your server"),
        )
    });
    let p = ui.painter();
    let ctx = ui.ctx();
    let (off, blocked) = (matches!(s, Status::Off), look.color == theme::amber());
    let safe = matches!(s, Status::Connected(_));
    let done = ctx.animate_value_with_time(id.with("done"), look.done, motion::secs(0.6));
    let y = rect.top() + 14.0;
    let (from, to) = (rect.left() + 30.0, rect.right() - 30.0);
    let stops = LAYERS + 1;
    let x = |i: usize| lerp(from..=to, i as f32 / stops as f32);
    let quiet = Stroke::new(1.5, theme::alpha(LILAC, 0.2));
    let gap = 15.0;
    if off {
        // Past the relays.
        let direct = Stroke::new(1.5, theme::faint());
        p.line_segment([pos2(from + gap, y), pos2(to - gap, y)], direct);
    }
    for i in 0..stops {
        let (a, b) = (pos2(x(i) + gap, y), pos2(x(i + 1) - gap, y));
        if off {
            break;
        }
        if blocked {
            let line = Stroke::new(
                1.5,
                theme::alpha(theme::amber(), if i == 0 { 0.9 } else { 0.25 }),
            );
            p.extend(Shape::dashed_line(&[a, b], line, 4.0, 5.0));
            continue;
        }
        p.line_segment([a, b], quiet);
        // The last bit opens only when the check has worked.
        let k = if i == LAYERS {
            f32::from(u8::from(safe))
        } else {
            (done * LAYERS as f32 - i as f32).clamp(0.0, 1.0)
        };
        let k = ctx.animate_value_with_time(id.with(i), k, motion::secs(0.4));
        if k > 0.01 {
            p.line_segment([a, a.lerp(b, k)], Stroke::new(2.0, LILAC));
        }
    }
    if look.moving {
        let k = (ctx.input(|i| i.time) as f32 / 1.6).fract();
        let end = if matches!(s, Status::Checking) {
            to
        } else {
            x(1).max(lerp(from..=x(LAYERS), done))
        };
        let light = theme::alpha(PALE, (k * TAU / 2.0).sin());
        p.circle_filled(pos2(lerp(from + gap..=end - gap, k), y), 2.6, light);
        ctx.request_repaint();
    }
    for i in 0..=stops {
        let at = pos2(x(i), y);
        let end = i == 0 || i == stops;
        let reached = safe || (i == 0 && !blocked) || (!end && done * LAYERS as f32 >= i as f32);
        let color = if off {
            if end {
                theme::muted()
            } else {
                theme::alpha(theme::faint(), 0.5)
            }
        } else if blocked {
            if i == 0 {
                theme::amber()
            } else {
                theme::faint()
            }
        } else if reached {
            LILAC
        } else {
            theme::alpha(LILAC, 0.4)
        };
        if end {
            let glyph = if i == 0 {
                icon::DESKTOP
            } else {
                icon::HARD_DRIVES
            };
            symbol::paint(p, at, glyph, regular(19.0), color);
        } else if off {
            // The direct line runs through between them.
            p.circle_filled(at, 2.0, color);
        } else {
            for scale in [0.5, 1.0] {
                let line = Stroke::new(1.4, color);
                p.add(Shape::line(layer(at, 9.0, scale), line));
            }
        }
    }
    for (i, text) in [(0, tr("This PC")), (stops, tr("Your server"))] {
        let g = w::layout(p, text, regular(11.5), theme::muted(), 90.0, 1);
        let left = (x(i) - g.size().x / 2.0).clamp(rect.left(), rect.right() - g.size().x);
        p.galley(pos2(left, y + 16.0), g, theme::muted());
    }
    let text = if off {
        tr("Direct")
    } else {
        tr("Three relays")
    };
    let g = w::layout(p, text, regular(11.5), theme::muted(), 200.0, 1);
    let left = rect.center().x - g.size().x / 2.0;
    p.galley(pos2(left, y + 16.0), g, theme::muted());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_are_closed_and_nested() {
        let outer = layer(Pos2::ZERO, 10.0, 1.0);
        let inner = layer(Pos2::ZERO, 10.0, 0.4);
        assert!(outer[0].distance(outer[outer.len() - 1]) < 0.01);
        let widest = |l: &[Pos2]| l.iter().map(|p| p.x).fold(0.0, f32::max);
        assert!(widest(&inner) < widest(&outer) * 0.5);
        let top = |l: &[Pos2]| l.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert!(top(&outer) < top(&inner));
        // Tip in the middle of the points, which makes both sides grow alike.
        assert!((outer[outer.len() / 2].y - top(&outer)).abs() < 0.01);
    }

    #[test]
    fn parts_have_the_right_ends() {
        let l = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(2.0, 0.0)];
        let half = part(&l, 0.25, 0.75);
        assert_eq!(half, [pos2(0.5, 0.0), pos2(1.0, 0.0), pos2(1.5, 0.0)]);
        assert_eq!(part(&l, 0.9, 1.2).last(), Some(&pos2(2.0, 0.0)));
    }
}
