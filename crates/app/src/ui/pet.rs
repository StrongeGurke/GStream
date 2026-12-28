//! The companion on screen: the drawn cat, its menu and its settings page.

use eframe::egui::{
    self, Color32, Context, CursorIcon, Id, Key, Modifiers, Order, Painter, Pos2, Rect, RichText,
    Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui::epaint::CubicBezierShape;
use egui_phosphor::regular as icon;

use super::settings::{row, select, switch};
use super::widgets::{self as w, pill};
use crate::ai::{AiConfig, Kind, PRESETS};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::i18n::{tr, tr_with};
use crate::pet::{Accessory, Brain, Coat, Eyes, Mood, PetConfig, World};
use crate::playback::Playback;
use crate::task::Load;
use crate::theme::{self, Theme, alpha, regular, semibold};

// --- Drawing ---

/// The colors of one cat.
#[derive(Clone, Copy)]
struct Look {
    fur: Color32,
    /// Chest, muzzle and paws.
    light: Color32,
    /// Spots on top of the fur.
    patch: Option<Color32>,
    ear: Color32,
    nose: Color32,
    eyes: Color32,
    rim: Color32,
    /// Blush and sparkles.
    cute: bool,
    accessory: Accessory,
    band: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn eye_color(e: Eyes) -> Color32 {
    match e {
        Eyes::Theme | Eyes::Green => rgb(130, 214, 120),
        Eyes::Amber => rgb(255, 188, 66),
        Eyes::Blue => rgb(112, 186, 255),
        Eyes::Pink => rgb(255, 130, 190),
        Eyes::Lilac => rgb(184, 150, 255),
    }
}

fn look(cfg: &PetConfig, theme: Theme) -> Look {
    let nekora = theme == Theme::Nekora;
    let pink = rgb(255, 150, 200);
    let (fur, light, patch) = match cfg.coat {
        Coat::Theme if nekora => (
            rgb(255, 244, 250),
            rgb(255, 255, 255),
            Some(rgb(150, 110, 185)),
        ),
        Coat::Theme | Coat::Tuxedo => (rgb(34, 33, 38), rgb(246, 244, 240), None),
        Coat::Snow => (rgb(236, 236, 240), rgb(255, 255, 255), None),
        Coat::Ginger => (
            rgb(228, 138, 62),
            rgb(255, 232, 204),
            Some(rgb(190, 100, 40)),
        ),
        Coat::Gray => (rgb(132, 136, 150), rgb(226, 228, 236), None),
        Coat::Midnight => (rgb(48, 40, 74), rgb(196, 182, 240), None),
    };
    let accessory = match cfg.accessory {
        Accessory::Theme if nekora => Accessory::Bow,
        Accessory::Theme => Accessory::None,
        other => other,
    };
    Look {
        fur,
        light,
        patch,
        ear: if nekora { pink } else { rgb(214, 140, 150) },
        nose: rgb(240, 138, 160),
        eyes: if nekora && cfg.eyes == Eyes::Theme {
            eye_color(Eyes::Lilac)
        } else {
            eye_color(cfg.eyes)
        },
        // Black fur needs an edge on a black page.
        rim: if nekora {
            rgb(196, 150, 210)
        } else {
            rgb(120, 120, 130)
        },
        cute: nekora,
        accessory,
        band: if nekora { pink } else { rgb(222, 68, 82) },
    }
}

/// One moment of the cat.
#[derive(Clone, Copy, Debug)]
struct Pose {
    mood: Mood,
    /// Seconds in this mood.
    t: f32,
    /// How far through it.
    k: f32,
    /// Where the eyes go, -1 to 1.
    gaze: Vec2,
    moving: bool,
}

/// Draws into `rect`, which is a square. Coordinates below are on a 100 × 100 grid.
fn cat(p: &Painter, rect: Rect, look: Look, pose: Pose) {
    let s = rect.width() / 100.0;
    let walking = matches!(pose.mood, Mood::Walk(..)) && pose.moving;
    let dancing = pose.mood == Mood::Dance && pose.moving;
    let asleep = pose.mood == Mood::Sleep;
    let bob = if walking {
        (pose.t * 14.0).sin().abs() * -2.5
    } else if dancing {
        (pose.t * 8.0).sin().abs() * -4.0
    } else {
        0.0
    };
    let lean = if dancing {
        (pose.t * 4.0).sin() * 3.0
    } else {
        0.0
    };
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    // The head moves more than the feet.
    let up = |x: f32, y: f32| at(x + lean, y + bob);
    let rim = Stroke::new((1.4 * s).max(1.0), look.rim);
    let oval = |c: Pos2, rx: f32, ry: f32, fill: Color32, line: Stroke| {
        p.add(egui::epaint::EllipseShape {
            center: c,
            radius: vec2(rx, ry) * s,
            fill,
            stroke: line,
            angle: 0.0,
        });
    };
    let shape = |points: &[Pos2], fill: Color32, line: Stroke| {
        p.add(Shape::convex_polygon(points.to_vec(), fill, line));
    };
    let stroke = |points: [Pos2; 4], color: Color32, width: f32| {
        p.add(CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::new(width * s, color),
        ));
    };

    // Tail, behind everything.
    let swish = match pose.mood {
        Mood::Tail if pose.moving => (pose.k * std::f32::consts::TAU).sin() * 9.0,
        Mood::Happy | Mood::Dance if pose.moving => (pose.t * 9.0).sin() * 8.0,
        _ => 0.0,
    };
    let tail = if asleep {
        [
            at(74.0, 84.0),
            at(96.0, 92.0),
            at(70.0, 100.0),
            at(40.0, 92.0),
        ]
    } else {
        [
            at(68.0, 86.0),
            at(94.0, 92.0),
            at(96.0 + swish, 66.0),
            at(82.0 + swish * 1.4, 52.0),
        ]
    };
    stroke(tail, look.rim, 11.0);
    stroke(tail, look.fur, 8.4);

    // Body.
    let body_y = if asleep { 78.0 } else { 73.0 };
    let tall = if asleep { 17.0 } else { 22.0 };
    oval(
        at(50.0 + lean * 0.4, body_y + bob * 0.5),
        27.0,
        tall,
        look.fur,
        rim,
    );
    if let Some(c) = look.patch {
        oval(at(66.0, body_y - 6.0), 8.0, 9.0, c, Stroke::NONE);
    }
    oval(
        at(50.0 + lean * 0.5, body_y + 6.0 + bob * 0.5),
        13.0,
        tall - 8.0,
        look.light,
        Stroke::NONE,
    );
    // Paws.
    for (side, phase) in [(38.0, 0.0), (62.0, std::f32::consts::PI)] {
        let step = if walking {
            (pose.t * 14.0 + phase).sin().max(0.0) * -4.0
        } else {
            0.0
        };
        oval(at(side, 93.0 + step), 9.0, 5.0, look.light, rim);
    }
    if pose.mood == Mood::Eat {
        // A small fish.
        shape(
            &[at(18.0, 90.0), at(30.0, 85.0), at(30.0, 96.0)],
            rgb(130, 190, 235),
            Stroke::NONE,
        );
        oval(at(14.0, 90.5), 8.0, 4.5, rgb(130, 190, 235), Stroke::NONE);
    }

    // Ears.
    let drop = if asleep { 4.0 } else { 0.0 };
    let head_y = if asleep { 50.0 } else { 42.0 };
    for dir in [-1.0, 1.0] {
        let e = |x: f32, y: f32| up(50.0 + dir * x, head_y + y);
        let mut outer = vec![e(25.0, -6.0), e(27.0, -32.0 + drop), e(6.0, -20.0)];
        let mut inner = vec![e(21.5, -11.0), e(23.5, -26.0 + drop), e(11.0, -18.0)];
        if dir < 0.0 {
            outer.reverse();
            inner.reverse();
        }
        let ear_fur = match look.patch {
            Some(c) if dir > 0.0 => c,
            _ => look.fur,
        };
        shape(&outer, ear_fur, rim);
        shape(&inner, look.ear, Stroke::NONE);
    }

    // Head.
    oval(up(50.0, head_y), 29.0, 25.0, look.fur, rim);
    if let Some(c) = look.patch {
        oval(up(62.0, head_y - 11.0), 12.0, 10.0, c, Stroke::NONE);
    }
    // Blaze and muzzle.
    shape(
        &[
            up(50.0, head_y - 14.0),
            up(55.0, head_y + 6.0),
            up(45.0, head_y + 6.0),
        ],
        look.light,
        Stroke::NONE,
    );
    oval(
        up(50.0, head_y + 12.0),
        15.0,
        10.0,
        look.light,
        Stroke::NONE,
    );

    // Eyes.
    let closed = matches!(
        pose.mood,
        Mood::Sleep | Mood::Happy | Mood::Blink | Mood::Eat
    );
    let dark = rgb(24, 20, 30);
    let lid = if look.fur.intensity() > 0.5 {
        dark
    } else {
        rgb(225, 225, 232)
    };
    for dir in [-1.0, 1.0] {
        let c = up(50.0 + dir * 13.0, head_y - 1.0);
        if closed {
            let happy = matches!(pose.mood, Mood::Happy | Mood::Eat);
            let bend = if happy { -5.0 } else { 3.5 };
            stroke(
                [
                    c + vec2(-6.0, 0.0) * s,
                    c + vec2(-2.0, bend) * s,
                    c + vec2(2.0, bend) * s,
                    c + vec2(6.0, 0.0) * s,
                ],
                lid,
                2.0,
            );
        } else {
            oval(c, 6.6, 7.4, look.eyes, Stroke::new(s, look.rim));
            let pupil = c + pose.gaze * 1.8 * s;
            oval(
                pupil,
                if look.cute { 4.0 } else { 2.6 },
                5.4,
                dark,
                Stroke::NONE,
            );
            oval(
                pupil + vec2(1.4, -2.2) * s,
                1.7,
                1.7,
                Color32::WHITE,
                Stroke::NONE,
            );
            if look.cute {
                oval(
                    pupil + vec2(-1.5, 2.2) * s,
                    0.9,
                    0.9,
                    Color32::WHITE,
                    Stroke::NONE,
                );
            }
        }
    }
    if look.cute {
        for dir in [-1.0, 1.0] {
            let c = up(50.0 + dir * 20.0, head_y + 9.0);
            oval(c, 5.0, 2.8, alpha(rgb(255, 120, 170), 0.55), Stroke::NONE);
        }
    }

    // Nose, mouth and whiskers.
    shape(
        &[
            up(47.0, head_y + 7.0),
            up(53.0, head_y + 7.0),
            up(50.0, head_y + 10.5),
        ],
        look.nose,
        Stroke::NONE,
    );
    let mouth = rgb(70, 55, 70);
    for dir in [-1.0, 1.0] {
        stroke(
            [
                up(50.0, head_y + 10.5),
                up(50.0, head_y + 14.5),
                up(50.0 + dir * 3.0, head_y + 15.5),
                up(50.0 + dir * 6.0, head_y + 13.0),
            ],
            mouth,
            1.1,
        );
        for (from, to) in [(9.0, 6.0), (13.0, 14.0)] {
            p.line_segment(
                [
                    up(50.0 + dir * 17.0, head_y + from),
                    up(50.0 + dir * 35.0, head_y + to),
                ],
                Stroke::new(s.max(0.7), alpha(look.rim, 0.9)),
            );
        }
    }

    // What it wears.
    let gold = rgb(255, 208, 92);
    match look.accessory {
        Accessory::Collar => {
            stroke(
                [
                    up(30.0, head_y + 20.0),
                    up(40.0, head_y + 29.0),
                    up(60.0, head_y + 29.0),
                    up(70.0, head_y + 20.0),
                ],
                look.band,
                5.0,
            );
            oval(
                up(50.0, head_y + 29.0),
                4.5,
                4.5,
                gold,
                Stroke::new(s, dark),
            );
        }
        Accessory::Bow => {
            let c = |x: f32, y: f32| up(50.0 + x, head_y + 26.0 + y);
            shape(
                &[c(0.0, 0.0), c(-13.0, -7.0), c(-13.0, 7.0)],
                look.band,
                rim,
            );
            shape(&[c(0.0, 0.0), c(13.0, 7.0), c(13.0, -7.0)], look.band, rim);
            oval(c(0.0, 0.0), 3.6, 3.6, look.band, rim);
            if look.cute {
                // A heart charm.
                for dir in [-1.0, 1.0] {
                    oval(c(dir * 1.9, 7.0), 2.4, 2.4, gold, Stroke::NONE);
                }
                shape(
                    &[c(-4.2, 7.8), c(4.2, 7.8), c(0.0, 13.0)],
                    gold,
                    Stroke::NONE,
                );
            }
        }
        Accessory::Glasses => {
            let frame = Stroke::new((1.8 * s).max(1.0), gold);
            for dir in [-1.0, 1.0] {
                p.circle_stroke(up(50.0 + dir * 13.0, head_y - 1.0), 9.5 * s, frame);
            }
            p.line_segment([up(46.5, head_y - 1.0), up(53.5, head_y - 1.0)], frame);
        }
        Accessory::Crown => {
            let c = |x: f32, y: f32| up(50.0 + x, head_y - 26.0 + y);
            for x in [-9.0, 0.0, 9.0] {
                shape(
                    &[c(x - 5.0, 0.0), c(x, -11.0), c(x + 5.0, 0.0)],
                    gold,
                    Stroke::NONE,
                );
            }
            shape(
                &[c(-14.0, -1.0), c(14.0, -1.0), c(13.0, 5.0), c(-13.0, 5.0)],
                gold,
                Stroke::NONE,
            );
        }
        Accessory::None | Accessory::Theme => {}
    }

    // What it says without words.
    let accent = if look.cute {
        rgb(255, 130, 190)
    } else {
        theme::red()
    };
    if pose.mood == Mood::Happy {
        for (i, x) in [18.0, 80.0, 50.0].into_iter().enumerate() {
            let rise = if pose.moving {
                (pose.k * 1.4 - i as f32 * 0.2).clamp(0.0, 1.0)
            } else {
                0.4
            };
            let c = at(x, 22.0 - rise * 20.0);
            let color = alpha(accent, 1.0 - rise * 0.7);
            let h = |dx: f32, dy: f32| c + vec2(dx, dy) * s;
            oval(h(-2.2, 0.0), 2.8, 2.8, color, Stroke::NONE);
            oval(h(2.2, 0.0), 2.8, 2.8, color, Stroke::NONE);
            shape(
                &[h(-4.9, 0.9), h(4.9, 0.9), h(0.0, 6.6)],
                color,
                Stroke::NONE,
            );
        }
    }
    if asleep {
        for (i, size) in [11.0, 14.0, 17.0].into_iter().enumerate() {
            let n = i as f32;
            p.text(
                at(76.0 + n * 8.0, 24.0 - n * 9.0),
                egui::Align2::CENTER_CENTER,
                "z",
                semibold(size * s),
                theme::muted(),
            );
        }
    }
}

/// A cat that only sits there, for the settings.
fn portrait(ui: &mut Ui, cfg: &PetConfig, side: f32) {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let pose = Pose {
        mood: Mood::Rest,
        t: 0.0,
        k: 0.0,
        gaze: Vec2::ZERO,
        moving: false,
    };
    cat(ui.painter(), rect, look(cfg, theme::current()), pose);
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, tr("How your pet looks")));
}

