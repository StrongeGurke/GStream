//! Something somebody sent off with a button, on its way through the Dynamic Island: the button's
//! symbol flies up in an arc, the island opens for it, it turns into a ring while the answer is
//! awaited, and the ring into a check or a warning. One thing from the click to the end, whose
//! pictures depend on nothing but the time.

use std::collections::VecDeque;

use eframe::egui::{
    Align2, Color32, Context, Id, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::motion;
use super::symbol;
use crate::theme::{self, alpha, regular};

const FLIGHT: f64 = 0.72;
/// The island opens a little before the symbol is there.
const OPEN: f64 = 0.5;
/// An answer that is there at once would make it flicker.
const WORK: f64 = 0.55;
const LONG: f64 = 1.6;
const SHOWN: f64 = 2.6;
const EXPLAIN: f64 = 5.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// 0 at the button, 1 in the island.
    Flying(f32),
    /// Seconds since it arrived.
    Working(f64),
    /// Whether it worked, and the seconds since then.
    Settled(bool, f64),
    Over,
}

#[derive(Clone, Debug)]
pub struct Errand {
    /// Finds it again when the answer comes.
    key: String,
    glyph: &'static str,
    doing: String,
    /// The middle of the symbol on its button. Without it nothing flies.
    from: Option<Pos2>,
    begun: f64,
    answer: Option<Result<String, String>>,
    /// When the answer was shown first.
    settled: Option<f64>,
}

impl Errand {
    fn landed(&self) -> f64 {
        self.begun + if self.from.is_some() { FLIGHT } else { 0.0 }
    }

    pub fn phase(&self, now: f64) -> Phase {
        let landed = self.landed();
        if now < landed {
            return Phase::Flying(((now - self.begun) / FLIGHT) as f32);
        }
        match (&self.answer, self.settled) {
            (Some(a), Some(at)) => {
                let time = if a.is_ok() { SHOWN } else { EXPLAIN };
                if now - at > time {
                    Phase::Over
                } else {
                    Phase::Settled(a.is_ok(), now - at)
                }
            }
            _ => Phase::Working(now - landed),
        }
    }

    pub fn text(&self) -> &str {
        match (&self.answer, self.settled) {
            (Some(Ok(t) | Err(t)), Some(_)) => t,
            _ => &self.doing,
        }
    }
}

#[derive(Default)]
pub struct Errands {
    all: VecDeque<Errand>,
    /// The last one that landed, so that the island feels it once.
    felt: Option<(String, f64)>,
}

impl Errands {
    /// `from` is the button. A second one with the same key is the same thing.
    pub fn send(&mut self, key: impl Into<String>, doing: String, from: Option<Rect>, now: f64) {
        let key = key.into();
        self.all.retain(|e| e.key != key);
        self.all.push_back(Errand {
            key,
            glyph: icon::PAPER_PLANE_TILT,
            doing,
            // Where pills have their symbol.
            from: from
                .filter(|_| !motion::still())
                .map(|r| pos2(r.left() + 28.0_f32.min(r.width() / 2.0), r.center().y)),
            begun: now,
            answer: None,
            settled: None,
        });
    }

    /// False if nobody sent it from here, or its button is long forgotten.
    pub fn answer(&mut self, key: &str, answer: Result<String, String>) -> bool {
        let Some(e) = self.all.iter_mut().find(|e| e.key == key) else {
            return false;
        };
        e.answer = Some(answer);
        true
    }

    /// Goes on to `now`. Returns answers nobody sees in the island while something else fills it;
    /// they become messages.
    pub fn step(&mut self, now: f64, busy: bool) -> Vec<Result<String, String>> {
        let mut out = Vec::new();
        if busy {
            self.all.retain_mut(|e| match e.answer.take() {
                Some(a) if e.settled.is_none() && now >= e.landed() => {
                    out.push(a);
                    false
                }
                a => {
                    e.answer = a;
                    true
                }
            });
            return out;
        }
        if let Some(e) = self.all.front_mut()
            && e.answer.is_some()
            && e.settled.is_none()
            && now >= e.landed() + WORK
        {
            e.settled = Some(now);
        }
        while self
            .all
            .front()
            .is_some_and(|e| e.phase(now) == Phase::Over)
        {
            self.all.pop_front();
        }
        out
    }

