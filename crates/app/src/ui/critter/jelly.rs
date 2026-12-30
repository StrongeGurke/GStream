//! The body of Lumi, the glowing jellyfish: a see-through bell with a frilled rim, lit from
//! inside, and tentacles that trail behind every movement.

use std::f32::consts::{PI, TAU};

use eframe::egui::{Color32, Mesh, Painter, Pos2, Shape, Stroke, Vec2, vec2};

use super::{Body, Look, rgb};
use crate::pet::Mood;
use crate::theme::alpha;

pub(super) struct Motion {
    pub t: f32,
    pub swell: f32,
    pub mood: Mood,
    pub lean: f32,
    pub head_y: f32,
    pub turn: Vec2,
    /// Grid units the soft parts trail by.
    pub sway: Vec2,
    pub moving: bool,
}

/// A round glow that fades out.
fn glow(p: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    const SIDES: u32 = 32;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for side in 0..SIDES {
        let a = side as f32 / SIDES as f32 * TAU;
        mesh.colored_vertex(
            center + vec2(a.cos() * radius.x, a.sin() * radius.y),
            Color32::TRANSPARENT,
        );
    }
    for side in 0..SIDES {
        mesh.add_triangle(0, 1 + side, 1 + (side + 1) % SIDES);
    }
    p.add(Shape::mesh(mesh));
}

/// How fast and how far the tentacles wave.
fn wave(mood: Mood) -> (f32, f32) {
    match mood {
        Mood::Dance => (8.0, 5.0),
        Mood::Walk(..) | Mood::Jump => (10.0, 3.5),
        Mood::Happy | Mood::Play | Mood::Tail => (6.0, 4.0),
        Mood::Held => (5.0, 2.0),
        _ => (2.0, 2.4),
    }
}

/// One tentacle from `(x, y)` on the grid downwards.
fn tentacle(body: &Body, m: &Motion, x: f32, y: f32, length: f32, phase: f32) -> Vec<Pos2> {
    const PARTS: usize = 12;
    let (speed, reach) = wave(m.mood);
    let t = if m.moving { m.t } else { 0.0 };
    (0..=PARTS)
        .map(|i| {
            let k = i as f32 / PARTS as f32;
            let swing = (t * speed - k * 5.0 + phase).sin() * reach * k;
            // The further from the bell, the more it trails.
            let trail = m.sway * k * k * 1.7;
            body.at(x + m.lean * 0.4 + swing + trail.x, y + length * k + trail.y)
        })
        .collect()
}

fn strand(p: &Painter, points: &[Pos2], width: f32, color: Color32) {
    let n = points.len().max(2) - 1;
    for (i, pair) in points.windows(2).enumerate() {
        let thin = 1.0 - i as f32 / n as f32 * 0.72;
        p.line_segment([pair[0], pair[1]], Stroke::new(width * thin, color));
        p.circle_filled(pair[1], width * thin * 0.5, color);
    }
}

