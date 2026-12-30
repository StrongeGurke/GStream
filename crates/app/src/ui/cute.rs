//! What makes Nekora a cat theme and Biscuit a dog theme: paws, ears, toys and treats, and paws
//! that fly up from a click. All of it is off with AMOLED, and can be switched off in the others.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{
    self, Color32, Context, Id, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2,
    vec2,
};

use crate::theme::{self, Theme, alpha};

static ON: AtomicBool = AtomicBool::new(false);

/// Call once per frame.
pub fn set(wanted: bool) {
    ON.store(
        wanted && theme::current() != Theme::Amoled,
        Ordering::Relaxed,
    );
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// `p` turned by `angle` around the origin.
fn turned(p: Vec2, angle: f32) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    vec2(p.x * cos - p.y * sin, p.x * sin + p.y * cos)
}

/// A paw print about `size` wide, its toes pointing up.
pub fn paw(p: &Painter, center: Pos2, size: f32, color: Color32, angle: f32) {
    let at = |x: f32, y: f32| center + turned(vec2(x, y) * size, angle);
    p.circle_filled(at(0.0, 0.17), size * 0.25, color);
    p.circle_filled(at(-0.14, 0.25), size * 0.17, color);
    p.circle_filled(at(0.14, 0.25), size * 0.17, color);
    for (x, y) in [(-0.36, -0.08), (-0.13, -0.3), (0.13, -0.3), (0.36, -0.08)] {
        p.circle_filled(at(x, y), size * 0.115, color);
    }
}

pub fn heart(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * size;
    p.circle_filled(at(-0.22, -0.12), size * 0.27, color);
    p.circle_filled(at(0.22, -0.12), size * 0.27, color);
    p.add(Shape::convex_polygon(
        vec![at(-0.47, -0.02), at(0.47, -0.02), at(0.0, 0.46)],
        color,
        Stroke::NONE,
    ));
}

/// Whether the animal of the theme is the dog.
fn dog() -> bool {
    theme::current() == Theme::Biscuit
}

pub fn bone(p: &Painter, center: Pos2, size: f32, color: Color32, angle: f32) {
    let at = |x: f32, y: f32| center + turned(vec2(x, y) * size, angle);
    p.line_segment(
        [at(-0.3, 0.0), at(0.3, 0.0)],
        Stroke::new(size * 0.2, color),
    );
    for (x, y) in [(-0.33, -0.12), (-0.33, 0.12), (0.33, -0.12), (0.33, 0.12)] {
        p.circle_filled(at(x, y), size * 0.15, color);
    }
}

fn ball(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let line = Stroke::new((size * 0.07).max(1.0), color);
    p.circle_stroke(center, size * 0.36, line);
    for side in [-1.0_f32, 1.0] {
        p.add(Shape::line(
            (0..=8)
                .map(|i| {
                    let a = (i as f32 / 8.0 - 0.5) * 1.9;
                    center + vec2(side * (0.46 - a.cos() * 0.3), a.sin() * 0.36) * size
                })
                .collect(),
            line,
        ));
    }
}

fn fish(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * size;
    p.add(egui::epaint::EllipseShape {
        center: at(0.08, 0.0),
        radius: vec2(0.36, 0.2) * size,
        fill: color,
        stroke: Stroke::NONE,
        angle: 0.0,
    });
    p.add(Shape::convex_polygon(
        vec![at(-0.22, 0.0), at(-0.48, -0.22), at(-0.48, 0.22)],
        color,
        Stroke::NONE,
    ));
}

/// A cat's face in lines, for pages with nothing on them.
pub fn face(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * size;
    let line = Stroke::new((size * 0.045).max(1.5), color);
    if dog() {
        return dog_face(p, center, size, color);
    }
    p.add(egui::epaint::EllipseShape {
        center: at(0.0, 0.08),
        radius: vec2(0.46, 0.38) * size,
        fill: Color32::TRANSPARENT,
        stroke: line,
        angle: 0.0,
    });
    for side in [-1.0, 1.0] {
        p.add(Shape::line(
            vec![
                at(side * 0.42, -0.08),
                at(side * 0.4, -0.48),
                at(side * 0.14, -0.28),
            ],
            line,
        ));
        // Closed, happy eyes.
        p.add(Shape::line(
            vec![
                at(side * 0.26, 0.04),
                at(side * 0.18, -0.03),
                at(side * 0.1, 0.04),
            ],
            line,
        ));
        for (from, to) in [(0.14, 0.1), (0.22, 0.26)] {
            p.line_segment([at(side * 0.3, from), at(side * 0.64, to)], line);
        }
        p.circle_filled(
            at(side * 0.27, 0.2),
            size * 0.06,
            alpha(theme::accent(), 0.45),
        );
        p.add(Shape::line(
            vec![at(0.0, 0.17), at(side * 0.04, 0.23), at(side * 0.1, 0.19)],
            line,
        ));
    }
    heart(p, at(0.0, 0.14), size * 0.09, color);
}