    /// The one whose turn it is, even if it is still on its way.
    pub fn first(&self) -> Option<&Errand> {
        self.all.front()
    }

    /// Seconds since a wait became long enough for company.
    pub fn long(&self, now: f64) -> Option<f32> {
        match self.all.front()?.phase(now) {
            Phase::Working(t) if t > LONG => Some((t - LONG) as f32),
            _ => None,
        }
    }

    /// What the island shows, once it should open for it.
    pub fn shown(&self, now: f64) -> Option<&Errand> {
        let e = self.all.front()?;
        let opens = e.from.map_or(e.begun, |_| e.begun + OPEN);
        (now >= opens).then_some(e)
    }

    /// Asks for the frames this needs, and only those.
    pub fn wake(&self, ctx: &Context, now: f64) {
        if self
            .all
            .iter()
            .any(|e| matches!(e.phase(now), Phase::Flying(_)))
        {
            return ctx.request_repaint();
        }
        let Some(e) = self.all.front() else { return };
        match e.phase(now) {
            Phase::Working(t) if motion::still() => {
                if e.answer.is_some() {
                    ctx.request_repaint_after_secs((WORK - t).max(0.02) as f32);
                }
            }
            Phase::Flying(_) | Phase::Working(_) => ctx.request_repaint(),
            Phase::Settled(ok, t) => {
                let left = if ok { SHOWN } else { EXPLAIN } - t;
                if t < 0.7 && !motion::still() {
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after_secs((left + 0.02) as f32);
                }
            }
            Phase::Over => ctx.request_repaint(),
        }
    }

    /// True once for everything that arrives.
    pub fn lands(&mut self, now: f64) -> bool {
        let landed = self
            .all
            .iter()
            .filter(|e| e.from.is_some() && now >= e.landed())
            .max_by(|a, b| a.landed().total_cmp(&b.landed()))
            .map(|e| (e.key.clone(), e.begun));
        if landed.is_none() || landed == self.felt {
            return false;
        }
        self.felt = landed;
        true
    }

    /// Everything in the air. `to` is where the island has its symbol.
    pub fn fly(&self, ctx: &Context, to: Pos2, now: f64) {
        for e in &self.all {
            if let (Phase::Flying(t), Some(from)) = (e.phase(now), e.from) {
                let layer = LayerId::new(Order::Tooltip, Id::unique("errand-flight"));
                flight(&ctx.layer_painter(layer), e.glyph, from, to, t);
            }
        }
    }
}

/// Where it is after the part `t` of the way: first it only lifts off, then it goes up in an arc
/// and slows down into the island.
fn path(from: Pos2, to: Pos2, t: f32) -> Pos2 {
    const LIFT: f32 = 0.16;
    let start = from - vec2(0.0, 9.0);
    if t < LIFT {
        return from + (start - from) * theme::ease_out(t / LIFT);
    }
    let k = (t - LIFT) / (1.0 - LIFT);
    // Slow, fast, slow.
    let k = k * k * (3.0 - 2.0 * k);
    // The bend leaves upwards and arrives from the side.
    let bend = pos2(
        start.x + (to.x - start.x) * 0.12,
        to.y + (start.y - to.y) * 0.22,
    );
    let (a, b) = (start + (bend - start) * k, bend + (to - bend) * k);
    a + (b - a) * k
}

/// Several circles that fade outwards, which is as close to a blur as shapes get.
fn glow(p: &Painter, at: Pos2, radius: f32, color: Color32, strength: f32) {
    for n in 1..=6 {
        let k = n as f32 / 6.0;
        p.circle_filled(at, radius * k, alpha(color, strength * 0.075));
    }
}

