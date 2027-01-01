//! Poring keeps people company while something loads: it wobbles, hops to and fro and blows
//! bubbles, and pops with a splash once the content is there. Shows up only after a moment, for
//! waits that are worth it. Its pictures are read once, outside of the UI thread.

use std::sync::{Arc, Mutex};

use eframe::egui::{
    Color32, Context, Event, Id, LayerId, Order, Painter, Pos2, Rect, TextureHandle,
    TextureOptions, Vec2, vec2,
};

use super::motion;
use super::sprite::{self, Place};
use crate::pet::pack::{self, Atlas, Origin, Pack};
use crate::theme::{self, alpha};

/// How long it has to be there before it pops.
const SEEN: f32 = 0.35;
/// Its own colour, for bubbles and drops.
const JELLY: Color32 = Color32::from_rgb(255, 146, 164);
/// It moves in steps like this, which suits its few pictures and costs little.
const STEP: f32 = 1.0 / 25.0;
/// Hops to one side, and how far each of them goes in pixels of its pictures.
const HOPS: usize = 3;
const FAR: f32 = 15.0;
/// Wobbling before it sets off, and one hop, in seconds.
const WAIT: f32 = 1.56;
const HOP: f32 = 0.64;

struct Look {
    pack: Pack,
    atlas: Atlas,
    texture: Option<TextureHandle>,
}

type Shared = Arc<Mutex<Option<Look>>>;

fn id() -> Id {
    Id::unique("poring-loader")
}

/// Reads the pictures the first time. They are small, so they stay until `release`.
fn look(ctx: &Context) -> Shared {
    if let Some(known) = ctx.data(|d| d.get_temp::<Shared>(id())) {
        return known;
    }
    let shared = Shared::default();
    ctx.data_mut(|d| d.insert_temp(id(), shared.clone()));
    let (to, ctx) = (shared.clone(), ctx.clone());
    let read = move || {
        let pack = pack::built_in(Origin::Poring)?;
        let pet = pack.manifest.pets.first()?.id.clone();
        let atlas = pack::atlas(&pack, &pet).ok()?;
        *to.lock().ok()? = Some(Look {
            pack,
            atlas,
            texture: None,
        });
        ctx.request_repaint();
        Some(())
    };
    if std::thread::Builder::new().spawn(read).is_err() {
        log::warn!("no thread for the loading animation");
    }
    shared
}

/// Gives the texture back while the window is hidden.
pub fn release(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Shared>(id()));
}

/// Where it is and what it does at `t`: animation, frame, way from the middle in pixels of its
/// pictures, whether it looks to the left, and how flat it is.
fn scene(t: f32) -> (&'static str, f32, f32, bool, f32) {
    let way = HOPS as f32 * HOP;
    let whole = 2.0 * (WAIT + way);
    let round = (t / whole).floor();
    let t = t - round * whole;
    let half = whole / 2.0;
    let (t, back) = if t < half {
        (t, false)
    } else {
        (t - half, true)
    };
    let side = HOPS as f32 * FAR / 2.0;
    let (from, to) = if back { (side, -side) } else { (-side, side) };
    if t < WAIT {
        return ("jelly", t, from, back, 0.0);
    }
    let t = t - WAIT;
    let n = (t / HOP).floor().min(HOPS as f32 - 1.0);
    let k = t / HOP - n;
    // It leaves the ground after getting ready and is down again before the next one.
    let fly = ((k - 0.2) / 0.6).clamp(0.0, 1.0);
    let x = from + (to - from) * (n + fly) / HOPS as f32;
    let flat = if k > 0.8 {
        ((k - 0.8) * 5.0 * std::f32::consts::PI).sin() * 0.1
    } else {
        0.0
    };
    ("hop", t, x, back, flat)
}

fn draw(p: &Painter, feet: Pos2, scale: f32, t: f32, opacity: f32) -> bool {
    let ctx = p.ctx().clone();
    let shared = look(&ctx);
    let Ok(mut guard) = shared.lock() else {
        return false;
    };
    let Some(l) = guard.as_mut() else {
        return false;
    };
    let texture = l.texture.get_or_insert_with(|| {
        let image = l.atlas.take_image();
        ctx.load_texture("poring-loader", image, TextureOptions::NEAREST)
    });
    let m = &l.pack.manifest;
    let (name, at, x, left, flat) = scene(t);
    let Some(n) = m.animations.iter().position(|a| a.id == name) else {
        return false;
    };
    let a = &m.animations[n];
    let frame = if name == "hop" {
        // One round of its pictures per hop, however long that takes.
        ((at / HOP).fract() * a.cells.len() as f32) as usize % a.cells.len()
    } else {
        a.at(f64::from(at), true).0
    };
    let place = Place {
        // It is drawn looking to the right.
        mirrored: left,
        squash: flat,
        opacity,
        ..Place::standing(feet + vec2(x * scale, 0.0), scale)
    };
    let shade = vec2(16.0, 3.0) * scale;
    sprite::ground(p, place.feet, shade, 0.8 * opacity);
    sprite::paint(p, texture, &l.atlas, m, (n, frame), place);
    bubbles(p, place.feet - vec2(0.0, 26.0 * scale), scale, t, opacity);
    true
}

