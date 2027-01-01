//! The Pet Studio, a page of the settings: which pet, what it does on its own, and the packs.
//! Everything can be watched here before it is chosen. Also the pet's optional assistant.

use eframe::egui::{self, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, vec2};
use egui_phosphor::regular as icon;

use super::motion;
use super::pet::{Clock, effects, in_front};
use super::settings::{heading, row, select, switch};
use super::sprite::{self, Place};
use super::widgets::{self as w, busy_pill, pill};
use crate::ai::{AiConfig, Kind, PRESETS};
use crate::cx::{Action, Cx};
use crate::i18n::{mark, tr, tr_with};
use crate::pet::pack::{Manifest, Pack, Problem, Role as For, Side};
use crate::pet::{Brain, Choice, Mood, Personality, PetConfig, World};
use crate::task::Load;
use crate::theme::{self, regular, semibold};

/// Names from the built-in packs. Those of other packs are shown as they are.
const _: [&str; 38] = [
    mark("Black cat"),
    mark("Ginger cat"),
    mark("White cat"),
    mark("Sit"),
    mark("Stand"),
    mark("Lie"),
    mark("Lie, turned away"),
    mark("Crouch"),
    mark("Sleep 1"),
    mark("Sleep 2"),
    mark("Sleep 3"),
    mark("Sleep 4"),
    mark("Sleep, turned away"),
    mark("Walk"),
    mark("Run"),
    mark("Wash a paw"),
    mark("Wash a paw, lying"),
    mark("Meow"),
    mark("Meow, lying"),
    mark("Meow, standing"),
    mark("Scratch"),
    mark("Tail, sitting"),
    mark("Tail, standing"),
    mark("Tail, lying"),
    mark("Right paw, sitting"),
    mark("Left paw, sitting"),
    mark("Right paw, standing"),
    mark("Left paw, standing"),
    mark("Paw, sitting"),
    mark("Paw, standing"),
    mark("Yawn"),
    mark("Eat"),
    mark("Hiss"),
    mark("On hind legs"),
    mark("Carried"),
    mark("Wobble"),
    mark("Hop"),
    mark("Blink and flatten"),
];
const _: [&str; 3] = [
    mark("Come to rest"),
    mark("Burst and come back"),
    mark("Once around"),
];

/// Animations of the same name, which only differ in their direction.
struct Group {
    name: String,
    animations: Vec<usize>,
}

fn groups(m: &Manifest, wanted: impl Fn(usize) -> bool) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for i in (0..m.animations.len()).filter(|i| wanted(*i)) {
        let a = &m.animations[i];
        let name = if a.name.is_empty() { &a.id } else { &a.name };
        match out.iter_mut().find(|g| g.name == *name) {
            Some(g) => g.animations.push(i),
            None => out.push(Group {
                name: name.clone(),
                animations: vec![i],
            }),
        }
    }
    out
}

#[derive(Default)]
pub struct Page {
    /// The pet on the stage, while it isn't the chosen one.
    trying: Option<Choice>,
    brain: Brain,
    who: Choice,
    clock: Clock,
    /// What was picked to watch, and which of its directions comes next.
    watching: Option<(String, usize)>,
    /// When it was picked, so that it starts with its first frame.
    from: f64,
    picking: Load<Option<std::path::PathBuf>>,
    adding: Load<Result<Manifest, Problem>>,
    message: Option<Result<String, &'static str>>,
    /// Pack that is asked about before it goes.
    removing: Option<String>,
    /// Typed but not stored yet.
    key: String,
    /// The address it was typed for.
    key_for: String,
}