fn flight(p: &Painter, glyph: &str, from: Pos2, to: Pos2, t: f32) {
    let at = path(from, to, t);
    let high = (t * std::f32::consts::PI).sin();
    glow(p, at, 20.0 + 26.0 * high, theme::accent(), 0.4 + 0.6 * high);
    // Where it was a moment ago, ever fainter.
    for n in 1..=9 {
        let before = t - n as f32 * 0.022;
        if before > 0.16 {
            let k = 1.0 - n as f32 / 10.0;
            let dot = path(from, to, before);
            p.circle_filled(dot, 1.0 + 2.4 * k, alpha(theme::accent(), 0.32 * k * high));
        }
    }
    // It takes a piece of its button along, which turns into the island's own surface.
    let k = (t * 1.6).clamp(0.0, 1.0);
    let body = theme::accent().lerp_to_gamma(Color32::from_rgb(10, 10, 12), k);
    // Half way both would be the same grey, so the symbol changes sides instead of fading over.
    let ink = if k < 0.5 {
        alpha(theme::on_accent(), 1.0 - 0.5 * k)
    } else {
        alpha(theme::text(), 0.5 + 0.5 * k)
    };
    let size = 1.0 + 0.45 * high;
    p.circle_filled(at, 15.0 * size, body);
    let edge = Stroke::new(1.0, alpha(theme::accent(), 0.5 * high));
    p.circle_stroke(at, 15.0 * size, edge);
    // The symbol points to the upper right by itself.
    let ahead = path(from, to, (t + 0.02).min(1.0)) - path(from, to, (t - 0.02).max(0.0));
    let turn = if t < 0.16 || ahead.length() < 0.2 {
        0.0
    } else {
        ahead.angle() + std::f32::consts::FRAC_PI_4
    };
    // Upright again before it becomes a ring.
    let turn = turn * (1.0 - ((t - 0.8) / 0.2).clamp(0.0, 1.0));
    turned(p, at, glyph, 16.0 * size, turn, ink);
}

/// A symbol turned around its middle.
fn turned(p: &Painter, at: Pos2, glyph: &str, size: f32, angle: f32, color: Color32) {
    if angle.abs() < 0.01 {
        return symbol::paint(p, at, glyph, regular(size), color);
    }
    let g = p.layout_no_wrap(glyph.to_owned(), regular(size), color);
    let corner = at - g.size() / 2.0;
    let text = eframe::egui::epaint::TextShape::new(corner, g, color);
    p.add(Shape::Text(
        text.with_angle_and_anchor(angle, Align2::CENTER_CENTER),
    ));
}

