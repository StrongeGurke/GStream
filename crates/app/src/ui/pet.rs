//! The companion on screen: how it is carried, stroked and spoken to, and its menu. `sprite` draws
//! it, `studio` has its settings.

use eframe::egui::{
    self, Context, CursorIcon, Id, Key, Modifiers, Order, Painter, Pos2, Rect, RichText, Role,
    Sense, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::impact::Impacts;
use super::sprite::{self, Place, Shelf};
use super::widgets::{self as w, pill};
use super::{cute, motion, symbol};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::i18n::{tr, tr_with};
use crate::pet::gaze::Gaze;
use crate::pet::pack::{self, Manifest, Pack, Side};
use crate::pet::physics::Physics;
use crate::pet::{Brain, Choice, Mood, PetConfig, World};
use crate::playback::Playback;
use crate::task::{Load, Rt};
use crate::theme::{self, alpha, regular, semibold};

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
    /// Which pet the brain belongs to.
    who: Choice,
    clock: Clock,
    open: bool,
    /// Where a walk has it right now.
    x: Option<(f32, f32)>,
    /// The side it looked to at the last frame.
    looked: Side,
    physics: Physics,
    gaze: Gaze,
    impacts: Impacts,
    stroke: Stroking,
    /// Something happened that it reacts to.
    news: Option<Mood>,
    question: String,
    answer: Load<String>,
    said: Option<Result<String, String>>,
}

/// Time that runs as fast as the animations should, and only while they can be seen.
#[derive(Default)]
pub struct Clock {
    real: f64,
    pub now: f64,
    percent: f64,
    /// Real seconds until the frame that was asked for last.
    due: Option<f64>,
}

impl Clock {
    /// `awake` is whether the window is in front: behind another one time stands still, however
    /// many frames something else causes there.
    pub fn tick(&mut self, real: f64, percent: u32, awake: bool) -> f64 {
        if !awake {
            (self.real, self.due) = (real, Some(0.0));
            return self.now;
        }
        let mut passed = (real - self.real).max(0.0);
        // Minimized or on another page there are no frames. It goes on where it was then.
        if let Some(due) = self.due
            && passed > due + 0.25
        {
            passed = due;
        }
        self.percent = f64::from(percent) / 100.0;
        self.now += passed * self.percent;
        self.real = real;
        self.now
    }

    /// Asks for the frame that is needed in `wait` of its seconds, see `Brain::tick`.
    pub fn ask(&mut self, ctx: &Context, wait: Option<f64>) {
        self.due = wait.map(|w| w / self.percent.max(0.01));
        match self.due {
            Some(0.0) => ctx.request_repaint(),
            Some(s) => ctx.request_repaint_after_secs(s.max(0.001) as f32),
            None => {}
        }
    }
}

/// The window is on the screen and the one somebody works with. Says nothing about the pointer.
pub fn in_front(ctx: &Context) -> bool {
    ctx.input(|i| {
        let v = i.viewport();
        v.focused != Some(false) && v.minimized != Some(true) && v.visible() != Some(false)
    })
}

/// Notices the pointer going to and fro over the pet.
#[derive(Default)]
struct Stroking {
    last: f32,
    direction: f32,
    turns: u8,
    since: f64,
}

impl Stroking {
    /// True once it has been stroked.
    fn feel(&mut self, x: f32, now: f64) -> bool {
        let moved = x - self.last;
        if now - self.since > 1.6 {
            (self.turns, self.since, self.direction) = (0, now, 0.0);
            self.last = x;
            return false;
        }
        if moved.abs() < 4.0 {
            return false;
        }
        self.last = x;
        if self.direction * moved < 0.0 {
            self.turns += 1;
        }
        self.direction = moved.signum();
        if self.turns >= 4 {
            (self.turns, self.since) = (0, 0.0);
            return true;
        }
        false
    }
}

impl Companion {
    /// Whether its menu is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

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

    /// Something in the app is worth a reaction, for as long as nobody plays with it.
    pub fn react(&mut self, mood: Mood) {
        self.news = Some(mood);
    }

