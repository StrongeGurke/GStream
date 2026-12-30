//! How the pet's body moves when it is carried, thrown and bumped: it hangs from where it was
//! grabbed and swings, falls if it was really thrown, and squashes when it hits something. All in
//! points and seconds, no drawing. Time goes on in steps of the same length, so that a throw ends
//! at the same place however fast the screen is.

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};

const STEP: f32 = 1.0 / 240.0;
/// Longer pauses than this between two frames are left out.
const LONGEST: f32 = 0.05;

/// How firmly it follows the hand: at first, as if it had weight, and once it is up.
const GRIP: (f32, f32) = (16.0, 46.0);
const LIFT: f32 = 0.18;
/// Seconds over which the hand's speed is averaged.
const HAND: f32 = 0.022;
/// A hand slows down just before it opens. This long the speed from before still counts.
const MEMORY: f32 = 0.055;

/// Below this it is put down, above `THROW` it is thrown and falls. In between it glides on.
const SLOW: f32 = 90.0;
const THROW: f32 = 650.0;
const FASTEST: f32 = 2600.0;
const GRAVITY: f32 = 2600.0;
const FRICTION: f32 = 1500.0;
/// Hits slower than this neither bounce nor show.
const SOFT: f32 = 140.0;
/// A hit at this speed is as strong as it gets.
const HARD: f32 = 1900.0;
/// Harder than this it needs a moment.
const DAZED: f32 = 0.8;
/// Changes of direction while shaken until it is dizzy.
const DIZZY: f32 = 5.0;

/// Stiffness and damping of the lean in the hand, in the air and on the ground.
const SWING: (f32, f32) = (90.0, 7.0);
const TUMBLE: (f32, f32) = (45.0, 5.0);
const STAND: (f32, f32) = (240.0, 20.0);
const SQUASH: (f32, f32) = (380.0, 15.0);

/// It ran into an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub at: Pos2,
    /// Away from the edge.
    pub normal: Vec2,
    /// 0 to 1.
    pub strength: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Physics {
    /// Top left corner after the last whole step.
    pos: Pos2,
    /// The same at the time of the frame.
    shown: Pos2,
    vel: Vec2,
    /// Time that didn't fill a step yet.
    left: f32,
    /// Where it is held, from the top left corner.
    grab: Option<Vec2>,
    /// Where the hand was at the last frame, and its speed.
    hand: Option<Pos2>,
    hand_vel: Vec2,
    /// The speed it would be thrown with.
    fling: Vec2,
    /// Whether it is held against an edge, sideways and upright.
    pressed: [bool; 2],
    /// 0 when picked up, 1 once it is up.
    lift: f32,
    flying: bool,
    /// Thrown, not just let go.
    falls: bool,
    /// Radians; positive moves the feet to the left.
    pub tilt: f32,
    tilt_speed: f32,
    /// What it turns around, from the top left corner.
    pivot: Vec2,
    /// Hides that this point changed.
    slip: Vec2,
    /// Positive is flat and wide, negative long.
    pub squash: f32,
    squash_speed: f32,
    shake: f32,
    towards: f32,
    dizzy: bool,
    landed: bool,
    hits: Vec<Hit>,
}

impl Physics {
    pub fn held(&self) -> bool {
        self.grab.is_some()
    }

    pub fn place(&self) -> Pos2 {
        self.shown
    }

    /// Nobody holds or threw it, so it is where it belongs, whatever still wobbles.
    pub fn stand(&mut self, at: Pos2) {
        if self.grab.is_none() && !self.flying {
            (self.pos, self.shown) = (at, at);
        }
    }

    /// The point it turns around, and how far off it is drawn.
    pub fn pivot(&self, side: f32) -> (Vec2, Vec2) {
        let standing = self.pivot == Vec2::ZERO;
        let pivot = if standing { feet(side) } else { self.pivot };
        (pivot, self.slip)
    }

    /// Something still moves, so more frames are needed.
    pub fn moving(&self) -> bool {
        self.grab.is_some()
            || self.flying
            || self.tilt.abs() > 0.004
            || self.tilt_speed.abs() > 0.05
            || self.squash.abs() > 0.004
            || self.squash_speed.abs() > 0.05
            || self.slip.length() > 0.2
    }