/// The symbol inside of the island.
pub fn state(p: &Painter, at: Pos2, e: &Errand, now: f64) {
    const RADIUS: f32 = 11.0;
    let ring = |from: f32, sweep: f32, color: Color32| {
        let points = (0..=32)
            .map(|n| {
                let a = from + sweep * n as f32 / 32.0;
                at + RADIUS * vec2(a.cos(), a.sin())
            })
            .collect();
        p.add(Shape::line(points, Stroke::new(2.2, color)));
    };
    match e.phase(now) {
        // The one in the air is about to be here.
        Phase::Flying(_) | Phase::Over => {}
        Phase::Working(t) => {
            let t = t as f32;
            let k = if motion::still() {
                1.0
            } else {
                theme::ease_out(t / 0.3)
            };
            if !motion::still() {
                glow(p, at, 20.0, theme::accent(), 1.0 - t / 0.5);
            }
            symbol::paint(
                p,
                at,
                e.glyph,
                regular(16.0 - 5.0 * k),
                alpha(theme::text(), 1.0 - 0.25 * k),
            );
            p.circle_stroke(at, RADIUS, Stroke::new(2.2, alpha(theme::text(), 0.14 * k)));
            let turn = if motion::still() { -1.6 } else { t * 5.0 };
            ring(turn, 0.6 + 1.7 * k, alpha(theme::accent(), k));
        }
        Phase::Settled(ok, t) => {
            let t = if motion::still() { 9.0 } else { t as f32 };
            let color = if ok { theme::green() } else { theme::amber() };
            // The ring closes first.
            let close = theme::ease_out(t / 0.22);
            ring(-1.6, 2.3 + 4.0 * close, color);
            let fill = theme::ease_out((t - 0.12) / 0.22);
            p.circle_filled(at, RADIUS * fill, color);
            glow(p, at, 22.0 + 26.0 * close, color, (1.0 - t / 0.7).max(0.0));
            let ink = Color32::from_rgb(10, 10, 12);
            let drawn = theme::ease_out((t - 0.24) / 0.28);
            if ok {
                motion::tick(p, at, RADIUS, drawn, ink);
            } else if drawn > 0.0 {
                let (top, end) = (at - vec2(0.0, 5.0), at + vec2(0.0, 1.5));
                let line = Stroke::new(2.4, ink);
                p.line_segment([top, top + (end - top) * drawn], line);
                p.circle_filled(at + vec2(0.0, 5.0), 1.5 * drawn, ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button() -> Rect {
        Rect::from_min_size(pos2(500.0, 600.0), vec2(180.0, 42.0))
    }

    #[test]
    fn it_flies_works_and_settles_in_one_go() {
        let mut e = Errands::default();
        e.send("a", "Asking".into(), Some(button()), 10.0);
        assert!(e.shown(10.1).is_none());
        assert!(matches!(e.all[0].phase(10.3), Phase::Flying(t) if t > 0.3 && t < 0.6));
        // The answer is there before the symbol is. It still arrives first.
        assert!(e.answer("a", Ok("Done".into())));
        assert!(e.step(10.4, false).is_empty());
        assert!(matches!(e.all[0].phase(10.4), Phase::Flying(_)));
        assert!(!e.lands(10.6));
        assert_eq!(e.shown(10.6).unwrap().text(), "Asking");
        assert!(e.lands(10.75) && !e.lands(10.8));
        e.step(10.9, false);
        assert!(matches!(e.all[0].phase(10.9), Phase::Working(_)));
        e.step(11.3, false);
        assert!(matches!(e.all[0].phase(11.4), Phase::Settled(true, _)));
        assert_eq!(e.shown(11.4).unwrap().text(), "Done");
        e.step(14.0, false);
        assert!(e.shown(14.0).is_none() && e.all.is_empty());
    }

    #[test]
    fn failures_stay_longer_and_everything_waits_for_its_turn() {
        let mut e = Errands::default();
        e.send("a", "A".into(), None, 0.0);
        e.send("b", "B".into(), None, 0.0);
        e.answer("b", Ok("b".into()));
        e.answer("a", Err("no".into()));
        e.step(1.0, false);
        assert_eq!(e.shown(1.0).unwrap().text(), "no");
        e.step(5.0, false);
        assert_eq!(e.shown(5.0).unwrap().text(), "no");
        e.step(6.6, false);
        e.step(6.7, false);
        assert_eq!(e.shown(6.7).unwrap().text(), "b");
        // The same thing sent again replaces the one before.
        e.send("b", "again".into(), None, 7.0);
        assert_eq!(e.all.len(), 1);
        assert!(!e.answer("x", Ok(String::new())));
    }

    #[test]
    fn while_the_island_is_busy_answers_become_messages() {
        let mut e = Errands::default();
        e.send("a", "A".into(), Some(button()), 0.0);
        e.answer("a", Ok("done".into()));
        assert!(e.step(0.3, true).is_empty());
        assert_eq!(e.step(0.8, true), [Ok("done".to_owned())]);
        assert!(e.all.is_empty());
    }

    #[test]
    fn the_way_is_a_smooth_arc_from_the_button_to_the_island() {
        let (from, to) = (pos2(528.0, 621.0), pos2(690.0, 40.0));
        assert!((path(from, to, 0.0) - from).length() < 0.01);
        assert!((path(from, to, 1.0) - to).length() < 0.01);
        let mut last = from;
        let mut farthest = 0.0_f32;
        for n in 1..=120 {
            let at = path(from, to, n as f32 / 120.0);
            assert!((at - last).length() < 16.0, "{n}");
            assert!(at.y <= last.y + 0.01);
            let along = (to - from).normalized();
            farthest = farthest.max(((at - from) - along * (at - from).dot(along)).length());
            last = at;
        }
        assert!(farthest > 40.0, "{farthest}");
    }
}