fn dog_face(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * size;
    let line = Stroke::new((size * 0.045).max(1.5), color);
    p.add(egui::epaint::EllipseShape {
        center: at(0.0, 0.04),
        radius: vec2(0.36, 0.38) * size,
        fill: Color32::TRANSPARENT,
        stroke: line,
        angle: 0.0,
    });
    for side in [-1.0_f32, 1.0] {
        // Floppy ears.
        p.add(Shape::line(
            vec![
                at(side * 0.22, -0.32),
                at(side * 0.46, -0.36),
                at(side * 0.56, -0.08),
                at(side * 0.52, 0.14),
                at(side * 0.4, 0.14),
                at(side * 0.33, -0.1),
            ],
            line,
        ));
        p.circle_filled(at(side * 0.15, -0.07), size * 0.045, color);
        p.add(Shape::line(
            vec![at(0.0, 0.17), at(side * 0.05, 0.24), at(side * 0.13, 0.19)],
            line,
        ));
    }
    p.add(egui::epaint::EllipseShape {
        center: at(0.0, 0.11),
        radius: vec2(0.085, 0.06) * size,
        fill: color,
        stroke: Stroke::NONE,
        angle: 0.0,
    });
    p.circle_filled(at(0.0, 0.31), size * 0.055, alpha(theme::accent(), 0.8));
}

/// Two ears that stick out above `rect`.
pub fn ears(p: &Painter, rect: Rect, fur: Color32) {
    for side in [-1.0_f32, 1.0] {
        let x = rect.center().x + side * (rect.width() / 2.0 - 56.0);
        let base = rect.top() + 4.0;
        if dog() {
            // Hanging over the edge instead of standing up.
            p.add(egui::epaint::EllipseShape {
                center: pos2(x + side * 20.0, base + 7.0),
                radius: vec2(10.0, 19.0),
                fill: theme::raised(),
                stroke: Stroke::new(1.2, theme::accent()),
                angle: -side * 0.5,
            });
            continue;
        }
        let tip = pos2(x + side * 7.0, base - 18.0);
        p.add(Shape::convex_polygon(
            vec![pos2(x - 18.0, base), tip, pos2(x + 18.0, base)],
            fur,
            Stroke::new(1.2, theme::accent()),
        ));
        p.add(Shape::convex_polygon(
            vec![
                pos2(x - 9.0, base - 1.0),
                pos2(x + side * 5.0, base - 12.0),
                pos2(x + 9.0, base - 1.0),
            ],
            alpha(theme::accent(), 0.75),
            Stroke::NONE,
        ));
    }
}

/// Faint paws, hearts and fish on the page background. They never move, so they cost nothing.
pub fn backdrop(p: &Painter, rect: Rect) {
    const STEP: f32 = 190.0;
    let color = alpha(theme::accent(), 0.085);
    let mut row = 0;
    let mut y = rect.top() + 110.0;
    while y < rect.bottom() {
        let mut column = 0;
        let mut x = rect.left() + if row % 2 == 0 { 40.0 } else { 135.0 };
        while x < rect.right() {
            let n = (row * 7 + column * 3) % 11;
            let at = pos2(x + (n as f32 - 5.0) * 4.0, y + (n as f32 * 13.0) % 36.0);
            match n {
                0..=5 => paw(p, at, 30.0, color, (n as f32 - 3.0) * 0.22),
                6..=8 if dog() => bone(p, at, 34.0, color, (n as f32 - 7.0) * 0.6),
                6..=8 => heart(p, at, 22.0, color),
                _ if dog() => ball(p, at, 32.0, color),
                _ => fish(p, at, 34.0, color),
            }
            x += STEP;
            column += 1;
        }
        y += STEP * 0.72;
        row += 1;
    }
}

/// How long a burst is in the air.
const LIFE: f64 = 0.8;

/// Paws and hearts that fly up from where somebody clicked. Asks for frames only while they do.
pub fn bursts(ctx: &Context, still: bool) {
    let id = Id::unique("cute-bursts");
    if !on() || still {
        ctx.data_mut(|d| d.remove::<Vec<(Pos2, f64)>>(id));
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut list: Vec<(Pos2, f64)> = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    list.retain(|(_, since)| now - since < LIFE);
    let click = ctx.input(|i| {
        i.pointer
            .primary_clicked()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if let Some(at) = click {
        list.push((at, now));
        // A few are enough, however fast the clicks come.
        if list.len() > 6 {
            list.remove(0);
        }
    }
    let p = ctx.layer_painter(LayerId::new(Order::Tooltip, id));
    for (at, since) in &list {
        let k = ((now - since) / LIFE) as f32;
        let out = theme::ease_out(k);
        for i in 0..5 {
            let angle = -std::f32::consts::FRAC_PI_2 + (i as f32 - 2.0) * 0.62;
            let far = 18.0 + out * (34.0 + (i % 2) as f32 * 16.0);
            let pos = *at + vec2(angle.cos(), angle.sin()) * far + vec2(0.0, k * k * 26.0);
            let color = alpha(theme::accent(), (1.0 - k) * 0.95);
            if i % 2 == 0 {
                paw(&p, pos, 15.0, color, (i as f32 - 2.0) * 0.35);
            } else if dog() {
                bone(&p, pos, 16.0, color, k * 4.0 + i as f32);
            } else {
                heart(&p, pos, 12.0, color);
            }
        }
    }
    if !list.is_empty() {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, list));
}
