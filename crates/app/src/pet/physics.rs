//! How the pet's body moves when it is carried, thrown and bumped: it hangs from where it was
//! grabbed and swings, ears and tail lag behind, and it squashes when it hits something. All in
//! points and seconds, no drawing.

use eframe::egui::{Pos2, Rect, Vec2, vec2};

/// How strongly the body follows the hand sideways, and how fast that dies down.
const SWING: (f32, f32) = (90.0, 6.0);
/// Ears, tail and tentacles are softer than the body.
const SWAY: (f32, f32) = (130.0, 8.0);
const SQUASH: (f32, f32) = (380.0, 14.0);
/// Share of speed that is left after one second of flying.
const GLIDE: f32 = 0.06;
const BOUNCE: f32 = 0.55;
const FASTEST: f32 = 2600.0;
/// Changes of direction while shaken until it is dizzy.
const DIZZY: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Physics {
    /// Top left corner.
    pub pos: Pos2,
    pub vel: Vec2,
    /// Where it is held, from the top left corner.
    grab: Option<Vec2>,
    flying: bool,
    /// Radians; positive moves the feet to the left.
    pub tilt: f32,
    tilt_speed: f32,
    /// How far soft parts trail behind, as a part of the body's width.
    pub sway: Vec2,
    sway_speed: Vec2,
    /// Positive is flat and wide, negative long.
    pub squash: f32,
    squash_speed: f32,
    shake: f32,
}

impl Physics {
    pub fn held(&self) -> bool {
        self.grab.is_some()
    }

    /// Where it hangs from, as a part of its size.
    pub fn grab_point(&self, side: f32) -> Option<Vec2> {
        self.grab.map(|g| g / side.max(1.0))
    }

    /// Something still moves, so more frames are needed.
    pub fn moving(&self) -> bool {
        self.grab.is_some()
            || self.flying
            || self.tilt.abs() > 0.004
            || self.tilt_speed.abs() > 0.05
            || self.sway.length() > 0.004
            || self.sway_speed.length() > 0.05
            || self.squash.abs() > 0.004
            || self.squash_speed.abs() > 0.05
    }

    /// Forgets all movement, for a pet that was put somewhere.
    pub fn rest(&mut self, pos: Pos2) {
        *self = Self {
            pos,
            ..Self::default()
        };
    }

    pub fn pick_up(&mut self, pointer: Pos2) {
        self.grab = Some(pointer - self.pos);
        self.flying = false;
        self.shake = 0.0;
    }

    /// Lets go; it keeps the hand's speed. True if it was shaken until dizzy.
    pub fn drop_it(&mut self) -> bool {
        self.grab = None;
        self.flying = self.vel.length() > 60.0;
        if !self.flying {
            self.vel = Vec2::ZERO;
            self.squash_speed += 2.4;
        }
        let dizzy = self.shake >= DIZZY;
        self.shake = 0.0;
        dizzy
    }

    /// A push without moving, for a poke.
    pub fn poke(&mut self, side: f32) {
        self.squash_speed += 4.0;
        self.tilt_speed += side.signum() * 2.0;
        self.sway_speed += vec2(-side.signum() * 1.4, -1.0);
    }

