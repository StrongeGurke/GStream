//! Android's back gesture while the finger is still on the screen: how far the open page has
//! followed it, and what letting go would do. The key that closes things is Esc, as ever; this is
//! only what is seen. Where Android has no progress (before 14) nothing here ever starts.

use eframe::egui::{Context, Id};

use super::motion;
use crate::theme::Spring;

/// What the back gesture would do now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Target {
    /// Nothing of the app's is open: the system takes the gesture, and shows the way home.
    #[default]
    Leaves,
    /// A dialog, a sheet, the player: closes without the page moving.
    Closes,
    /// The open page gives way to the one it came from.
    Page,
}

// Only Android has the gesture.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Started(f32),
    Moved(f32),
    Cancelled,
    /// Let go far enough: the Esc that comes with it does the rest.
    Invoked,
}

/// How far the page has gone, and towards which side.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Swipe {
    /// 0 in place, 1 gone.
    pub progress: f32,
    /// From the left edge, so the page goes to the right.
    pub from_left: bool,
}

#[derive(Clone, Copy)]
struct State {
    spring: Spring,
    from_left: bool,
    held: bool,
    committed: bool,
}

fn key() -> Id {
    Id::unique("back-swipe")
}

fn target_key() -> Id {
    Id::unique("back-target")
}

pub fn set_target(ctx: &Context, target: Target) {
    ctx.data_mut(|d| d.insert_temp(target_key(), target));
}

pub fn target(ctx: &Context) -> Target {
    ctx.data(|d| d.get_temp(target_key())).unwrap_or_default()
}

/// What Android says about the gesture. `from_left` is only meant at the start.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn apply(ctx: &Context, phase: Phase, from_left: bool) {
    let old = ctx.data(|d| d.get_temp::<State>(key()));
    let state = match (phase, old) {
        (Phase::Started(p), _) => Some(State {
            spring: Spring::at(p),
            from_left,
            held: true,
            committed: false,
        }),
        (Phase::Moved(p), Some(s)) if s.held => Some(State {
            spring: Spring::at(p),
            ..s
        }),
        (Phase::Cancelled, Some(s)) => Some(State { held: false, ..s }),
        (Phase::Invoked, Some(s)) => Some(State {
            held: false,
            committed: true,
            ..s
        }),
        (_, s) => s,
    };
    if let Some(s) = state {
        ctx.data_mut(|d| d.insert_temp(key(), s));
    }
}

/// Where the page is, once per frame. Let go too early, it springs back.
pub fn swipe(ctx: &Context) -> Option<Swipe> {
    let mut s = ctx.data(|d| d.get_temp::<State>(key()))?;
    if target(ctx) != Target::Page || motion::still() || s.committed {
        return None;
    }
    if !s.held {
        if !s.spring.step(0.0, ctx.input(|i| i.stable_dt)) {
            ctx.data_mut(|d| d.remove::<State>(key()));
            return None;
        }
        ctx.data_mut(|d| d.insert_temp(key(), s));
        ctx.request_repaint();
    }
    Some(Swipe {
        progress: s.spring.pos.clamp(0.0, 1.0),
        from_left: s.from_left,
    })
}

/// The gesture that went through, once: where the page was when the finger left.
pub fn committed(ctx: &Context) -> Option<Swipe> {
    let s = ctx.data(|d| d.get_temp::<State>(key()))?;
    if !s.committed {
        return None;
    }
    ctx.data_mut(|d| d.remove::<State>(key()));
    (!motion::still()).then_some(Swipe {
        progress: s.spring.pos.clamp(0.0, 1.0),
        from_left: s.from_left,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Context {
        let ctx = Context::default();
        set_target(&ctx, Target::Page);
        ctx
    }

    #[test]
    fn the_page_follows_and_springs_back_when_let_go_early() {
        let ctx = page();
        apply(&ctx, Phase::Started(0.0), true);
        apply(&ctx, Phase::Moved(0.4), false);
        let s = swipe(&ctx).unwrap();
        assert_eq!((s.progress, s.from_left), (0.4, true));
        apply(&ctx, Phase::Cancelled, false);
        let mut frames = 0;
        while let Some(s) = swipe(&ctx) {
            assert!(s.progress <= 0.4);
            frames += 1;
            assert!(frames < 600, "never came to rest");
        }
        assert!(committed(&ctx).is_none());
    }

    #[test]
    fn a_gesture_that_went_through_is_told_once() {
        let ctx = page();
        apply(&ctx, Phase::Started(0.0), false);
        apply(&ctx, Phase::Moved(0.7), false);
        apply(&ctx, Phase::Invoked, false);
        assert!(swipe(&ctx).is_none());
        assert_eq!(committed(&ctx).unwrap().progress, 0.7);
        assert!(committed(&ctx).is_none());
    }

    #[test]
    fn the_page_stays_when_back_only_closes_something() {
        let ctx = page();
        set_target(&ctx, Target::Closes);
        apply(&ctx, Phase::Started(0.5), true);
        assert!(swipe(&ctx).is_none());
    }

    #[test]
    fn moving_without_a_start_does_nothing() {
        let ctx = page();
        apply(&ctx, Phase::Moved(0.5), true);
        assert!(swipe(&ctx).is_none());
    }
}
