//! How fast pages scroll, for every list of the app alike. The wheel and the touchpad go further
//! per step, and a swipe rolls longer after the finger left. Under the finger a page keeps to it
//! exactly, as everywhere else.

use eframe::egui::{Context, Event, RawInput};

/// How long egui rolls on after a swipe at the normal pace, in seconds.
const ROLL: f32 = 0.5;

fn factor(percent: u32) -> f32 {
    percent.clamp(50, 400) as f32 / 100.0
}

/// Before egui reads the input of a frame. The wheel that zooms stays as it is.
pub fn wheel(raw: &mut RawInput, percent: u32) {
    let by = factor(percent);
    for event in &mut raw.events {
        if let Event::MouseWheel {
            delta, modifiers, ..
        } = event
            && !modifiers.command
        {
            *delta *= by;
        }
    }
}

/// How long lists roll on, for the style that is in use now.
pub fn apply(ctx: &Context, percent: u32) {
    let decay = ROLL * factor(percent);
    if ctx.global_style().spacing.scroll.kinetic.decay_time != decay {
        ctx.all_styles_mut(|s| s.spacing.scroll.kinetic.decay_time = decay);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};

    use super::*;

    fn turn(percent: u32, modifiers: Modifiers) -> f32 {
        let mut raw = RawInput {
            events: vec![Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0.0, -2.0),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers,
            }],
            ..Default::default()
        };
        wheel(&mut raw, percent);
        let Event::MouseWheel { delta, .. } = raw.events[0] else {
            unreachable!()
        };
        delta.y
    }

    #[test]
    fn the_wheel_goes_further_but_zooming_does_not() {
        assert_eq!(turn(150, Modifiers::NONE), -3.0);
        assert_eq!(turn(100, Modifiers::NONE), -2.0);
        assert_eq!(turn(150, Modifiers::COMMAND), -2.0);
        // A broken setting can't stop scrolling or make it fly off.
        assert_eq!(turn(0, Modifiers::NONE), -1.0);
        assert_eq!(turn(100_000, Modifiers::NONE), -8.0);
    }

    #[test]
    fn a_swipe_rolls_longer_at_a_higher_speed() {
        let ctx = Context::default();
        apply(&ctx, 200);
        assert_eq!(ctx.global_style().spacing.scroll.kinetic.decay_time, 1.0);
        apply(&ctx, 100);
        assert_eq!(ctx.global_style().spacing.scroll.kinetic.decay_time, ROLL);
    }
}