// --- On screen ---

/// What the menu knows about the page that is open.
pub struct Scene<'a> {
    /// Where the pet may be.
    pub area: Rect,
    /// A hint that fits the page.
    pub tip: &'a str,
    pub page: &'a str,
}

#[derive(Default)]
pub struct Companion {
    brain: Brain,
    open: bool,
    /// Where a drag or a walk has it right now.
    x: Option<(f32, f32)>,
    question: String,
    answer: Load<String>,
    said: Option<Result<String, String>>,
}

impl Companion {
    /// Ctrl+P opens the menu, Escape closes it. Call before the page looks at the keys. `shown`
    /// is false where the pet isn't drawn: then it takes no keys and its menu closes.
    pub fn keys(&mut self, ctx: &Context, cfg: &PetConfig, shown: bool) {
        if !cfg.enabled || !shown {
            self.open = false;
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P)) {
            self.open = !self.open;
        }
        if self.open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.open = false;
        }
    }

    pub fn show(&mut self, ctx: &Context, cx: &mut Cx, pb: &mut Playback, scene: &Scene) {
        let cfg = cx.cfg.pet.clone();
        if !cfg.enabled {
            return;
        }
        if let Some(answer) = self.answer.take() {
            self.said = Some(answer.map_err(|e| crate::i18n::error(&e)));
        }
        let now = ctx.input(|i| i.time);
        let still = cx.cfg.reduce_motion || !cfg.animate;
        let side = 86.0 * cfg.size as f32 / 100.0;
        let free = (scene.area.size() - Vec2::splat(side)).max(Vec2::ZERO);
        let world = World {
            music: pb.is_audio() && !pb.state.paused,
            moving: !still && ctx.input(|i| i.viewport().focused) != Some(false),
        };
        // Where it has walked to, forgotten after a restart or a drag.
        let at = self
            .x
            .filter(|(home, _)| *home == cfg.x)
            .map_or(cfg.x, |(_, x)| x);
        let wait = self.brain.tick(now, at, world, &cfg);
        let x = match self.brain.mood {
            Mood::Walk(from, to) => {
                let x = egui::lerp(from..=to, theme::ease_out(self.brain.progress(now)));
                self.x = Some((cfg.x, x));
                x
            }
            _ => at,
        };
        let pos = scene.area.min + vec2(free.x * x, free.y * cfg.y);
        let area = egui::Area::new(Id::unique("pet"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
                let gaze = ctx
                    .input(|i| i.pointer.hover_pos())
                    .filter(|_| !still)
                    .map_or(Vec2::ZERO, |m| {
                        let d = (m - rect.center()) / 120.0;
                        vec2(d.x.clamp(-1.0, 1.0), d.y.clamp(-1.0, 1.0))
                    });
                let pose = Pose {
                    mood: self.brain.mood,
                    t: (now - self.brain.since) as f32,
                    k: self.brain.progress(now),
                    gaze,
                    moving: !still,
                };
                cat(ui.painter(), rect, look(&cfg, theme::current()), pose);
                if cx.updates.available().is_some() {
                    let c = rect.right_top() + vec2(-10.0, 12.0);
                    ui.painter().circle_filled(c, 7.0, theme::amber());
                }
                w::focus_ring(ui.painter(), &r, rect, side / 2.0);
                let label = tr_with("{name}, your pet. Opens its menu.", &[("name", &cfg.name)]);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                r.on_hover_cursor(CursorIcon::PointingHand)
            });
        let r = area.inner;
        if r.dragged() && free.x > 0.0 && free.y > 0.0 {
            let d = r.drag_delta();
            cx.cfg.pet.x = (x + d.x / free.x).clamp(0.0, 1.0);
            cx.cfg.pet.y = (cfg.y + d.y / free.y).clamp(0.0, 1.0);
            // Being carried ends a walk.
            self.x = None;
            self.brain.touch(Mood::Rest, now);
        }
        if r.clicked() {
            self.open = !self.open;
            self.brain.touch(Mood::Happy, now);
            ctx.request_repaint();
        }
        if self.open {
            self.menu(ctx, cx, pb, scene, r.rect);
        }
        if ctx.input(|i| i.viewport().visible()) != Some(false) {
            match wait {
                Some(s) if s <= 0.0 => ctx.request_repaint_after_secs(1.0 / 30.0),
                Some(s) => ctx.request_repaint_after_secs(s as f32),
                None => {}
            }
        }
    }

    fn menu(&mut self, ctx: &Context, cx: &mut Cx, pb: &mut Playback, scene: &Scene, pet: Rect) {
        let width = 312.0_f32.min(scene.area.width() - 20.0);
        let left = pet.left() < scene.area.center().x;
        let x = if left {
            pet.left()
        } else {
            pet.right() - width - 32.0
        };
        let below = pet.center().y < scene.area.center().y;
        let (y, pivot) = if below {
            (pet.bottom() + 6.0, egui::Align2::LEFT_TOP)
        } else {
            (pet.top() - 6.0, egui::Align2::LEFT_BOTTOM)
        };
        let now = ctx.input(|i| i.time);
        let height = (scene.area.height() - pet.height() - 40.0).clamp(160.0, 520.0);
        let shown = egui::Area::new(Id::unique("pet-menu"))
            .order(Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos2(x, y))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        egui::ScrollArea::vertical()
                            .max_height(height)
                            .min_scrolled_height(height)
                            .show(ui, |ui| self.content(ui, cx, pb, scene, now));
                    });
            });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !shown.response.rect.contains(p) && !pet.contains(p))
        });
        if outside && !egui::Popup::is_any_open(ctx) {
            self.open = false;
        }
    }

    fn content(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, scene: &Scene, now: f64) {
        let name = cx.cfg.pet.name.clone();
        ui.label(RichText::new(&name).font(semibold(18.0)));
        let time = chrono::Local::now().format("%H:%M").to_string();
        let server = cx.cfg.account().map(|a| a.server_name.clone());
        let mut status = time;
        if let Some(s) = server.filter(|s| !s.is_empty()) {
            status = format!("{status}  ·  {s}");
        }
        w::wrapped(ui, &status, regular(12.5), theme::muted());
        if let Some(c) = &pb.current {
            let what = tr_with("Playing: {title}", &[("title", &c.item.name)]);
            w::wrapped_plain(ui, &what, regular(12.5), theme::muted());
        }
        if let Some(v) = cx.updates.available().map(|r| r.version.clone()) {
            let text = tr_with("GStream {version} is available", &[("version", &v)]);
            w::wrapped(ui, &text, semibold(13.0), theme::amber());
        }
        if cx.cfg.pet.tips {
            ui.add_space(2.0);
            w::wrapped(ui, scene.tip, regular(13.0), theme::text());
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if pill(ui, icon::HEART, tr("Stroke"), true).clicked() {
                self.brain.touch(Mood::Happy, now);
            }
            if pill(ui, icon::FISH, tr("Treat"), false).clicked() {
                self.brain.touch(Mood::Eat, now);
            }
            if pb.current.is_some() {
                let (glyph, label) = if pb.state.paused {
                    (icon::PLAY, tr("Play"))
                } else {
                    (icon::PAUSE, tr("Pause"))
                };
                if pill(ui, glyph, label, false).clicked() {
                    pb.set_paused(!pb.state.paused);
                }
            }
        });
        ui.separator();
        let mut go = None;
        for (glyph, label, route) in [
            (icon::HOUSE, tr("Home"), Route::Home),
            (icon::MAGNIFYING_GLASS, tr("Search"), Route::Search),
            (icon::HEART_STRAIGHT, tr("Favorites"), Route::Favorites),
            (icon::ARROW_CIRCLE_UP, tr("Updates"), Route::Updates),
            (icon::CAT, tr("Customize"), Route::Companion),
        ] {
            if w::entry(ui, glyph, label) {
                go = Some(Action::Go(route));
            }
        }
        if w::entry(ui, icon::BUG, tr("Report a problem")) {
            go = Some(Action::Dialog(Dialog::ReportProblem));
        }
        if w::entry(ui, icon::EYE_SLASH, tr("Send away")) {
            cx.cfg.pet.enabled = false;
            self.open = false;
        }
        if let Some(a) = go {
            cx.act(a);
            self.open = false;
        }
        if cx.cfg.ai.enabled {
            ui.separator();
            self.assistant(ui, cx, pb, scene);
        }
    }

    fn assistant(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &Playback, scene: &Scene) {
        let cfg = cx.cfg.ai.clone();
        let to = tr_with("Goes to: {who}", &[("who", &cfg.destination())]);
        w::wrapped_plain(ui, &to, regular(12.0), theme::muted());
        let context = cfg.share_context.then(|| context(scene.page, pb));
        if let Some(c) = &context {
            let sent = tr_with("Sent along: {what}", &[("what", c)]);
            w::wrapped_plain(ui, &sent, regular(12.0), theme::muted());
        }
        let width = ui.available_width();
        let r = w::input(
            ui,
            "pet-question",
            &mut self.question,
            tr("Ask something"),
            false,
            width,
        );
        let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let busy = self.answer.is_pending();
        let ask = pill(
            ui,
            icon::PAPER_PLANE_TILT,
            if busy { tr("Thinking…") } else { tr("Ask") },
            false,
        )
        .clicked();
        if (ask || entered) && !busy && !self.question.trim().is_empty() {
            let question: String = self.question.trim().chars().take(2000).collect();
            let mut system = format!(
                "You are {}, a small cat companion in GStream, a Jellyfin media player for Windows. \
                 Answer briefly and in the language of the question. You can't control the app.",
                cx.cfg.pet.name
            );
            if let Some(c) = context {
                system = format!("{system}\nRight now: {c}");
            }
            self.said = None;
            self.answer = cx.rt.fetch(crate::ai::ask(cfg, system, question));
        }
        match &self.said {
            // Only ever shown, never followed.
            Some(Ok(text)) => w::wrapped_plain(ui, text, regular(13.0), theme::text()),
            Some(Err(e)) => w::wrapped_plain(ui, e, regular(13.0), theme::amber()),
            None => {}
        }
    }
}

