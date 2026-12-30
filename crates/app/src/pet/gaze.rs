//! Which way the pet looks. The pictures only know the front and the sides, so following the
//! pointer everywhere would be nothing but flipping. It glances over when the pointer stays next
//! to it for a moment, and back to the front some time after.

use super::pack::Side;

/// How close the pointer has to come and how far it has to go again, in widths of the body.
const NEAR: (f32, f32) = (2.6, 3.4);
/// How far beside the middle it counts as a side, and until where it still does.
const BESIDE: (f32, f32) = (0.95, 0.55);
/// Seconds until it cares, until it loses interest, and between two turns.
const NOTICE: f64 = 0.45;
const FORGET: f64 = 1.1;
const PAUSE: f64 = 1.8;

#[derive(Debug, Default)]
pub struct Gaze {
    side: Side,
    turned: Option<f64>,
    /// What it would rather look at, and since when.
    wish: Option<(Side, f64)>,
    near: bool,
}

impl Gaze {
    /// `pointer` is seen from the middle of the body, in widths of it. Returns the side, and in how
    /// many seconds it will turn if the pointer stays: nobody else asks for that frame.
    pub fn look(&mut self, pointer: Option<(f32, f32)>, now: f64) -> (Side, Option<f64>) {
        let distance = pointer.map_or(f32::MAX, |(x, y)| x.hypot(y));
        self.near = distance < if self.near { NEAR.1 } else { NEAR.0 };
        let x = pointer.map_or(0.0, |p| p.0);
        let beyond = |side: Side| {
            if self.side == side {
                BESIDE.1
            } else {
                BESIDE.0
            }
        };
        let wish = if self.near && x < -beyond(Side::Left) {
            Side::Left
        } else if self.near && x > beyond(Side::Right) {
            Side::Right
        } else {
            Side::Front
        };
        if wish == self.side {
            self.wish = None;
            return (self.side, None);
        }
        let since = match self.wish {
            Some((w, since)) if w == wish => since,
            _ => now,
        };
        self.wish = Some((wish, since));
        let patience = if wish == Side::Front { FORGET } else { NOTICE };
        let due = (since + patience).max(self.turned.map_or(0.0, |t| t + PAUSE));
        if now >= due {
            (self.side, self.turned, self.wish) = (wish, Some(now), None);
            return (wish, None);
        }
        (self.side, Some(due - now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turns while the pointer goes along `path` at 60 frames per second.
    fn turns(path: impl Iterator<Item = Option<(f32, f32)>>) -> Vec<(f64, Side)> {
        let (mut g, mut out) = (Gaze::default(), Vec::new());
        let mut last = Side::Front;
        for (i, p) in path.enumerate() {
            let now = i as f64 / 60.0;
            let side = g.look(p, now).0;
            if side != last {
                out.push((now, side));
                last = side;
            }
        }
        out
    }

    #[test]
    fn glances_at_what_stays_close_and_ignores_the_rest() {
        assert_eq!(turns((0..600).map(|_| Some((9.0, 0.0)))), vec![]);
        assert_eq!(turns((0..600).map(|_| Some((0.3, -1.0)))), vec![]);
        let close = turns((0..600).map(|_| Some((-1.6, 0.2))));
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].1, Side::Left);
        // Only passing by.
        let past = (0..600).map(|i| Some((i as f32 * 0.12 - 4.0, 0.0)));
        assert_eq!(turns(past), vec![]);
    }

    #[test]
    fn small_and_hectic_movements_never_make_it_flip() {
        let wobble = (0..1200).map(|i| Some((0.8 + 0.2 * (i as f32 * 0.9).sin(), 0.0)));
        assert!(turns(wobble).len() <= 1);
        let hectic = turns((0..1200).map(|i| Some((2.0 * (i as f32 * 0.4).sin(), 0.0))));
        assert_eq!(hectic, vec![]);
        // To and fro in the worst rhythm there are still pauses.
        let slow = turns((0..3600).map(|i| Some((2.0 * (i as f32 * 0.02).sin(), 0.0))));
        assert!(
            slow.windows(2).all(|w| w[1].0 - w[0].0 >= PAUSE - 0.02),
            "{slow:?}"
        );
    }

    #[test]
    fn a_pointer_that_stands_still_is_noticed_without_further_events() {
        let mut g = Gaze::default();
        let (side, wait) = g.look(Some((1.5, 0.0)), 10.0);
        assert_eq!(side, Side::Front);
        let later = 10.0 + wait.unwrap();
        assert_eq!(g.look(Some((1.5, 0.0)), later), (Side::Right, None));
        // It leaves the window.
        let wait = g.look(None, later + 0.1).1.unwrap();
        assert!(wait >= FORGET - 0.01);
        assert_eq!(g.look(None, later + 0.1 + wait).0, Side::Front);
    }
}