/// Three that rise one after the other, each on its own way.
fn bubbles(p: &Painter, from: Pos2, scale: f32, t: f32, opacity: f32) {
    for n in 0..3 {
        let age = (t * 0.42 + n as f32 / 3.0).fract();
        // Not in every round.
        let round = (t * 0.42 + n as f32 / 3.0) as u32;
        if (round + n).is_multiple_of(3) {
            continue;
        }
        let sway = (age * 7.0 + n as f32 * 2.0).sin() * 3.0;
        let at = from + vec2((n as f32 - 1.0) * 9.0 + sway, -age * 26.0) * scale;
        let color = alpha(JELLY, (1.0 - age) * 0.7 * opacity);
        ring(p, at, 1.0 + age * 1.6, scale, color);
    }
}

/// A bubble made of pixels.
fn ring(p: &Painter, at: Pos2, radius: f32, scale: f32, color: Color32) {
    let dot = |x: f32, y: f32| {
        let c = at + vec2(x, y).round() * scale;
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(scale)), 0.0, color);
    };
    if radius < 1.5 {
        return dot(0.0, 0.0);
    }
    for (x, y) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
        dot(x * radius, y * radius);
    }
}

/// What was on the screen at the last frame, for the splash.
#[derive(Clone, Copy)]
struct Seen {
    feet: Pos2,
    scale: f32,
    frame: u64,
    /// When the content took its place.
    gone: Option<f64>,
}

fn seen() -> Id {
    Id::unique("poring-seen")
}

/// Drops the splash that is still to come: the wait ended without what it was for.
pub fn forget(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove::<Seen>(seen());
    });
}

/// Poring with its feet at `feet`, `since` seconds after the wait became worth showing.
pub fn wait(p: &Painter, feet: Pos2, percent: u32, since: f32) {
    if !pack::HAS_PORING {
        return;
    }
    let ctx = p.ctx();
    let scale = sprite::scale(ctx, percent);
    if motion::still() {
        draw(p, feet, scale, 0.0, 1.0);
        return;
    }
    let come = theme::ease_out(since / 0.25);
    // Only what was on the screen long enough to be seen says goodbye. The wait may be older
    // than that: in a small window there is no room for it.
    if draw(p, feet, scale, since, come) && on_screen(ctx) >= SEEN {
        let now = Seen {
            feet: feet + vec2(scene(since).2 * scale, 0.0),
            scale,
            frame: ctx.cumulative_frame_nr(),
            gone: None,
        };
        ctx.data_mut(|d| d.insert_temp(seen(), now));
    }
    ctx.request_repaint_after_secs(STEP);
}

/// Seconds for which it has been drawn without a break.
fn on_screen(ctx: &Context) -> f32 {
    let id = Id::unique("poring-first");
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let first = ctx
        .data(|d| d.get_temp::<(f64, u64)>(id))
        .filter(|(_, last)| frame <= last + 1)
        .map_or(now, |(first, _)| first);
    ctx.data_mut(|d| d.insert_temp(id, (first, frame)));
    (now - first) as f32
}

/// A small one that only wobbles where it stands, for the island.
pub fn beside(p: &Painter, feet: Pos2, since: f32) {
    if !pack::HAS_PORING {
        return;
    }
    let ctx = p.ctx();
    let scale = sprite::scale(ctx, 40);
    let t = if motion::still() { 0.0 } else { since };
    // Up to the first hop, over and over.
    let feet = feet - vec2(scene(0.0).2 * scale, 0.0);
    draw(p, feet, scale, t % WAIT, theme::ease_out(since / 0.3));
}

/// Call once per frame after everything else. Where Poring was until now, it makes room with a
/// little splash.
pub fn farewell(ctx: &Context) {
    const TIME: f64 = 0.45;
    let frame = ctx.cumulative_frame_nr();
    // What disappears right after a click or a key was left, not loaded.
    let touched = Id::unique("poring-touched");
    let input = ctx.input(|i| {
        i.pointer.any_pressed()
            || i.pointer.any_released()
            || i.events
                .iter()
                .any(|e| matches!(e, Event::Key { pressed: true, .. }))
    });
    if input {
        ctx.data_mut(|d| d.insert_temp(touched, frame));
    }
    let Some(mut s) = ctx.data(|d| d.get_temp::<Seen>(seen())) else {
        return;
    };
    if s.gone.is_none() {
        if frame <= s.frame {
            return;
        }
        // Too long ago: nobody would know what this belongs to.
        let left = ctx
            .data(|d| d.get_temp::<u64>(touched))
            .is_some_and(|at| frame <= at + 1);
        if frame > s.frame + 1 || left || motion::still() {
            ctx.data_mut(|d| d.remove::<Seen>(seen()));
            return;
        }
    }
    let now = ctx.input(|i| i.time);
    let begun = *s.gone.get_or_insert(now);
    let k = ((now - begun) / TIME) as f32;
    if k >= 1.0 {
        ctx.data_mut(|d| d.remove::<Seen>(seen()));
        return;
    }
    ctx.data_mut(|d| d.insert_temp(seen(), s));
    let p = ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("poring-splash")));
    splash(&p, s.feet - vec2(0.0, 12.0 * s.scale), s.scale, k);
    ctx.request_repaint();
}