    /// Forgets all movement, for a pet that was put somewhere.
    pub fn rest(&mut self, pos: Pos2) {
        // Nobody asked for these yet.
        let (landed, dizzy) = (self.landed, self.dizzy);
        *self = Self {
            pos,
            shown: pos,
            landed,
            dizzy,
            hits: std::mem::take(&mut self.hits),
            ..Self::default()
        };
    }

    pub fn pick_up(&mut self, pointer: Pos2, side: f32) {
        let grab = pointer - self.pos;
        self.turn_around(grab, side);
        self.grab = Some(grab);
        (self.hand, self.hand_vel, self.fling) = (Some(pointer), Vec2::ZERO, Vec2::ZERO);
        (self.flying, self.falls, self.landed) = (false, false, false);
        self.pressed = [false; 2];
        (self.lift, self.shake, self.towards, self.dizzy) = (0.0, 0.0, 0.0, false);
        // It crouches for a moment before it gets long.
        self.squash_speed += 2.6;
    }

    /// Lets go. It keeps its speed.
    pub fn drop_it(&mut self, side: f32) {
        self.grab = None;
        self.dizzy = self.shake >= DIZZY;
        self.vel = capped(self.fling);
        let speed = self.vel.length();
        self.flying = speed > SLOW;
        self.falls = speed > THROW;
        if self.flying {
            self.turn_around(Vec2::splat(side / 2.0), side);
        } else {
            self.vel = Vec2::ZERO;
            self.land(side, 2.4);
        }
    }

    /// Once after it came to rest: whether it has to collect itself first.
    pub fn landed(&mut self) -> Option<bool> {
        std::mem::take(&mut self.landed).then(|| std::mem::take(&mut self.dizzy))
    }

    /// What it ran into since the last call.
    pub fn hits(&mut self) -> Vec<Hit> {
        std::mem::take(&mut self.hits)
    }

    /// A push without moving, for a poke. `from` is left (negative) or right of its middle.
    pub fn poke(&mut self, from: f32) {
        self.squash_speed += 3.4;
        self.tilt_speed += from.signum() * 1.5;
    }

    /// Something small that hides a change of pose.
    pub fn nod(&mut self) {
        self.squash_speed += 1.3;
    }

    /// Goes where the hand is and nothing else, for reduced motion. Without a hand it stands
    /// still at once, whatever it was about to do.
    pub fn carry(&mut self, pointer: Option<Pos2>, area: Rect, side: f32) {
        if self.grab.is_none() && self.moving() {
            self.landed |= self.flying;
            self.rest(self.shown);
        }
        if let (Some(grab), Some(pointer)) = (self.grab, pointer) {
            self.pos = inside(pointer - grab, area, side).0;
            self.shown = self.pos;
            self.vel = Vec2::ZERO;
        }
    }

    /// Advances by `dt`. `pointer` is where the hand is, `area` what it stays inside of.
    pub fn step(&mut self, dt: f32, pointer: Option<Pos2>, area: Rect, side: f32) {
        self.left += dt.clamp(0.0, LONGEST);
        let steps = (self.left / STEP + 1e-3) as usize;
        self.left = (self.left - steps as f32 * STEP).max(0.0);
        // The hand is only known once per frame, it moved evenly in between.
        let from = self.hand.or(pointer);
        for i in 1..=steps {
            let hand = match (from, pointer) {
                (Some(a), Some(b)) => Some(a + (b - a) * (i as f32 / steps as f32)),
                _ => from,
            };
            self.once(hand, area, side);
        }
        if steps > 0 && self.grab.is_some() {
            self.hand = pointer.or(self.hand);
        }
        self.shown = inside(self.pos + self.vel * self.left, area, side).0;
        if !self.moving() {
            self.rest(self.pos);
        }
    }

    fn once(&mut self, hand: Option<Pos2>, area: Rect, side: f32) {
        let before = self.vel;
        if let Some(grab) = self.grab {
            self.follow(hand, grab, area, side);
        } else if self.flying {
            self.fly(area, side);
        } else {
            self.vel = Vec2::ZERO;
        }
        self.lean((self.vel - before) / STEP);
    }

