//! The companion on screen: its menu and its settings page. `critter` draws it.

use eframe::egui::{
    self, Context, CursorIcon, Id, Key, Modifiers, Order, Rect, RichText, Role, Sense, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::critter::{Pose, draw, look};
use super::settings::{row, select, switch};
use super::widgets::{self as w, pill};
use crate::ai::{AiConfig, Kind, PRESETS};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::i18n::{tr, tr_with};
use crate::pet::physics::Physics;
use crate::pet::{Accessory, Brain, Coat, Eyes, Mood, Personality, PetConfig, Species, World};
use crate::playback::Playback;
use crate::task::Load;
use crate::theme::{self, regular, semibold};

/// The pet as it sits, for the settings. It looks after the pointer.
fn portrait(ui: &mut Ui, cfg: &PetConfig, side: f32) {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let pose = Pose::still(Mood::Rest, gaze(ui.ctx(), rect));
    draw(ui.painter(), rect, look(cfg, theme::current()), pose);
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, tr("How your pet looks")));
}

/// Where the pointer is, seen from the pet, each way -1 to 1.
fn gaze(ctx: &Context, rect: Rect) -> Vec2 {
    ctx.input(|i| i.pointer.hover_pos())
        .map_or(Vec2::ZERO, |m| {
            let d = (m - rect.center()) / 120.0;
            vec2(d.x.clamp(-1.0, 1.0), d.y.clamp(-1.0, 1.0))
        })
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
    /// Where a walk has it right now.
    x: Option<(f32, f32)>,
    physics: Physics,
    stroke: Stroking,
    question: String,
    answer: Load<String>,
    said: Option<Result<String, String>>,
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
        let home = scene.area.min + vec2(free.x * x, free.y * cfg.y);
        if !self.physics.moving() {
            self.physics.rest(home);
        }
        let pos = if still { home } else { self.physics.pos };
        let area = egui::Area::new(Id::unique("pet"))
            .order(Order::Foreground)
            .constrain(false)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
                let gaze = if still || !cfg.follow {
                    Vec2::ZERO
                } else {
                    gaze(ctx, rect)
                };
                let pose = Pose {
                    mood: self.brain.mood,
                    t: (now - self.brain.since) as f32,
                    k: self.brain.progress(now),
                    gaze,
                    moving: !still,
                    tilt: self.physics.tilt,
                    pivot: self.physics.grab_point(side).unwrap_or(vec2(0.5, 0.96)),
                    sway: self.physics.sway,
                    squash: self.physics.squash,
                };
                draw(ui.painter(), rect, look(&cfg, theme::current()), pose);
                if cx.updates.available().is_some() {
                    let c = rect.right_top() + vec2(-10.0, 12.0);
                    ui.painter().circle_filled(c, 7.0, theme::amber());
                }
                w::focus_ring(ui.painter(), &r, rect, side / 2.0);
                let label = tr_with("{name}, your pet. Opens its menu.", &[("name", &cfg.name)]);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                r.on_hover_cursor(if self.physics.held() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::PointingHand
                })
            });
        let r = area.inner;
        self.play_with(ctx, cx, &r, scene.area, side, still, now);
        if self.open {
            self.menu(ctx, cx, pb, scene, r.rect);
        }
        if ctx.input(|i| i.viewport().visible()) != Some(false) {
            if self.physics.moving() {
                ctx.request_repaint();
            }
            match wait {
                Some(s) if s <= 0.0 => ctx.request_repaint_after_secs(1.0 / 30.0),
                Some(s) => ctx.request_repaint_after_secs(s as f32),
                None => {}
            }
        }
    }

    /// Carrying, throwing, stroking and poking.
    #[allow(clippy::too_many_arguments)]
    fn play_with(
        &mut self,
        ctx: &Context,
        cx: &mut Cx,
        r: &egui::Response,
        area: Rect,
        side: f32,
        still: bool,
        now: f64,
    ) {
        let free = (area.size() - Vec2::splat(side)).max(Vec2::ZERO);
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let dt = ctx.input(|i| i.stable_dt);
        if r.drag_started()
            && let Some(p) = ctx.input(|i| i.pointer.press_origin())
        {
            self.open = false;
            self.physics.pick_up(p);
            // Ends a walk.
            self.x = None;
            self.brain.touch(Mood::Held, now);
        }
        if r.drag_stopped() && self.physics.held() {
            let dizzy = self.physics.drop_it();
            self.brain
                .touch(if dizzy { Mood::Dizzy } else { Mood::Jump }, now);
        }
        let carried = self.physics.moving();
        self.physics.step(dt, pointer, area, side);
        if carried && free.x > 0.0 && free.y > 0.0 {
            // Without motion it simply follows the hand.
            if still && !self.physics.held() {
                self.physics.rest(self.physics.pos);
            }
            let at = (self.physics.pos - area.min) / free;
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
            self.brain.touch(Mood::Happy, now);
            self.physics.poke(side);
        }
        let wheel = r.hovered() && ctx.input(|i| i.smooth_scroll_delta().y.abs()) > 4.0;
        if r.double_clicked() || (wheel && self.brain.mood != Mood::Trick) {
            self.open = false;
            self.brain.touch(Mood::Trick, now);
            ctx.request_repaint();
        } else if r.clicked() {
            self.open = !self.open;
            self.brain.touch(Mood::Happy, now);
            self.physics
                .poke(r.rect.center().x - pointer.map_or(0.0, |p| p.x));
            ctx.request_repaint();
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
            let treat = match cx.cfg.pet.species.of(theme::current()) {
                Species::Dog => icon::BONE,
                Species::Jelly => icon::SPARKLE,
                _ => icon::FISH,
            };
            if pill(ui, treat, tr("Treat"), false).clicked() {
                self.brain.touch(Mood::Eat, now);
            }
            for (glyph, label, mood) in [
                (icon::BASKETBALL, tr("Play ball"), Mood::Play),
                (icon::ARROW_FAT_UP, tr("Jump"), Mood::Jump),
                (icon::HAND_WAVING, tr("Wave"), Mood::Wave),
            ] {
                if pill(ui, glyph, label, false).clicked() {
                    self.brain.touch(mood, now);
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
            tr(
                "A small animal on the screen. Click it or press Ctrl+P for shortcuts and status. Carry, throw, stroke and double-click it.",
            ),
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
                tr("Animal"),
                "",
                &mut pet.species,
                &[
                    (tr("Theme's choice"), Species::Theme),
                    (tr("Jellyfish"), Species::Jelly),
                    (tr("Cat"), Species::Cat),
                    (tr("Bunny"), Species::Bunny),
                    (tr("Dog"), Species::Dog),
                    (tr("Fox"), Species::Fox),
                    (tr("Panda"), Species::Panda),
                ],
            );
            select(
                ui,
                tr("Character"),
                tr("How often it gets up to something."),
                &mut pet.personality,
                &[
                    (tr("Calm"), Personality::Calm),
                    (tr("Curious"), Personality::Curious),
                    (tr("Playful"), Personality::Playful),
                ],
            );
            select(
                ui,
                tr("Coat"),
                "",
                &mut pet.coat,
                &[
                    (tr("Theme's choice"), Coat::Theme),
                    (tr("Black and white"), Coat::Tuxedo),
                    (tr("White"), Coat::Snow),
                    (tr("Ginger"), Coat::Ginger),
                    (tr("Gray"), Coat::Gray),
                    (tr("Midnight"), Coat::Midnight),
                    (tr("Sakura pink"), Coat::Sakura),
                    (tr("Calico"), Coat::Calico),
                    (tr("Siamese"), Coat::Siamese),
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
                    (tr("Scarf"), Accessory::Scarf),
                    (tr("Flower"), Accessory::Flower),
                    (tr("Headphones"), Accessory::Headphones),
                    (tr("Party hat"), Accessory::PartyHat),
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
            switch(ui, tr("Looks after the pointer"), "", &mut pet.follow);
            switch(ui, tr("Shadow"), "", &mut pet.shadow);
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