/// Drops that fly apart and fall.
fn splash(p: &Painter, from: Pos2, scale: f32, k: f32) {
    let out = theme::ease_out(k);
    for n in 0..11 {
        let a = std::f32::consts::PI * (1.0 + (n as f32 + 0.5) / 11.0);
        let far = if n % 2 == 0 { 24.0 } else { 16.0 };
        let to = vec2(a.cos() * far, a.sin() * far * 0.8) * out + vec2(0.0, 22.0 * k * k);
        let size = if n % 3 == 0 { 3.0 } else { 2.0 } * (1.0 - 0.5 * k);
        let at = from + to * scale;
        let color = alpha(JELLY, 1.0 - k);
        p.rect_filled(
            Rect::from_center_size(at, Vec2::splat(size * scale)),
            0.0,
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_to_and_fro_without_a_jump() {
        let mut last = scene(0.0).2;
        let (mut low, mut high) = (0.0_f32, 0.0_f32);
        for n in 1..2000 {
            let (_, _, x, _, flat) = scene(n as f32 * 0.01);
            assert!((x - last).abs() < 1.0, "{n}: {last} {x}");
            assert!(flat.abs() <= 0.1);
            (low, high, last) = (low.min(x), high.max(x), x);
        }
        assert!(high > 20.0 && low < -20.0);
    }

    fn run(ctx: &Context, n: usize, add: impl Fn(&Painter)) -> std::time::Duration {
        let input = eframe::egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(n as f64 / 60.0),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            add(ui.painter());
            farewell(ui.ctx());
        });
        out.textures_delta.clear();
        out.viewport_output[&eframe::egui::ViewportId::ROOT].repaint_delay
    }

    #[test]
    fn it_never_asks_for_every_frame_and_leaves_nothing_running() {
        let ctx = Context::default();
        theme::install(&ctx);
        let feet = Pos2::new(200.0, 200.0);
        let mut busy = 0;
        for n in 0..200 {
            let delay = run(&ctx, n, |p| wait(p, feet, 100, n as f32 / 60.0));
            busy += usize::from(n > 100 && delay.is_zero());
            if n < 100 {
                // The pictures are read beside this.
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert_eq!(busy, 0);
        assert!(ctx.data(|d| d.get_temp::<Seen>(seen())).is_some());
        // The content is there: a splash, then silence.
        assert!(run(&ctx, 200, |_| {}).is_zero());
        let mut delay = std::time::Duration::ZERO;
        for n in 201..260 {
            delay = run(&ctx, n, |_| {});
        }
        assert!(delay > std::time::Duration::from_secs(1));
        assert!(ctx.data(|d| d.get_temp::<Seen>(seen())).is_none());
    }

    /// Frames of a page that waits from `from` to `until`, with the spinner all pages use.
    fn waiting(ctx: &Context, frames: std::ops::Range<usize>, place: &str, click: bool) -> bool {
        for n in frames {
            let mut input = eframe::egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                time: Some(n as f64 / 60.0),
                ..Default::default()
            };
            if click {
                input.events.push(eframe::egui::Event::PointerButton {
                    pos: Pos2::new(5.0, 5.0),
                    button: eframe::egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                if !place.is_empty() {
                    ui.push_id(place, crate::ui::widgets::spinner);
                }
                farewell(ui.ctx());
            });
            out.textures_delta.clear();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        ctx.data(|d| d.get_temp::<Seen>(seen())).is_some()
    }

    #[test]
    fn only_a_wait_that_was_seen_pops() {
        let ctx = Context::default();
        theme::install(&ctx);
        // The pictures are read beside this.
        look(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(300));
        // A short wait never shows it.
        assert!(!waiting(&ctx, 0..20, "movies", false));
        assert!(!waiting(&ctx, 20..25, "", false));
        // A long one does, and it pops when the content is there.
        assert!(waiting(&ctx, 25..100, "movies", false));
        assert!(waiting(&ctx, 100..103, "", false));
        assert!(!waiting(&ctx, 103..160, "", false));
        // The next wait begins anew: nothing of the last one is left.
        assert!(!waiting(&ctx, 160..180, "music", false));
        // Another place right after a long wait doesn't take over its time.
        assert!(waiting(&ctx, 180..260, "music", false));
        assert!(!waiting(&ctx, 260..280, "shows", false));
    }

    #[test]
    fn a_wait_that_was_left_does_not_pop() {
        let ctx = Context::default();
        theme::install(&ctx);
        look(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(waiting(&ctx, 0..80, "movies", false));
        // Somebody clicks elsewhere, and the next frame shows that place.
        assert!(waiting(&ctx, 80..81, "movies", true));
        assert!(!waiting(&ctx, 81..82, "", false));
    }
}