    /// A spring without overshoot that also knows the hand's speed, so it neither trembles nor
    /// stays behind.
    fn follow(&mut self, hand: Option<Pos2>, grab: Vec2, area: Rect, side: f32) {
        let target = hand.map_or(self.pos, |h| h - grab);
        // The first call only learns where the hand is.
        let last = self.hand.map_or(target, |h| h - grab);
        self.hand = hand;
        let measured = (target - last) / STEP;
        self.hand_vel += (measured - self.hand_vel) * (STEP / HAND);
        self.lift = (self.lift + STEP / LIFT).min(1.0);
        let eased = self.lift * self.lift * (3.0 - 2.0 * self.lift);
        let w = GRIP.0 + (GRIP.1 - GRIP.0) * eased;
        let pull = (target - self.pos) * w * w + (self.hand_vel - self.vel) * 2.0 * w;
        self.vel += pull * STEP;
        if self.vel.length() > self.fling.length() {
            self.fling = self.vel;
        } else {
            // The hand goes on where an edge stops the pet.
            self.fling += (self.hand_vel - self.fling) * (STEP / MEMORY);
        }
        let (pos, edge) = inside(self.pos + self.vel * STEP, area, side);
        self.pos = pos;
        // Swung against an edge it bumps once, however long it is pressed there.
        for (axis, normal) in [(edge.x, vec2(edge.x, 0.0)), (edge.y, vec2(0.0, edge.y))] {
            let i = usize::from(normal.x == 0.0);
            if axis != 0.0 {
                let speed = self.vel[i].abs();
                if !self.pressed[i] && speed > 2.0 * SOFT {
                    self.bounce(speed, normal, side);
                }
                self.vel[i] = 0.0;
            }
            self.pressed[i] = axis != 0.0;
        }

        let x = self.hand_vel.x;
        if x.abs() > 250.0 && x.signum() != self.towards {
            self.shake += if self.towards == 0.0 { 0.0 } else { 1.0 };
            self.towards = x.signum();
        }
        self.shake = (self.shake - STEP * 1.6).max(0.0);
    }

    fn fly(&mut self, area: Rect, side: f32) {
        let drag = if self.falls { 0.5 } else { 3.2 };
        if self.falls {
            self.vel.y += GRAVITY * STEP;
        }
        self.vel = capped(self.vel * (-drag * STEP).exp());
        let (pos, edge) = inside(self.pos + self.vel * STEP, area, side);
        self.pos = pos;
        if edge.x != 0.0 {
            let speed = self.vel.x.abs();
            self.vel.x = edge.x * self.bounce(speed, vec2(edge.x, 0.0), side);
            self.vel.y *= 0.9;
            self.tilt_speed += edge.x * (speed / HARD).min(1.0) * 7.0;
        }
        if edge.y != 0.0 {
            let speed = self.vel.y.abs();
            self.vel.y = edge.y * self.bounce(speed, vec2(0.0, edge.y), side);
            if speed > SOFT {
                self.vel.x *= 0.8;
            }
        }
        if self.falls {
            if edge.y < 0.0 && self.vel.y == 0.0 {
                // It slides on over the ground.
                let slower = (self.vel.x.abs() - FRICTION * STEP).max(0.0);
                self.vel.x = slower * self.vel.x.signum();
                if slower == 0.0 {
                    self.land(side, 0.0);
                }
            }
        } else if self.vel.length() < 30.0 {
            self.land(side, 1.2);
        }
    }

    /// The speed it comes back with. More of a hard hit is left, a soft one ends the movement.
    fn bounce(&mut self, speed: f32, normal: Vec2, side: f32) -> f32 {
        if speed < SOFT {
            return 0.0;
        }
        let strength = (speed / HARD).min(1.0);
        self.dizzy |= strength >= DAZED;
        self.squash_speed += 1.6 + 5.4 * strength;
        let middle = self.pos + Vec2::splat(side / 2.0);
        let hit = Hit {
            at: middle - normal * side / 2.0,
            normal,
            strength,
        };
        if self.hits.len() < 8 {
            self.hits.push(hit);
        }
        speed * (0.28 + 0.24 * strength)
    }

    fn land(&mut self, side: f32, bump: f32) {
        (self.flying, self.falls, self.landed) = (false, false, true);
        self.vel = Vec2::ZERO;
        self.squash_speed += bump;
        self.turn_around(feet(side), side);
    }