fn context(page: &str, pb: &Playback) -> String {
    let mut out = format!("open page “{page}”");
    if let Some(c) = &pb.current {
        out = format!("{out}, playing “{}”", c.item.name);
    }
    out
}

// --- Settings ---

#[derive(Default)]
pub struct Page {
    /// Typed but not stored yet.
    key: String,
    /// The address it was typed for.
    key_for: String,
}

impl Page {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pet = &mut cx.cfg.pet;
        switch(
            ui,
            tr("Pet"),
            tr("A small cat on the screen. Click it or press Ctrl+P for shortcuts and status."),
            &mut pet.enabled,
        );
        if pet.enabled {
            ui.vertical_centered(|ui| portrait(ui, pet, 150.0));
            row(ui, tr("Name"), "", |ui| {
                w::input(ui, "pet-name", &mut pet.name, tr("Name"), false, 180.0);
            });
            pet.name = pet.name.chars().take(24).collect();
            select(
                ui,
                tr("Coat"),
                "",
                &mut pet.coat,
                &[
                    (tr("Theme's cat"), Coat::Theme),
                    (tr("Black and white"), Coat::Tuxedo),
                    (tr("White"), Coat::Snow),
                    (tr("Ginger"), Coat::Ginger),
                    (tr("Gray"), Coat::Gray),
                    (tr("Midnight"), Coat::Midnight),
                ],
            );
            select(
                ui,
                tr("Eyes"),
                "",
                &mut pet.eyes,
                &[
                    (tr("Theme's choice"), Eyes::Theme),
                    (tr("Green"), Eyes::Green),
                    (tr("Amber"), Eyes::Amber),
                    (tr("Blue"), Eyes::Blue),
                    (tr("Pink"), Eyes::Pink),
                    (tr("Lilac"), Eyes::Lilac),
                ],
            );
            select(
                ui,
                tr("Accessory"),
                "",
                &mut pet.accessory,
                &[
                    (tr("Theme's choice"), Accessory::Theme),
                    (tr("Nothing"), Accessory::None),
                    (tr("Collar"), Accessory::Collar),
                    (tr("Bow"), Accessory::Bow),
                    (tr("Glasses"), Accessory::Glasses),
                    (tr("Crown"), Accessory::Crown),
                ],
            );
            select(
                ui,
                tr("Size"),
                "",
                &mut pet.size,
                &[
                    (tr("Small"), 70),
                    (tr("Normal"), 100),
                    (tr("Large"), 130),
                    (tr("Huge"), 170),
                ],
            );
            row(ui, tr("Position"), tr("Drag the pet to move it."), |ui| {
                if pill(ui, icon::ARROW_COUNTER_CLOCKWISE, tr("Reset"), false).clicked() {
                    let d = PetConfig::default();
                    (pet.x, pet.y) = (d.x, d.y);
                }
            });
            switch(
                ui,
                tr("Animations"),
                tr("Also off while “Reduce motion” is on."),
                &mut pet.animate,
            );
            switch(ui, tr("Walks around"), "", &mut pet.wander);
            switch(ui, tr("Takes naps"), "", &mut pet.naps);
            switch(ui, tr("Dances to music"), "", &mut pet.react);
            switch(ui, tr("Gives tips"), "", &mut pet.tips);
            switch(ui, tr("Stays during videos"), "", &mut pet.during_video);
        }
        self.assistant(ui, &mut cx.cfg.ai);
    }

    fn assistant(&mut self, ui: &mut Ui, ai: &mut AiConfig) {
        ui.add_space(10.0);
        ui.label(RichText::new(tr("Assistant (optional)")).font(semibold(16.0)));
        switch(
            ui,
            tr("Let the pet answer questions"),
            tr(
                "Off by default. When on, what you type goes to the model you choose below, and only then.",
            ),
            &mut ai.enabled,
        );
        if !ai.enabled {
            return;
        }
        select(
            ui,
            tr("Connect with"),
            "",
            &mut ai.kind,
            &[
                (tr("A server (local or online)"), Kind::Server),
                (tr("A program on this PC"), Kind::Program),
            ],
        );
        let field = |ui: &mut Ui, id: &str, title: &str, hint: &str, value: &mut String| {
            row(ui, title, hint, |ui| {
                w::input(ui, id, value, title, false, 260.0);
            });
        };
        match ai.kind {
            Kind::Server => {
                row(
                    ui,
                    tr("Start from"),
                    tr("Local servers that speak the OpenAI protocol."),
                    |ui| {
                        for (name, url) in PRESETS.iter().rev() {
                            if w::chip(ui, name, ai.url == *url).clicked() {
                                ai.url = (*url).into();
                            }
                        }
                    },
                );
                field(
                    ui,
                    "ai-url",
                    tr("Address"),
                    tr("Ends before /chat/completions. Online services need https://."),
                    &mut ai.url,
                );
                field(ui, "ai-model", tr("Model"), "", &mut ai.model);
                if self.key_for != ai.url {
                    self.key.clear();
                    self.key_for.clone_from(&ai.url);
                }
                let stored = ai.has_key();
                let hint = if stored {
                    tr("Stored in the Windows Credential Manager for this address.")
                } else {
                    tr("Only if the service needs one. Stored in the Windows Credential Manager.")
                };
                row(ui, tr("API key"), hint, |ui| {
                    if stored && pill(ui, icon::TRASH, tr("Remove"), false).clicked() {
                        ai.set_key("");
                    }
                    if !self.key.is_empty() && pill(ui, icon::CHECK, tr("Save"), true).clicked() {
                        ai.set_key(self.key.trim());
                        self.key.clear();
                    }
                    w::input(ui, "ai-key", &mut self.key, tr("API key"), true, 180.0);
                });
            }
            Kind::Program => {
                field(
                    ui,
                    "ai-program",
                    tr("Program"),
                    tr(
                        "Full path to an .exe. It gets the question as input and prints the answer.",
                    ),
                    &mut ai.program,
                );
                row(
                    ui,
                    tr("Arguments"),
                    tr("One per line. They are passed as they are, without a shell."),
                    |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut ai.arguments)
                                .desired_width(260.0)
                                .desired_rows(3),
                        );
                    },
                );
            }
        }
        switch(
            ui,
            tr("Say what is open"),
            tr("Sends the name of the page and of what is playing along with a question."),
            &mut ai.share_context,
        );
        if let Some(problem) = ai.problem() {
            w::wrapped(ui, problem, regular(13.0), theme::amber());
        } else {
            let to = tr_with("Goes to: {who}", &[("who", &ai.destination())]);
            w::wrapped_plain(ui, &to, regular(13.0), theme::muted());
        }
    }
}