    pub fn show(&mut self, ctx: &Context, cx: &mut Cx, pb: &mut Playback, scene: &Scene) {
        let cfg = cx.cfg.pet.clone();
        if !cfg.enabled {
            return;
        }
        if let Some(answer) = self.answer.take() {
            self.said = Some(answer.map_err(|e| crate::i18n::error(&e)));
        }
        let packs = cx.pets.packs(cx.rt);
        let Some((pack, pet)) = cfg.find(&packs, theme::current()) else {
            return;
        };
        let m = pack.manifest.clone();
        let who = Choice::new(&m.id, &pet);
        if self.who.pack != who.pack {
            self.brain = Brain::default();
        }
        self.who = who;

        // Three different things: whether it may move at all (`still`), whether somebody can see it
        // (`awake`), and the pointer, which only decides where it looks.
        let awake = in_front(ctx);
        let now = self.clock.tick(ctx.input(|i| i.time), cfg.speed, awake);
        let still = cx.cfg.reduce_motion || !cfg.animate;
        let scale = sprite::scale(ctx, cfg.size);
        let [left, top, right, bottom] = m.body;
        let side = (right - left).max(bottom - top) * scale;
        let free = (scene.area.size() - Vec2::splat(side)).max(Vec2::ZERO);
        // Where it has walked to, forgotten after a restart or a drag.
        let at = self
            .x
            .filter(|(home, _)| *home == cfg.x)
            .map_or(cfg.x, |(_, x)| x);
        let home = |x: f32| scene.area.min + vec2(free.x * x, free.y * cfg.y);
        let middle = home(at) + Vec2::splat(side / 2.0);
        let (look, turns) = if still || !cfg.follow {
            self.gaze = Gaze::default();
            (Side::Front, None)
        } else {
            let pointer = ctx.input(|i| i.pointer.hover_pos());
            let from = pointer.map(|p| (p - middle) / side);
            self.gaze.look(from.map(|v| (v.x, v.y)), now)
        };
        let world = World {
            music: pb.is_audio() && !pb.state.paused,
            moving: !still,
            room: free.x / scale,
            look,
            company: if at < 0.5 { Side::Right } else { Side::Left },
        };
        if let Some(mood) = self.news.take()
            && matches!(self.brain.mood, Mood::Rest | Mood::Idle | Mood::Sleep)
        {
            self.brain.touch(mood, now, &m, world);
        }
        let before = self.brain.frame(now, &m, !still).0;
        let mut wait = self.brain.tick(now, at, world, &m, &cfg);
        if self.brain.mood == Mood::Rest {
            let after = self.brain.frame(now, &m, !still).0;
            if self.looked != look && before != after && !still {
                self.physics.nod();
            }
            if let Some(turns) = turns {
                wait = Some(wait.map_or(turns, |w| w.min(turns)));
            }
        }
        self.looked = look;
        if let Some(x) = self.brain.place(now) {
            self.x = Some((cfg.x, x));
        }
        let x = self
            .x
            .filter(|(home, _)| *home == cfg.x)
            .map_or(cfg.x, |(_, x)| x);
        self.physics.stand(home(x));
        let pos = if still { home(x) } else { self.physics.place() };
        let area = egui::Area::new(Id::unique("pet"))
            .order(Order::Foreground)
            .constrain(false)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
                // Frames reach out of the body, for example a tail.
                let p = ui.painter().with_clip_rect(ctx.content_rect());
                let feet = rect.center_bottom();
                let (pivot, slip) = self.physics.pivot(side);
                let place = Place {
                    tilt: self.physics.tilt,
                    pivot: rect.min + pivot + slip,
                    squash: self.physics.squash,
                    ..Place::standing(feet + slip, scale)
                };
                let stands = self.brain.mood != Mood::Held;
                let id = r.id.with("shadow");
                let shadow = ctx.animate_bool_with_time(id, stands, motion::secs(0.16));
                if cfg.shadow && shadow > 0.0 {
                    let r = vec2((right - left) * 0.42, 3.5) * scale * (0.6 + 0.4 * shadow);
                    sprite::ground(&p, feet, r, shadow);
                }
                if cfg.friend && self.brain.mood == Mood::Play && !still {
                    let t = self.brain.time(now);
                    let stage = Stage {
                        feet,
                        scale,
                        side: world.company,
                        gap: (right - left) * 0.95,
                    };
                    if visit(&p, cx.pets, cx.rt, &packs, &m, stage, t) {
                        wait = Some(wait.map_or(0.08, |w| w.min(0.08)));
                    }
                }
                let (clip, frame) = self.brain.frame(now, &m, !still);
                let place = Place {
                    mirrored: clip.mirrored,
                    low: !still && self.brain.breath(now).0,
                    ..place
                };
                #[cfg(debug_assertions)]
                crate::drive::pet("screen", clip.animation, frame, feet);
                sprite::draw(
                    &p,
                    cx.pets,
                    cx.rt,
                    (pack, &pet),
                    (clip.animation, frame),
                    place,
                );
                if cfg.effects {
                    let t = if still {
                        0.6
                    } else {
                        self.brain.time(now) as f32
                    };
                    effects(&p, self.brain.mood, t, feet, side);
                }
                if self.impacts.draw(&p, ctx.input(|i| i.time), scale) {
                    ctx.request_repaint();
                }
                if cx.updates.available().is_some() {
                    let c = rect.right_top() + vec2(-6.0, 6.0);
                    ui.painter().circle_filled(c, 6.0, theme::amber());
                }
                w::focus_ring(ui.painter(), &r, rect, side / 4.0);
                let label = tr_with("{name}, your pet. Opens its menu.", &[("name", &cfg.name)]);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                r.on_hover_cursor(if self.physics.held() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::PointingHand
                })
            });
        let r = area.inner;
        let stage = Playground {
            area: scene.area,
            side,
            still,
            now,
            m: &m,
            world,
        };
        self.play_with(ctx, cx, &r, &stage);
        if self.open {
            self.menu(ctx, cx, pb, scene, r.rect, &stage);
        }
        if ctx.input(|i| i.viewport().visible()) != Some(false) {
            if self.physics.moving() {
                ctx.request_repaint();
            }
            if awake {
                self.clock.ask(ctx, wait);
            }
        }
    }

    /// Carrying, throwing, stroking and poking.
    fn play_with(&mut self, ctx: &Context, cx: &mut Cx, r: &egui::Response, on: &Playground) {
        let (area, side, now) = (on.area, on.side, on.now);
        let free = (area.size() - Vec2::splat(side)).max(Vec2::ZERO);
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let dt = ctx.input(|i| i.stable_dt);
        if r.drag_started()
            && let Some(p) = ctx.input(|i| i.pointer.press_origin())
        {
            self.open = false;
            self.physics.pick_up(p, side);
            // Ends a walk.
            self.x = None;
            self.brain.touch(Mood::Held, now, on.m, on.world);
        }
        if r.drag_stopped() && self.physics.held() {
            self.physics.drop_it(side);
            if on.still {
                self.physics.rest(self.physics.place());
                self.physics.landed();
                self.brain.settle(now, on.m, on.world, &cx.cfg.pet);
            }
        }
        let carried = self.physics.moving();
        if on.still {
            // Without motion it simply follows the hand.
            self.physics.carry(pointer, area, side);
        } else {
            self.physics.step(dt, pointer, area, side);
        }
        let time = ctx.input(|i| i.time);
        for hit in self.physics.hits() {
            if cx.cfg.pet.effects {
                self.impacts.add(hit, time);
            }
        }
        // It hangs limp until it is back on the ground.
        match self.physics.landed() {
            Some(true) => self.brain.touch(Mood::Dizzy, now, on.m, on.world),
            Some(false) => self.brain.settle(now, on.m, on.world, &cx.cfg.pet),
            None => {}
        }
        if carried && free.x > 0.0 && free.y > 0.0 {
            let at = (self.physics.place() - area.min) / free;
            let (x, y) = (at.x.clamp(0.0, 1.0), at.y.clamp(0.0, 1.0));
            if (cx.cfg.pet.x, cx.cfg.pet.y) != (x, y) {
                (cx.cfg.pet.x, cx.cfg.pet.y) = (x, y);
            }
        }
        let busy = self.physics.held();
        if !busy
            && r.hovered()
            && let Some(p) = pointer
            && self.stroke.feel(p.x, now)
        {
            self.brain.touch(Mood::Happy, now, on.m, on.world);
            self.physics.poke(1.0);
        }
        let wheel = r.hovered() && ctx.input(|i| i.smooth_scroll_delta().y.abs()) > 4.0;
        if r.double_clicked() || (wheel && self.brain.mood != Mood::Trick) {
            self.open = false;
            self.brain.touch(Mood::Trick, now, on.m, on.world);
            ctx.request_repaint();
        } else if r.clicked() {
            self.open = !self.open;
            self.brain.touch(Mood::Happy, now, on.m, on.world);
            self.physics
                .poke(r.rect.center().x - pointer.map_or(0.0, |p| p.x));
            ctx.request_repaint();
        }
    }

    fn menu(
        &mut self,
        ctx: &Context,
        cx: &mut Cx,
        pb: &mut Playback,
        scene: &Scene,
        pet: Rect,
        on: &Playground,
    ) {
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
                            .show(ui, |ui| self.content(ui, cx, pb, scene, on));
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

    fn content(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        pb: &mut Playback,
        scene: &Scene,
        on: &Playground,
    ) {
        let now = on.now;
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
                self.brain.touch(Mood::Happy, now, on.m, on.world);
            }
            if pill(ui, icon::FISH, tr("Treat"), false).clicked() {
                self.brain.touch(Mood::Eat, now, on.m, on.world);
            }
            for (glyph, label, mood) in [
                (icon::PAW_PRINT, tr("Play together"), Mood::Play),
                (icon::HAND_WAVING, tr("Wave"), Mood::Wave),
            ] {
                if pill(ui, glyph, label, false).clicked() {
                    self.brain.touch(mood, now, on.m, on.world);
                }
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
            (icon::CAT, tr("Pet Studio"), Route::Companion),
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
                "You are {}, a small animal companion in GStream, a Jellyfin media player for Windows. \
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

/// Where the pet can be played with right now.
struct Playground<'a> {
    area: Rect,
    side: f32,
    still: bool,
    now: f64,
    m: &'a Manifest,
    world: World,
}

struct Stage {
    feet: Pos2,
    scale: f32,
    side: Side,
    /// Distance from the pet, in pixels of its pictures.
    gap: f32,
}

/// Poring hops along for as long as they play. False if there is nobody to come.
fn visit(
    p: &Painter,
    shelf: &mut Shelf,
    rt: &Rt,
    packs: &[Pack],
    host: &Manifest,
    stage: Stage,
    t: f64,
) -> bool {
    let friend = packs
        .iter()
        .find(|p| p.origin == pack::Origin::Poring && p.manifest.id != host.id);
    let Some(friend) = friend else {
        return false;
    };
    let m = &friend.manifest;
    let (animation, mirrored) = m.facing(&m.of(pack::Role::Walk), stage.side.mirrored());
    let direction = if stage.side == Side::Left { -1.0 } else { 1.0 };
    let (frame, _) = m.animations[animation].at(t, true);
    // Comes from the side and leaves the same way.
    let length = Mood::Play.least();
    let away = (1.0 - t / 0.7)
        .max((t - length + 0.6) / 0.6)
        .clamp(0.0, 1.0) as f32;
    let at = Place {
        mirrored,
        opacity: 1.0 - away,
        ..Place::standing(
            stage.feet + vec2(direction * (stage.gap + away * 40.0) * stage.scale, 0.0),
            stage.scale,
        )
    };
    let pet = m.pets[0].id.clone();
    sprite::draw(p, shelf, rt, (friend, &pet), (animation, frame), at);
    true
}

/// Hearts, notes, stars and letters around it, for the first seconds of a mood.
pub fn effects(p: &Painter, mood: Mood, t: f32, feet: Pos2, side: f32) {
    let head = feet - vec2(0.0, side * 0.95);
    // Three of them, one after the other.
    let rising = |n: usize, every: f32| {
        let k = t / every - n as f32 * 0.33;
        (k >= 0.0).then(|| k.fract())
    };
    match mood {
        Mood::Happy | Mood::Greet => {
            for n in 0..3 {
                if let Some(k) = rising(n, 1.5) {
                    let x = (n as f32 - 1.0) * side * 0.32;
                    let at = head + vec2(x, -k * side * 0.4);
                    cute::heart(p, at, side * 0.13, alpha(theme::red(), 1.0 - k));
                }
            }
        }
        Mood::Dance => {
            for n in 0..2 {
                if let Some(k) = rising(n, 2.0) {
                    let x = if n == 0 { -0.45 } else { 0.45 } * side;
                    let at = head + vec2(x, -k * side * 0.35);
                    let color = alpha(theme::text(), 1.0 - k);
                    symbol::paint(p, at, icon::MUSIC_NOTE, regular(side * 0.2), color);
                }
            }
        }
        Mood::Sleep => {
            for n in 0..3 {
                if let Some(k) = rising(n, 4.0) {
                    let at = head + vec2(side * (0.2 + k * 0.3), side * (0.35 - k * 0.45));
                    let color = alpha(theme::muted(), (1.0 - k) * 0.9);
                    let font = semibold(side * (0.12 + k * 0.08));
                    p.text(at, egui::Align2::CENTER_CENTER, "z", font, color);
                }
            }
        }
        Mood::Dizzy => {
            for n in 0..3 {
                let a = t * 4.0 + n as f32 * 2.1;
                let at = head + vec2(a.cos() * side * 0.35, a.sin() * side * 0.1);
                symbol::paint(p, at, icon::STAR, regular(side * 0.15), theme::amber());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_goes_on_where_it_was_after_a_pause() {
        let (ctx, mut c) = (Context::default(), Clock::default());
        c.tick(10.0, 100, true);
        let start = c.now;
        c.ask(&ctx, Some(0.1));
        // Frames that come early or a little late count in full.
        assert!((c.tick(10.05, 100, true) - start - 0.05).abs() < 1e-9);
        c.ask(&ctx, Some(0.1));
        assert!((c.tick(10.17, 100, true) - start - 0.17).abs() < 1e-9);
        // Minimized for an hour.
        c.ask(&ctx, Some(0.1));
        assert!((c.tick(3610.0, 100, true) - start - 0.27).abs() < 1e-9);
        // Nothing was due, so the whole time passed.
        c.ask(&ctx, None);
        assert!((c.tick(3700.0, 100, true) - start - 90.27).abs() < 1e-9);
    }

    #[test]
    fn behind_another_window_time_stands_still() {
        let (ctx, mut c) = (Context::default(), Clock::default());
        c.tick(10.0, 100, true);
        let start = c.now;
        c.ask(&ctx, Some(0.1));
        // The pointer crosses the window, which draws it again and again.
        for n in 1..200 {
            assert_eq!(c.tick(10.0 + f64::from(n) * 0.016, 100, false), start);
        }
        // Back in front it goes on from there, without a jump.
        assert_eq!(c.tick(60.0, 100, true), start);
        c.ask(&ctx, Some(0.1));
        assert!((c.tick(60.1, 100, true) - start - 0.1).abs() < 1e-9);
    }

    #[test]
    fn half_the_speed_asks_half_as_often() {
        let (ctx, mut c) = (Context::default(), Clock::default());
        c.tick(1.0, 50, true);
        let start = c.now;
        c.ask(&ctx, Some(0.1));
        assert_eq!(c.due, Some(0.2));
        assert!((c.tick(1.2, 50, true) - start - 0.1).abs() < 1e-9);
    }
}