    /// Changes the point it turns around without a visible jump.
    fn turn_around(&mut self, to: Vec2, side: f32) {
        let from = self.pivot(side).0 - to;
        let (sin, cos) = self.tilt.sin_cos();
        let turned = vec2(from.x * cos - from.y * sin, from.x * sin + from.y * cos);
        self.slip += from - turned;
        self.pivot = to;
    }

    fn lean(&mut self, accel: Vec2) {
        let ((stiff, damp), target, push) = if self.grab.is_some() {
            let lean = (self.vel.x * 0.00045).clamp(-0.6, 0.6);
            (SWING, lean, (accel.x * 0.0022).clamp(-40.0, 40.0))
        } else if self.flying {
            (TUMBLE, (self.vel.x * 0.0003).clamp(-0.5, 0.5), 0.0)
        } else {
            (STAND, 0.0, 0.0)
        };
        self.tilt_speed += (stiff * (target - self.tilt) - damp * self.tilt_speed + push) * STEP;
        self.tilt = (self.tilt + self.tilt_speed * STEP).clamp(-1.1, 1.1);
        self.slip *= (-18.0 * STEP).exp();

        // It gets longer in the hand and the faster it is.
        let long = (self.vel.length() * 0.00004).min(0.08);
        let target = if self.grab.is_some() && self.lift > 0.35 {
            -0.06 - long
        } else if self.flying {
            -long
        } else {
            0.0
        };
        self.squash_speed +=
            (SQUASH.0 * (target - self.squash) - SQUASH.1 * self.squash_speed) * STEP;
        self.squash = (self.squash + self.squash_speed * STEP).clamp(-0.2, 0.28);
    }
}

fn feet(side: f32) -> Vec2 {
    vec2(side / 2.0, side)
}

fn capped(v: Vec2) -> Vec2 {
    if v.length() > FASTEST {
        v.normalized() * FASTEST
    } else {
        v
    }
}