impl Page {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        switch(
            ui,
            tr("Pet"),
            tr(
                "A small animal on the screen. Click it or press Ctrl+P for shortcuts and status. Carry, throw, stroke and double-click it.",
            ),
            &mut cx.cfg.pet.enabled,
        );
        if cx.cfg.pet.enabled {
            let packs = cx.pets.packs(cx.rt);
            if let Some((pack, pet)) = self.on_stage(cx, &packs) {
                self.stage(ui, cx, pack, &pet);
                self.shelf(ui, cx, &packs);
                self.animations(ui, cx, pack);
            } else if cx.pets.none() {
                w::wrapped(
                    ui,
                    tr("There is no pet here yet. Add a pet pack below to get one."),
                    regular(13.0),
                    theme::muted(),
                );
            } else {
                w::spinner_small(ui);
            }
            behaviour(ui, &mut cx.cfg.pet);
            self.packs(ui, cx, &packs);
        }
        self.assistant(ui, &mut cx.cfg.ai);
    }

    fn on_stage<'a>(&mut self, cx: &Cx, packs: &'a [Pack]) -> Option<(&'a Pack, String)> {
        let tried = PetConfig {
            choice: self.trying.clone(),
            ..Default::default()
        };
        let known = |c: &Choice| {
            packs
                .iter()
                .any(|p| p.manifest.id == c.pack && p.manifest.pet(&c.pet).is_some())
        };
        if self.trying.as_ref().is_some_and(known) {
            return tried.find(packs, theme::current());
        }
        self.trying = None;
        cx.cfg.pet.find(packs, theme::current())
    }

    /// The pet as it moves, in front of the page's own ground.
    fn stage(&mut self, ui: &mut Ui, cx: &mut Cx, pack: &Pack, pet: &str) {
        let m = pack.manifest.clone();
        let who = Choice::new(&m.id, pet);
        if self.who.pack != who.pack {
            (self.brain, self.watching) = (Brain::default(), None);
        }
        self.who = who.clone();
        let cfg = cx.cfg.pet.clone();
        let still = cx.cfg.reduce_motion || !cfg.animate;
        let ctx = ui.ctx().clone();
        let size = vec2(ui.available_width(), 230.0);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Image, true, tr("How your pet looks")));
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 18.0, theme::surface());
        let feet = rect.center_bottom() - vec2(0.0, 44.0);
        let floor = Rect::from_min_max(egui::pos2(rect.left(), feet.y - 14.0), rect.max);
        p.rect_filled(floor, 18.0, theme::raised());

        let now = self
            .clock
            .tick(ctx.input(|i| i.time), cfg.speed, in_front(&ctx));
        let world = World {
            moving: !still,
            look: Side::Front,
            ..Default::default()
        };
        // It only does what is asked for here, or what it would do anyway.
        let quiet = PetConfig {
            wander: false,
            naps: false,
            ..cfg.clone()
        };
        if r.clicked() {
            self.brain.touch(Mood::Happy, now, &m, world);
        }
        let mut wait = self.brain.tick(now, 0.5, world, &m, &quiet);
        let (mut clip, mut frame) = self.brain.frame(now, &m, !still);
        // Something picked goes on until something else is.
        if let Some(i) = self.watched(&m) {
            let a = &m.animations[i];
            let t = if still {
                a.round() / 2.0
            } else {
                now - self.from
            };
            let (f, next) = a.at(t, true);
            (clip.animation, clip.mirrored, frame) = (i, false, f);
            wait = next.filter(|_| !still);
        }
        let a = &m.animations[clip.animation];
        // As large as fits, in whole pixels.
        let room = (feet.y - rect.top() - 12.0).min(size.x * 0.6);
        let percent = (room / (m.body[3] - m.body[1]).max(1.0) * 27.0) as u32;
        let scale = sprite::scale(&ctx, percent.max(50));
        let wide = m.cell[0] as f32 * scale;
        let framed = a.is(For::Stage);
        let clip_to = if framed {
            Rect::from_center_size(rect.center(), vec2(wide, size.y)).intersect(rect)
        } else {
            rect
        };
        let [left, _, right, _] = m.body;
        if cfg.shadow && !framed {
            sprite::ground(&p, feet, vec2((right - left) * 0.42, 3.5) * scale, 1.0);
        }
        let place = Place {
            mirrored: clip.mirrored,
            low: !still && self.watching.is_none() && self.brain.breath(now).0,
            ..Place::standing(feet, scale)
        };
        let p = p.with_clip_rect(clip_to);
        #[cfg(debug_assertions)]
        crate::drive::pet("studio", clip.animation, frame, feet);
        sprite::draw(
            &p,
            cx.pets,
            cx.rt,
            (pack, pet),
            (clip.animation, frame),
            place,
        );
        if cfg.effects && self.watching.is_none() {
            let t = if still {
                0.6
            } else {
                self.brain.time(now) as f32
            };
            effects(&p, self.brain.mood, t, feet, (right - left) * scale);
        }
        if ui.is_rect_visible(rect) && in_front(&ctx) {
            self.clock.ask(&ctx, wait);
        }

        let title = m.pet(pet).map_or("", |x| tr(&x.name));
        let at = rect.left_top() + vec2(18.0, 14.0);
        let width = size.x * 0.4;
        w::line(
            ui.painter(),
            at,
            title,
            semibold(17.0),
            theme::text(),
            width,
        );
        let doing = self.watching.as_ref().map_or("", |(name, _)| tr(name));
        let at = at + vec2(0.0, 24.0);
        w::line(
            ui.painter(),
            at,
            doing,
            regular(13.0),
            theme::muted(),
            width,
        );
        let corner = Rect::from_min_max(
            egui::pos2(rect.center().x, rect.top() + 10.0),
            rect.right_top() + vec2(-12.0, 56.0),
        );
        let mut buttons = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(corner)
                .layout(egui::Layout::right_to_left(egui::Align::Min)),
        );
        if self.trying.is_some() {
            if pill(&mut buttons, icon::CHECK, tr("Use this pet"), true).clicked() {
                cx.cfg.pet.choice = Some(who);
                self.trying = None;
            }
            if pill(&mut buttons, icon::X, tr("Back"), false).clicked() {
                self.trying = None;
            }
        } else if self.watching.is_some()
            && pill(&mut buttons, icon::STOP, tr("Stop"), false).clicked()
        {
            self.watching = None;
        }
    }

    fn watched(&self, m: &Manifest) -> Option<usize> {
        let (name, turn) = self.watching.as_ref()?;
        let g = groups(m, |_| true).into_iter().find(|g| g.name == *name)?;
        Some(g.animations[turn % g.animations.len()])
    }

    /// All pets as pictures, the chosen one marked.
    fn shelf(&mut self, ui: &mut Ui, cx: &mut Cx, packs: &[Pack]) {
        const CARD: Vec2 = Vec2::new(116.0, 124.0);
        let chosen = cx.cfg.pet.find(packs, theme::current());
        let chosen = chosen.map(|(p, pet)| Choice::new(&p.manifest.id, &pet));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for pack in packs {
                let m = &pack.manifest;
                for pet in &m.pets {
                    let who = Choice::new(&m.id, &pet.id);
                    let (rect, r) = ui.allocate_exact_size(CARD, Sense::click());
                    let shown = self.trying.as_ref().or(chosen.as_ref()) == Some(&who);
                    let p = ui.painter();
                    let fill = if r.hovered() {
                        theme::hover()
                    } else {
                        theme::surface()
                    };
                    p.rect_filled(rect, 16.0, fill);
                    if shown {
                        let line = Stroke::new(1.5, theme::accent());
                        p.rect_stroke(rect, 16.0, line, StrokeKind::Inside);
                    }
                    w::focus_ring(p, &r, rect, 16.0);
                    if ui.is_rect_visible(rect) {
                        let (rest, mirrored) = m.facing(&m.of(For::Rest), Side::Front);
                        let feet = rect.center_top() + vec2(0.0, 84.0);
                        let at = Place {
                            mirrored,
                            ..Place::standing(feet, sprite::scale(ui.ctx(), 75))
                        };
                        let p = ui.painter_at(rect);
                        sprite::draw(&p, cx.pets, cx.rt, (pack, &pet.id), (rest, 0), at);
                    }
                    let name = tr(&pet.name);
                    let color = theme::text();
                    let g = w::layout(p, name, semibold(12.5), color, CARD.x - 12.0, 1);
                    let at = egui::pos2(rect.center().x - g.size().x / 2.0, rect.bottom() - 28.0);
                    p.galley(at, g, color);
                    let c = rect.right_top() + vec2(-16.0, 16.0);
                    let on = chosen.as_ref() == Some(&who);
                    motion::check(p, r.id, c, 8.0, on, theme::accent());
                    w::info(&r, name);
                    if r.clicked() {
                        self.watching = None;
                        self.trying = (chosen.as_ref() != Some(&who)).then_some(who);
                    }
                }
            }
        });
        if cx.cfg.pet.choice.is_some() {
            row(
                ui,
                tr("Let the theme choose"),
                tr("Every theme has a pet of its own."),
                |ui| {
                    if pill(ui, icon::ARROW_COUNTER_CLOCKWISE, tr("Reset"), false).clicked() {
                        cx.cfg.pet.choice = None;
                        self.trying = None;
                    }
                },
            );
        }
    }

    fn animations(&mut self, ui: &mut Ui, cx: &mut Cx, pack: &Pack) {
        let m = &pack.manifest;
        heading(ui, tr("Watch an animation"));
        ui.horizontal_wrapped(|ui| {
            for g in groups(m, |_| true) {
                let on = self.watching.as_ref().is_some_and(|(n, _)| *n == g.name);
                if w::chip(ui, tr(&g.name), on).clicked() {
                    // Again: the same from another side.
                    let turn = match &self.watching {
                        Some((_, turn)) if on => turn + 1,
                        _ => 0,
                    };
                    self.watching = Some((g.name, turn));
                    self.from = self.clock.now;
                }
            }
        });
        heading(ui, tr("What it does on its own"));
        w::wrapped(
            ui,
            tr("Click to allow or forbid something."),
            regular(12.5),
            theme::muted(),
        );
        ui.horizontal_wrapped(|ui| {
            for g in groups(m, |i| m.animations[i].is(For::Idle)) {
                let on = g.animations.iter().all(|i| cx.cfg.pet.allows(m, *i));
                let glyph = if on { icon::CHECK } else { icon::PROHIBIT };
                let r = w::chip_with(ui, glyph, tr(&g.name), "", on);
                if r.clicked() {
                    for i in g.animations {
                        cx.cfg.pet.allow(m, i, !on);
                    }
                }
            }
        });
        ui.add_space(8.0);
    }

    fn packs(&mut self, ui: &mut Ui, cx: &mut Cx, packs: &[Pack]) {
        heading(ui, tr("Pet packs"));
        for pack in packs {
            let m = &pack.manifest;
            let mut about = Vec::new();
            if !m.author.is_empty() {
                about.push(tr_with("By {name}", &[("name", &m.author)]));
            }
            about.extend([&m.license, &m.about].map(|t| tr(t).to_owned()));
            about.retain(|t| !t.is_empty());
            row(ui, &m.name, &about.join(" · "), |ui| {
                if !pack.origin.built_in() {
                    if self.removing.as_deref() == Some(&m.id) {
                        if w::danger(ui, icon::TRASH, tr("Remove")).clicked() {
                            self.removing = None;
                            self.message = cx.pets.remove(pack).err().map(|e| Err(e.text()));
                            if self.trying.as_ref().is_some_and(|c| c.pack == m.id) {
                                self.trying = None;
                            }
                        }
                        if pill(ui, icon::X, tr("Cancel"), false).clicked() {
                            self.removing = None;
                        }
                    } else if pill(ui, icon::TRASH, tr("Remove"), false).clicked() {
                        self.removing = Some(m.id.clone());
                    }
                }
                if m.source.starts_with("https://")
                    && pill(ui, icon::ARROW_SQUARE_OUT, tr("Source"), false).clicked()
                {
                    cx.act(Action::OpenUrl(m.source.clone()));
                }
            });
        }
        if packs.iter().all(|p| p.manifest.id != "cats") && !packs.is_empty() {
            let text = tr("This copy of GStream was built without the cats.");
            w::wrapped(ui, text, regular(13.0), theme::amber());
        }
        if let Some(Ok(Some(file))) = self.picking.take() {
            self.adding = cx.pets.install(cx.rt, file);
        }
        match self.adding.take() {
            Some(Ok(Ok(m))) => {
                cx.pets.reload();
                self.trying = m.pets.first().map(|p| Choice::new(&m.id, &p.id));
                self.watching = None;
                self.message = Some(Ok(tr_with("{name} was added.", &[("name", &m.name)])));
            }
            Some(Ok(Err(e))) => self.message = Some(Err(e.text())),
            Some(Err(_)) => self.message = Some(Err(Problem::NotAPack.text())),
            None => {}
        }
        row(
            ui,
            tr("Add a pack"),
            tr(
                "A .gspet file. It is checked completely before anything of it is used, and it can only contain pictures and their description.",
            ),
            |ui| {
                let busy = self.picking.is_pending() || self.adding.is_pending();
                if busy_pill(ui, icon::PLUS, tr("Choose a file…"), false, busy).clicked() && !busy
                {
                    self.message = None;
                    self.picking = cx.rt.load(async {
                        Ok(tokio::task::spawn_blocking(crate::system::pick_pack)
                            .await
                            .unwrap_or_default())
                    });
                }
            },
        );
        match &self.message {
            Some(Ok(text)) => w::wrapped_plain(ui, text, regular(13.0), theme::green()),
            Some(Err(text)) => w::wrapped(ui, tr(text), regular(13.0), theme::amber()),
            None => {}
        }
    }

    fn assistant(&mut self, ui: &mut Ui, ai: &mut AiConfig) {
        heading(ui, tr("Assistant (optional)"));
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

/// How it behaves, whoever it is.
fn behaviour(ui: &mut Ui, pet: &mut PetConfig) {
    row(ui, tr("Name"), "", |ui| {
        w::input(ui, "pet-name", &mut pet.name, tr("Name"), false, 180.0);
    });
    pet.name = pet.name.chars().take(24).collect();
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
        tr("Size"),
        tr("In whole pixels, so that it stays sharp."),
        &mut pet.size,
        &[
            (tr("Tiny"), 40),
            (tr("Small"), 75),
            (tr("Normal"), 100),
            (tr("Large"), 150),
            (tr("Huge"), 200),
        ],
    );
    select(
        ui,
        tr("Speed"),
        "",
        &mut pet.speed,
        &[(tr("Slow"), 60), (tr("Normal"), 100), (tr("Fast"), 150)],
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
    switch(
        ui,
        tr("Glances at the pointer"),
        tr("Only when it stays close, and never in a hurry."),
        &mut pet.follow,
    );
    switch(ui, tr("Shadow"), "", &mut pet.shadow);
    switch(
        ui,
        tr("Hearts and notes"),
        tr("Small signs of what it feels."),
        &mut pet.effects,
    );
    switch(ui, tr("Walks around"), "", &mut pet.wander);
    if pet.wander {
        switch(
            ui,
            tr("Across the whole window"),
            tr("Otherwise it stays near its place."),
            &mut pet.far,
        );
    }
    switch(ui, tr("Takes naps"), "", &mut pet.naps);
    switch(ui, tr("Dances to music"), "", &mut pet.react);
    if crate::pet::pack::HAS_PORING {
        switch(
            ui,
            tr("Poring comes to play"),
            tr("Hops along when you choose “Play together”."),
            &mut pet.friend,
        );
    }
    switch(ui, tr("Gives tips"), "", &mut pet.tips);
    switch(ui, tr("Stays during videos"), "", &mut pet.during_video);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_share_an_entry_and_every_name_is_translated() {
        for pack in crate::pet::pack::all(std::path::Path::new("does-not-exist")) {
            let m = &pack.manifest;
            let all = groups(m, |_| true);
            assert!(all.len() < m.animations.len() || m.id != "cats");
            let count: usize = all.iter().map(|g| g.animations.len()).sum();
            assert_eq!(count, m.animations.len());
            let names = all.iter().map(|g| &g.name);
            for name in names.chain(m.pets.iter().map(|p| &p.name)) {
                // The name of the character is the same everywhere.
                let known = crate::i18n::in_language(1, name) != name;
                assert!(known || name == "Poring", "{name}");
            }
        }
    }
}
