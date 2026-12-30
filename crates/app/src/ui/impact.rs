//! What flies about when the pet runs into an edge: dust, a short ring and, after a hard hit,
//! sparks. Made of the same pixels as the pet, each picture depends on nothing but the hit and its
//! age, and the amount follows the strength of the hit.

use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2, vec2};

use crate::pet::physics::Hit;
use crate::theme::{self, alpha};

/// More than this at once is only noise.
const MOST: usize = 4;
/// Hits right after each other share one.
const GAP: f64 = 0.09;
/// Weaker ones only show in its body.
const FAINT: f32 = 0.12;

struct Burst {
    hit: Hit,
    born: f64,
    seed: u32,
}

impl Burst {
    fn lasts(&self) -> f32 {
        0.32 + 0.28 * self.hit.strength
    }
}

#[derive(Default)]
pub struct Impacts {
    bursts: Vec<Burst>,
    count: u32,
}

impl Impacts {
    pub fn add(&mut self, hit: Hit, now: f64) {
        let soon = self.bursts.last().is_some_and(|b| now - b.born < GAP);
        if hit.strength < FAINT || soon {
            return;
        }
        if self.bursts.len() == MOST {
            self.bursts.remove(0);
        }
        self.count = self.count.wrapping_add(1);
        self.bursts.push(Burst {
            hit,
            born: now,
            seed: self.count.wrapping_mul(0x9e37_79b9),
        });
    }

    /// `pixel` is the size of the pet's pixels. True while there is something to see.
    pub fn draw(&mut self, p: &Painter, now: f64, pixel: f32) -> bool {
        self.bursts.retain(|b| now - b.born < f64::from(b.lasts()));
        for b in &self.bursts {
            for (at, size, color) in pixels(b, (now - b.born) as f32, pixel) {
                p.rect_filled(Rect::from_center_size(at, Vec2::splat(size)), 0.0, color);
            }
        }
        !self.bursts.is_empty()
    }
}

/// Between 0 and 1, always the same for the same numbers.
fn chance(seed: u32, n: u32) -> f32 {
    let mut s = seed ^ n.wrapping_mul(0x85eb_ca6b);
    s ^= s >> 15;
    s = s.wrapping_mul(0x2c1b_3c6d);
    s ^= s >> 13;
    (s % 1000) as f32 / 1000.0
}

fn pixels(b: &Burst, age: f32, pixel: f32) -> Vec<(Pos2, f32, Color32)> {
    let Hit {
        at,
        normal,
        strength,
    } = b.hit;
    let k = (age / b.lasts()).clamp(0.0, 1.0);
    let out = 1.0 - (1.0 - k).powi(3);
    let along = vec2(-normal.y, normal.x);
    let mut all = Vec::new();

    // Dust to both sides of the point, which rises a little and gets smaller.
    let dust = 4 + (strength * 10.0) as u32;
    for n in 0..dust {
        let side = if n % 2 == 0 { 1.0 } else { -1.0 };
        let far = (6.0 + 20.0 * chance(b.seed, n)) * (0.5 + strength);
        let up = (1.0 + 7.0 * chance(b.seed, n + 50)) * (0.4 + strength);
        let to = along * side * far * out + normal * up * out;
        let size = if chance(b.seed, n + 90) < 0.4 {
            2.0
        } else {
            1.0
        };
        let color = alpha(theme::muted(), (1.0 - k) * 0.75);
        all.push((at + to * pixel, size * pixel, color));
    }

    // A ring that lies on the edge, over in the first half.
    let ring = age / (b.lasts() * 0.55);
    if strength > 0.3 && ring < 1.0 {
        let radius = (6.0 + 24.0 * strength) * (1.0 - (1.0 - ring).powi(2));
        let color = alpha(theme::text(), (1.0 - ring) * 0.5 * strength);
        for n in 0..=16 {
            let a = n as f32 / 16.0 * std::f32::consts::PI;
            let to = along * a.cos() * radius + normal * a.sin() * radius * 0.45;
            all.push((at + to * pixel, pixel, color));
        }
    }

    // Little stars: a cross of five pixels, in the end only its middle.
    if strength > 0.55 {
        for n in 0..2 + ((strength - 0.55) * 7.0) as u32 {
            let turn = (chance(b.seed, n + 200) - 0.5) * 2.2;
            let to = (normal * turn.cos() + along * turn.sin())
                * (10.0 + 18.0 * chance(b.seed, n + 300))
                * out;
            let fall = vec2(0.0, 14.0 * k * k);
            let (middle, color) = (at + (to + fall) * pixel, alpha(theme::amber(), 1.0 - k));
            all.push((middle, pixel, color));
            if k < 0.6 {
                for d in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
                    all.push((middle + d * pixel, pixel, color));
                }
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn hit(strength: f32) -> Hit {
        Hit {
            at: pos2(100.0, 600.0),
            normal: vec2(0.0, -1.0),
            strength,
        }
    }

    fn burst(strength: f32) -> Burst {
        Burst {
            hit: hit(strength),
            born: 0.0,
            seed: 7,
        }
    }

    #[test]
    fn stronger_hits_show_more_and_reach_further() {
        let seen = |s: f32| {
            let all = pixels(&burst(s), 0.1, 2.0);
            let far = |(at, _, _): &(Pos2, f32, Color32)| (*at - pos2(100.0, 600.0)).length();
            (all.len(), all.iter().map(far).fold(0.0, f32::max))
        };
        let (soft, middle, hard) = (seen(0.15), seen(0.5), seen(1.0));
        assert!(soft.0 < middle.0 && middle.0 < hard.0 && hard.0 < 60);
        assert!(soft.1 < middle.1 && middle.1 < hard.1 && hard.1 < 120.0);
        // Nothing gets to the other side of the edge at first.
        assert!(
            pixels(&burst(1.0), 0.05, 2.0)
                .iter()
                .all(|(at, ..)| at.y <= 602.0)
        );
    }

    #[test]
    fn bounces_in_a_row_stay_few_and_end() {
        let mut i = Impacts::default();
        i.add(hit(0.05), 0.0);
        assert!(i.bursts.is_empty());
        for n in 0..50 {
            i.add(hit(1.0), f64::from(n) * 0.05);
        }
        assert!(i.bursts.len() <= MOST);
        let ctx = eframe::egui::Context::default();
        let p = ctx.layer_painter(eframe::egui::LayerId::background());
        assert!(i.draw(&p, 2.46, 2.0));
        assert!(!i.draw(&p, 4.0, 2.0));
    }
}