    /// Advances by `dt`. `pointer` is where the hand is, `area` what it stays inside of.
    pub fn step(&mut self, dt: f32, pointer: Option<Pos2>, area: Rect, side: f32) {
        let dt = dt.clamp(0.0, 0.05);
        if dt == 0.0 {
            return;
        }
        let before = self.vel;
        if let Some(grab) = self.grab {
            if let Some(pointer) = pointer {
                let target = inside(pointer - grab, area, side).0;
                // Smoothed, or a mouse that reports unevenly would make it tremble.
                let measured = (target - self.pos) / dt;
                self.vel += (measured - self.vel) * (dt * 30.0).min(1.0);
                self.pos = target;
            }
            if before.x * self.vel.x < 0.0 && (before.x - self.vel.x).abs() > 120.0 {
                self.shake += 1.0;
            }
            self.shake = (self.shake - dt * 1.6).max(0.0);
        } else if self.flying {
            self.vel = capped(self.vel);
            let (pos, hit) = inside(self.pos + self.vel * dt, area, side);
            self.pos = pos;
            for (hit, speed) in [(hit.0, &mut self.vel.x), (hit.1, &mut self.vel.y)] {
                if hit {
                    self.squash_speed += (speed.abs() / FASTEST * 14.0).min(6.0);
                    *speed *= -BOUNCE;
                }
            }
            self.vel *= GLIDE.powf(dt);
            if self.vel.length() < 40.0 {
                (self.vel, self.flying) = (Vec2::ZERO, false);
            }
        } else {
            self.vel = Vec2::ZERO;
        }
        let accel = (self.vel - before) / dt;

        // The body leans against the air and swings from every change of speed.
        let lean = (self.vel.x * 0.00055).clamp(-0.7, 0.7);
        let push = (accel.x * 0.0035).clamp(-60.0, 60.0);
        let target = if self.grab.is_some() || self.flying {
            lean
        } else {
            0.0
        };
        let trail = vec2(-self.vel.x, -self.vel.y) * 0.00022;
        let trail = vec2(trail.x.clamp(-0.2, 0.2), trail.y.clamp(-0.16, 0.16));
        let flat = if self.grab.is_some() { -0.07 } else { 0.0 };
        // Small steps keep the springs stable at any frame rate.
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            self.tilt_speed +=
                (SWING.0 * (target - self.tilt) - SWING.1 * self.tilt_speed + push) * h;
            self.tilt = (self.tilt + self.tilt_speed * h).clamp(-1.25, 1.25);
            self.sway_speed += ((trail - self.sway) * SWAY.0 - self.sway_speed * SWAY.1) * h;
            self.sway += self.sway_speed * h;
            self.squash_speed +=
                (SQUASH.0 * (flat - self.squash) - SQUASH.1 * self.squash_speed) * h;
            self.squash = (self.squash + self.squash_speed * h).clamp(-0.22, 0.3);
            left -= h;
        }
        if !self.moving() {
            self.rest(self.pos);
        }
    }
}

fn capped(v: Vec2) -> Vec2 {
    if v.length() > FASTEST {
        v.normalized() * FASTEST
    } else {
        v
    }
}

/// `pos` moved into `area`, and which sides it ran into.
fn inside(pos: Pos2, area: Rect, side: f32) -> (Pos2, (bool, bool)) {
    let max = (area.max - Vec2::splat(side)).max(area.min);
    let out = pos.clamp(area.min, max);
    (out, (out.x != pos.x, out.y != pos.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    const AREA: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(800.0, 600.0),
    };
    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn swings_when_carried_and_settles_after_being_put_down() {
        let mut p = Physics::default();
        p.rest(pos2(100.0, 100.0));
        p.pick_up(pos2(140.0, 110.0));
        let mut hand = pos2(140.0, 110.0);
        for _ in 0..12 {
            hand.x += 14.0;
            p.step(DT, Some(hand), AREA, 86.0);
        }
        // Moving right, the feet trail to the left and the ears too.
        assert!(p.tilt > 0.1, "{}", p.tilt);
        assert!(p.sway.x < -0.02, "{:?}", p.sway);
        assert!(p.pos.x > 200.0);
        for _ in 0..600 {
            p.step(DT, Some(hand), AREA, 86.0);
        }
        assert!(!p.drop_it());
        for _ in 0..600 {
            p.step(DT, None, AREA, 86.0);
        }
        assert!(!p.moving());
        assert!((p.tilt, p.squash) == (0.0, 0.0));
    }

    #[test]
    fn thrown_it_bounces_off_the_walls_and_stays_inside() {
        let mut p = Physics::default();
        p.rest(pos2(600.0, 100.0));
        p.pick_up(p.pos);
        let mut hand = p.pos;
        for _ in 0..6 {
            hand.x += 30.0;
            p.step(DT, Some(hand), AREA, 86.0);
        }
        p.drop_it();
        let mut turned = false;
        for _ in 0..900 {
            p.step(DT, None, AREA, 86.0);
            turned |= p.vel.x < 0.0;
            assert!(AREA.contains(p.pos) && p.pos.x <= 800.0 - 86.0);
        }
        assert!(turned && !p.moving());
    }

    #[test]
    fn shaking_makes_it_dizzy() {
        let mut p = Physics::default();
        p.rest(pos2(300.0, 200.0));
        p.pick_up(p.pos);
        for i in 0..90 {
            let x = if (i / 6) % 2 == 0 { 380.0 } else { 220.0 };
            p.step(DT, Some(pos2(x, 200.0)), AREA, 86.0);
        }
        assert!(p.drop_it());
    }
}