pub(super) fn body(p: &Painter, body: &Body, look: &Look, m: Motion) {
    let s = body.s;
    let asleep = m.mood == Mood::Sleep;
    let base = look.fur;
    let light = look.light;
    // Colors wander while it dances.
    let base = if m.mood == Mood::Dance && m.moving {
        let k = (m.t * 1.6).sin() * 0.5 + 0.5;
        base.lerp_to_gamma(rgb(206, 126, 255), k)
    } else {
        base
    };
    let bright = match m.mood {
        Mood::Sleep => 0.45,
        Mood::Happy | Mood::Dance | Mood::Trick => 1.35,
        _ => 1.0,
    };
    // The bell breathes; a pulse carries it upwards.
    let pulse = match m.mood {
        Mood::Jump | Mood::Walk(..) if m.moving => (m.t * 9.0).sin() * 0.1,
        _ => m.swell * 0.05,
    };
    let center = vec2(50.0 + m.lean + m.turn.x * 0.3, m.head_y + 2.0);
    let (rx, ry) = (31.0 * (1.0 + pulse), 28.0 * (1.0 - pulse));
    let at = |x: f32, y: f32| body.at(center.x + x, center.y + y);

    glow(
        p,
        at(0.0, 0.0),
        body.size(rx + 17.0, ry + 17.0),
        alpha(base, 0.3 * bright),
    );

    // Behind the face: long thin tentacles.
    let rim_y = center.y + ry * 0.62;
    let short = if asleep { 0.55 } else { 1.0 };
    for (i, x) in [-23.0_f32, -13.0, 13.0, 23.0, -4.0, 4.0]
        .into_iter()
        .enumerate()
    {
        let thin = i < 4;
        let length = if thin { 30.0 } else { 26.0 } * short;
        let raised = i == 3 && matches!(m.mood, Mood::Wave | Mood::Groom);
        let points = if raised {
            // One of them comes up to wave or to wipe the face.
            let swing = if m.moving {
                (m.t * 10.0).sin() * 4.0
            } else {
                0.0
            };
            let (tx, ty) = if m.mood == Mood::Wave {
                (38.0 + swing, -14.0)
            } else {
                (14.0, 6.0 + swing * 0.5)
            };
            (0..=10)
                .map(|n| {
                    let k = n as f32 / 10.0;
                    let y = ry * 0.6 + (ty - ry * 0.6) * k + (k * PI).sin() * 10.0;
                    at(x + (tx - x) * k, y)
                })
                .collect()
        } else {
            tentacle(body, &m, 50.0 + x, rim_y, length, i as f32 * 1.7)
        };
        let color = if thin {
            alpha(base.lerp_to_gamma(light, 0.3), 0.85 * bright.min(1.0))
        } else {
            alpha(rgb(214, 150, 255), 0.9 * bright.min(1.0))
        };
        strand(p, &points, if thin { 3.0 } else { 6.2 } * s, color);
        if thin
            && !raised
            && let Some(end) = points.last()
        {
            p.circle_filled(*end, 2.0 * s, alpha(light, bright.min(1.0)));
        }
    }

    // The bell: a dome with a wavy lower edge, brighter towards its heart.
    const SIDES: usize = 40;
    let ripple = if m.moving {
        m.t * wave(m.mood).0 * 0.5
    } else {
        0.0
    };
    let outline: Vec<Pos2> = (0..SIDES)
        .map(|i| {
            let a = i as f32 / SIDES as f32 * TAU;
            let (sin, cos) = a.sin_cos();
            if sin <= 0.0 {
                at(cos * rx, sin * ry)
            } else {
                // Flat below, with scallops.
                let frill = (cos * PI * 3.0 + ripple).cos().abs() * 5.0;
                at(cos * rx, sin * ry * 0.55 + frill * sin.min(0.6))
            }
        })
        .collect();
    let mut mesh = Mesh::default();
    let heart = at(-4.0, -6.0);
    mesh.colored_vertex(heart, alpha(base.lerp_to_gamma(Color32::WHITE, 0.55), 0.97));
    for (i, point) in outline.iter().enumerate() {
        let a = i as f32 / SIDES as f32 * TAU;
        let middle = heart + (*point - heart) * 0.62;
        let shade = base.lerp_to_gamma(rgb(40, 30, 120), (a.sin() * 0.3 + 0.22).clamp(0.0, 0.55));
        mesh.colored_vertex(middle, alpha(base.lerp_to_gamma(light, 0.2), 0.93));
        mesh.colored_vertex(*point, alpha(shade, 0.82));
    }
    for i in 0..SIDES as u32 {
        let next = (i + 1) % SIDES as u32;
        let (m0, o0) = (1 + 2 * i, 2 + 2 * i);
        let (m1, o1) = (1 + 2 * next, 2 + 2 * next);
        mesh.add_triangle(0, m0, m1);
        mesh.add_triangle(m0, o0, o1);
        mesh.add_triangle(m0, o1, m1);
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::closed_line(
        outline,
        Stroke::new(1.6 * s, alpha(light, 0.9 * bright.min(1.0))),
    ));
    // A highlight like wet glass, and spots of light inside.
    glow(
        p,
        at(-13.0, -15.0),
        body.size(12.0, 8.0),
        alpha(Color32::WHITE, 0.75),
    );
    p.circle_filled(at(-18.0, -12.0), 2.4 * s, alpha(Color32::WHITE, 0.95));
    for (i, (x, y)) in [(15.0, -13.0), (-22.0, 2.0), (22.0, 3.0), (4.0, -20.0)]
        .into_iter()
        .enumerate()
    {
        let t = if m.moving { m.t } else { 0.0 };
        let shine = 0.55 + 0.45 * (t * 2.4 + i as f32 * 1.9).sin();
        glow(
            p,
            at(x, y),
            body.size(5.0, 5.0),
            alpha(light, shine * bright.min(1.0)),
        );
    }
    // A dim night light while it sleeps.
    if asleep {
        p.add(Shape::convex_polygon(
            vec![at(-rx, 0.0), at(0.0, -ry), at(rx, 0.0), at(0.0, ry * 0.5)],
            Color32::from_black_alpha(60),
            Stroke::NONE,
        ));
    }
}