/// `pos` moved into `area`, and the direction away from the edges it ran into.
fn inside(pos: Pos2, area: Rect, side: f32) -> (Pos2, Vec2) {
    let max = (area.max - Vec2::splat(side)).max(area.min);
    let out = pos2(
        pos.x.clamp(area.min.x, max.x),
        pos.y.clamp(area.min.y, max.y),
    );
    let away = |d: f32| if d == 0.0 { 0.0 } else { d.signum() };
    (out, vec2(away(out.x - pos.x), away(out.y - pos.y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(800.0, 600.0),
    };
    const SIDE: f32 = 86.0;
    const DT: f32 = 1.0 / 60.0;

    /// Picks it up at `from`, moves the hand with `speed` for `seconds` and lets go.
    fn throw(from: Pos2, speed: Vec2, seconds: f32, fps: f32) -> Physics {
        let mut p = Physics::default();
        p.rest(from);
        let start = from + vec2(40.0, 20.0);
        p.pick_up(start, SIDE);
        let frames = (seconds * fps).round() as usize;
        for i in 1..=frames {
            p.step(
                1.0 / fps,
                Some(start + speed * (i as f32 / fps)),
                AREA,
                SIDE,
            );
        }
        p.drop_it(SIDE);
        p
    }

    /// Until it stands still. Returns what it hit.
    fn settle(p: &mut Physics, fps: f32) -> Vec<Hit> {
        let mut hits = Vec::new();
        for _ in 0..(fps * 12.0) as usize {
            p.step(1.0 / fps, None, AREA, SIDE);
            hits.extend(p.hits());
            assert!(AREA.contains(p.place()) && p.place().x <= 800.0 - SIDE + 0.01);
        }
        assert!(!p.moving());
        assert_eq!((p.tilt, p.squash), (0.0, 0.0));
        hits
    }

    #[test]
    fn follows_the_hand_without_trembling() {
        let mut p = Physics::default();
        p.rest(pos2(100.0, 100.0));
        p.pick_up(pos2(140.0, 110.0), SIDE);
        // Reports of a mouse are uneven: nothing in one frame, twice as much in the next.
        let (mut last, mut speeds) = (p.place().x, Vec::new());
        for i in 0..60 {
            let x = 140.0 + 16.0 * (i / 2) as f32;
            p.step(DT, Some(pos2(x, 110.0)), AREA, SIDE);
            speeds.push(p.place().x - last);
            last = p.place().x;
        }
        assert!(speeds.iter().all(|s| *s > -0.01), "{speeds:?}");
        let late = &speeds[20..];
        let (low, high) = late
            .iter()
            .fold((99.0_f32, 0.0_f32), |(l, h), s| (l.min(*s), h.max(*s)));
        assert!(low > 3.0 && high < 13.0, "{low} {high}");
        // Feet trail behind, and it caught up with the hand.
        assert!(p.tilt > 0.05, "{}", p.tilt);
        assert!((p.place().x - (140.0 + 16.0 * 29.0 - 40.0)).abs() < 14.0);
    }

    #[test]
    fn crouches_before_it_gets_long() {
        let mut p = Physics::default();
        p.rest(pos2(300.0, 300.0));
        p.pick_up(pos2(340.0, 320.0), SIDE);
        let mut seen = Vec::new();
        for _ in 0..60 {
            p.step(DT, Some(pos2(340.0, 320.0)), AREA, SIDE);
            seen.push(p.squash);
        }
        assert!(seen[2] > 0.02, "{seen:?}");
        assert!((-0.09..-0.04).contains(seen.last().unwrap()), "{seen:?}");
    }

    #[test]
    fn put_down_it_stays_and_let_go_it_glides() {
        let mut p = throw(pos2(300.0, 200.0), Vec2::ZERO, 0.5, 60.0);
        assert_eq!(p.landed(), Some(false));
        assert!(settle(&mut p, 60.0).is_empty());
        assert!((p.place() - pos2(300.0, 200.0)).length() < 1.0);

        // Gently: a little further, but it doesn't fall.
        let mut p = throw(pos2(100.0, 200.0), vec2(350.0, 0.0), 0.5, 60.0);
        let let_go = p.place();
        assert_eq!(p.landed(), None);
        assert!(settle(&mut p, 60.0).is_empty());
        assert_eq!(p.landed(), Some(false));
        assert!((20.0..200.0).contains(&(p.place().x - let_go.x)));
        assert!((p.place().y - 200.0).abs() < 1.0);
    }

    #[test]
    fn a_hand_that_stopped_does_not_throw_but_one_that_just_opens_does() {
        let after = |pause: usize| {
            let mut p = Physics::default();
            p.rest(pos2(100.0, 300.0));
            p.pick_up(pos2(140.0, 320.0), SIDE);
            for i in 1..=15 + pause {
                let x = 140.0 + 20.0 * i.min(15) as f32;
                p.step(DT, Some(pos2(x, 320.0)), AREA, SIDE);
            }
            p.drop_it(SIDE);
            p.vel.x
        };
        assert!(
            after(0) > 1000.0 && after(2) > THROW,
            "{} {}",
            after(0),
            after(2)
        );
        assert!(after(24) < SLOW, "{}", after(24));
    }

    #[test]
    fn swung_against_an_edge_it_bumps_once_and_comes_back() {
        let mut p = Physics::default();
        p.rest(pos2(500.0, 300.0));
        p.pick_up(pos2(540.0, 320.0), SIDE);
        for i in 1..=20 {
            p.step(DT, Some(pos2(540.0 + 30.0 * i as f32, 320.0)), AREA, SIDE);
        }
        assert_eq!(p.hits().len(), 1);
        assert!((p.place().x - (800.0 - SIDE)).abs() < 0.01);
        p.drop_it(SIDE);
        settle(&mut p, 60.0);
        assert!(p.place().x < 800.0 - SIDE - 20.0, "{:?}", p.place());
    }

    #[test]
    fn thrown_it_falls_bounces_ever_lower_and_lies_on_the_ground() {
        let mut p = throw(pos2(100.0, 250.0), vec2(900.0, -500.0), 0.25, 60.0);
        let hits = settle(&mut p, 60.0);
        assert!((p.place().y - (600.0 - SIDE)).abs() < 0.01);
        let floor: Vec<f32> = (hits.iter().filter(|h| h.normal.y < 0.0))
            .map(|h| h.strength)
            .collect();
        assert!((2..=6).contains(&floor.len()), "{hits:?}");
        assert!(floor.windows(2).all(|w| w[1] < w[0]), "{floor:?}");
        // At the edge, not somewhere in its body.
        assert!(
            hits.iter()
                .filter(|h| h.normal.y < 0.0)
                .all(|h| h.at.y == 600.0)
        );
    }

    #[test]
    fn hits_are_as_strong_as_the_throw() {
        let strongest = |speed: f32| {
            let mut p = throw(pos2(300.0, 480.0), vec2(speed, 0.0), 0.15, 60.0);
            let hits = settle(&mut p, 60.0);
            let wall = hits.iter().filter(|h| h.normal.x < 0.0);
            let strength = wall.map(|h| h.strength).fold(0.0, f32::max);
            (strength, p.landed())
        };
        let (soft, calm) = strongest(800.0);
        let (hard, dazed) = strongest(2500.0);
        assert!(soft > 0.1 && hard > soft + 0.3, "{soft} {hard}");
        assert_eq!((calm, dazed), (Some(false), Some(true)));
    }

    #[test]
    fn a_throw_ends_at_the_same_place_at_every_frame_rate() {
        let end = |fps: f32| {
            let mut p = throw(pos2(100.0, 300.0), vec2(1200.0, -900.0), 0.2, fps);
            let hits = settle(&mut p, fps);
            (p.place(), hits.len())
        };
        let (place, hits) = end(240.0);
        for fps in [30.0, 60.0, 144.0, 165.0] {
            let (pos, n) = end(fps);
            assert!((pos - place).length() < 25.0, "{fps}: {pos:?} {place:?}");
            assert_eq!(n, hits, "{fps}");
        }
    }

    #[test]
    fn letting_go_and_landing_are_no_visible_jump() {
        let mut p = throw(pos2(100.0, 100.0), vec2(1000.0, 0.0), 0.2, 60.0);
        // Where the middle of its body is drawn.
        let drawn = |p: &Physics| {
            let (pivot, slip) = p.pivot(SIDE);
            let from = Vec2::splat(SIDE / 2.0) - pivot;
            let (sin, cos) = p.tilt.sin_cos();
            let turned = vec2(from.x * cos - from.y * sin, from.x * sin + from.y * cos);
            p.place() + pivot + turned + slip
        };
        let mut last = drawn(&p);
        while p.moving() {
            p.step(1.0 / 120.0, None, AREA, SIDE);
            let at = drawn(&p);
            assert!((at - last).length() < FASTEST / 120.0 + 4.0);
            last = at;
        }
    }

    #[test]
    fn shaking_makes_it_dizzy() {
        let mut p = Physics::default();
        p.rest(pos2(300.0, 200.0));
        p.pick_up(p.place(), SIDE);
        for i in 0..90 {
            let x = if (i / 6) % 2 == 0 { 380.0 } else { 220.0 };
            p.step(DT, Some(pos2(x, 200.0)), AREA, SIDE);
        }
        p.drop_it(SIDE);
        settle(&mut p, 60.0);
        assert_eq!(p.landed(), Some(true));
    }

    #[test]
    fn with_reduced_motion_nothing_keeps_it_moving() {
        let mut p = Physics::default();
        p.rest(pos2(100.0, 100.0));
        p.poke(1.0);
        assert!(p.moving());
        p.carry(None, AREA, SIDE);
        assert!(!p.moving() && p.place() == pos2(100.0, 100.0));
        // Turned on while it flies.
        let mut p = throw(pos2(100.0, 250.0), vec2(900.0, -500.0), 0.25, 60.0);
        p.carry(None, AREA, SIDE);
        assert!(!p.moving());
        assert_eq!(p.landed(), Some(false));
        // In the hand it follows without a delay.
        p.pick_up(p.place() + vec2(5.0, 5.0), SIDE);
        p.carry(Some(pos2(405.0, 305.0)), AREA, SIDE);
        assert_eq!(p.place(), pos2(400.0, 300.0));
    }

    #[test]
    fn odd_numbers_do_no_harm() {
        let mut p = Physics::default();
        p.rest(pos2(10.0, 10.0));
        p.pick_up(pos2(20.0, 20.0), SIDE);
        // Smaller than the pet, and a frame that took minutes.
        let tiny = Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(40.0));
        for dt in [0.0, 300.0, -1.0, 0.016] {
            p.step(dt, Some(pos2(9000.0, -9000.0)), tiny, SIDE);
            assert!(p.place().x.is_finite() && p.place() == tiny.min);
        }
    }
}
