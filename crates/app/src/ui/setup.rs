//! First-run setup. Can be left at any point and reopened from the settings; it only ever adds an
//! account or changes the settings somebody touches.

use crate::i18n::{mark, tr, tr_with};
use eframe::egui::{
    self, Color32, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::Client;
use gstream_api::models::User;
use gstream_api::services::find_seerr;

use super::dashboard::rise;
use super::hardware::Optimizer;
use super::login::{Done, Login};
use super::settings::{self, LANGUAGES, SKIP_MODES, SUBTITLE_MODES, preference, select, switch};
use super::symbol;
use super::video::qualities;
use super::widgets::{self as w, pill};
use crate::config::{Account, Config};
use crate::hardware::Profile;
use crate::secrets;
use crate::services::{Link, SignIn, refused};
use crate::task::{Load, Rt};
use crate::theme::{self, Spring, display, regular, semibold};

/// Android's Discord takes no status from other apps, so there is no step for it.
#[cfg(target_os = "android")]
const STEPS: [&str; 7] = [
    mark("Welcome"),
    mark("Your server"),
    mark("Your hardware"),
    mark("Playback"),
    mark("Look & privacy"),
    mark("Requests"),
    mark("All set"),
];
#[cfg(not(target_os = "android"))]
const STEPS: [&str; 8] = [
    mark("Welcome"),
    mark("Your server"),
    mark("Your hardware"),
    mark("Playback"),
    mark("Look & privacy"),
    mark("Requests"),
    "Discord",
    mark("All set"),
];
const SERVER: u8 = 1;
const HARDWARE: u8 = 2;
const REQUESTS: u8 = 5;
/// Past the last step where there is none.
const DISCORD: u8 = if cfg!(target_os = "android") {
    u8::MAX
} else {
    6
};
const LAST: u8 = STEPS.len() as u8 - 1;

pub struct Setup {
    login: Login,
    optimizer: Optimizer,
    /// Profile of the signed-in user, for the language preferences.
    user: Load<User>,
    client: Option<Client>,
    saving: Load<()>,
    since: f64,
    shown: Option<u8>,
    /// Which way the pages slide.
    forward: bool,
    width: Spring,
    /// Adding an account although there is one.
    another: bool,
    /// Looking for a Seerr beside the server, and for which one.
    seerr: Load<Option<String>>,
    beside: String,
    link: Link,
    address: String,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            login: Login::default(),
            optimizer: Optimizer::default(),
            user: Load::Idle,
            client: None,
            saving: Load::Idle,
            since: 0.0,
            shown: None,
            forward: true,
            width: Spring::at(120.0),
            another: false,
            seerr: Load::Idle,
            beside: String::new(),
            link: Link::default(),
            address: String::new(),
        }
    }
}

/// The account that will be used, with a client for it.
fn active(cfg: &Config) -> Option<(&Account, Client)> {
    let a = cfg.accounts.get(cfg.active?)?;
    let token = secrets::load(&a.key())?;
    let c = Client::new(&a.server, cfg.device()).ok()?;
    Some((a, c.with_session(&token, &a.user_id)))
}

/// Keeps the sign-in to Seerr once it is there, for the account that is set up.
fn keep(link: &mut Link, cfg: &mut Config) {
    let user = cfg.account().map(|a| a.user_id.clone());
    link.poll(cfg, &user.unwrap_or_default());
}

impl Setup {
    /// Returns true when the setup is over.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rt: &Rt,
        cfg: &mut Config,
        logo: &egui::TextureHandle,
    ) -> bool {
        let now = ui.input(|i| i.time);
        let step = cfg.setup.unwrap_or(0).min(LAST);
        // On every step: somebody may go on while Seerr still answers.
        keep(&mut self.link, cfg);
        if self.shown != Some(step) {
            self.forward = self.shown.is_none_or(|s| s <= step);
            self.shown = Some(step);
            self.since = now;
            if step == HARDWARE {
                self.optimizer.start(rt);
            }
        }
        let t = if cfg.reduce_motion {
            f32::MAX
        } else {
            (now - self.since) as f32
        };
        self.progress(ui, cfg, step);

        let mut go: Option<u8> = None;
        let mut over = false;
        let full = ui.max_rect();
        let footer = 76.0;
        let area = Rect::from_min_max(
            pos2(full.left(), full.top() + 82.0),
            pos2(full.right(), full.bottom() - footer),
        );
        let width = 640.0_f32.min(area.width() - 48.0);
        let slide = (1.0 - theme::ease_out(t / 0.3)) * if self.forward { 26.0 } else { -26.0 };
        let mut body = ui.new_child(
            UiBuilder::new()
                .id_salt(("setup", step))
                .max_rect(area.translate(vec2(slide, 0.0))),
        );
        let scrolled = egui::ScrollArea::vertical()
            .id_salt(("setup-scroll", step))
            .auto_shrink(false)
            .show(&mut body, |ui| {
                let left = (ui.available_width() - width) / 2.0;
                let min = pos2(ui.max_rect().left() + left, ui.cursor().top());
                let column = Rect::from_min_size(min, vec2(width, f32::INFINITY));
                let mut col = ui.new_child(UiBuilder::new().id_salt("column").max_rect(column));
                col.set_width(width);
                col.spacing_mut().item_spacing.y = 10.0;
                self.page(&mut col, rt, cfg, logo, step, t, &mut go);
                // On a phone the Tor switch floats above the buttons; the last row must be able
                // to scroll past it.
                let under = if super::phone(full.width(), 600.0) {
                    84.0
                } else {
                    24.0
                };
                ui.allocate_space(vec2(1.0, col.min_rect().height() + under));
            });
        super::touch::page(&body, &scrolled);

        // --- Buttons ---
        let bar = Rect::from_min_max(pos2(area.left(), full.bottom() - footer), full.max);
        let bar = Rect::from_center_size(bar.center(), vec2(width, 42.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("setup-buttons").max_rect(bar));
        ui.horizontal(|ui| {
            if step > 0 {
                let back = pill(ui, icon::ARROW_LEFT, tr("Back"), false).clicked();
                if back || ui.input(|i| i.key_pressed(Key::Escape)) {
                    go = Some(step - 1);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let signed_in = cfg.active.is_some();
                let label = match step {
                    0 => tr("Get started"),
                    LAST => tr("Start watching"),
                    _ => tr("Continue"),
                };
                // Signing in has its own button; without an account there is nothing to continue.
                let ready = step != SERVER || (signed_in && !self.another);
                if ready && pill(ui, icon::ARROW_RIGHT, label, true).clicked() {
                    if step == LAST {
                        over = true;
                    } else {
                        go = Some(step + 1);
                    }
                }
                if step != LAST {
                    if ready {
                        ui.add_space(12.0);
                    }
                    let skip = RichText::new(tr("Skip setup")).color(theme::muted());
                    if ui
                        .link(skip)
                        .on_hover_text(tr("You can run it again from the settings."))
                        .clicked()
                    {
                        over = true;
                    }
                }
            });
        });
        if let Some(s) = go {
            self.another = false;
            cfg.setup = Some(s);
            ui.ctx().request_repaint();
        }
        if over {
            cfg.setup = None;
        }
        over
    }

    /// The island during setup: where we are, as a row of dots.
    fn progress(&mut self, ui: &mut Ui, cfg: &Config, step: u8) {
        let p = ui.painter().clone();
        let title = tr(STEPS[usize::from(step)]);
        let g = w::layout(&p, title, semibold(13.5), theme::text(), 200.0, 1);
        let target = g.size().x + 62.0 + STEPS.len() as f32 * 12.0 + 14.0;
        if cfg.reduce_motion {
            self.width = Spring::at(target);
        } else {
            let dt = ui.input(|i| i.stable_dt);
            if self.width.step(target, dt) {
                ui.ctx().request_repaint();
            }
        }
        let top = ui.max_rect().center_top() + vec2(0.0, 14.0);
        let rect = Rect::from_min_size(
            top - vec2(self.width.pos / 2.0, 0.0),
            vec2(self.width.pos, 42.0),
        );
        p.rect(
            rect,
            21.0,
            Color32::from_rgb(10, 10, 12),
            Stroke::new(1.0, Color32::from_white_alpha(30)),
            StrokeKind::Inside,
        );
        let clip = p.with_clip_rect(rect);
        let text = pos2(rect.left() + 22.0, rect.center().y - g.size().y / 2.0);
        clip.galley(text, g, theme::text());
        for i in 0..STEPS.len() {
            let x = rect.right() - 22.0 - (STEPS.len() - 1 - i) as f32 * 14.0;
            let done = i <= usize::from(step);
            let id = ui.scope_id().with(("dot", i));
            let k = ui
                .ctx()
                .animate_bool_with_time(id, done, crate::ui::motion::secs(0.25));
            let color = Color32::from_white_alpha(50).lerp_to_gamma(theme::accent(), k);
            clip.circle_filled(pos2(x, rect.center().y), 2.5 + k, color);
        }
        let label = tr_with(
            "Step {step} of {count}: {title}",
            &[
                ("step", &(step + 1)),
                ("count", &STEPS.len()),
                ("title", &title),
            ],
        );
        ui.interact(rect, ui.scope_id().with("progress"), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
    }

    fn page(
        &mut self,
        ui: &mut Ui,
        rt: &Rt,
        cfg: &mut Config,
        logo: &egui::TextureHandle,
        step: u8,
        t: f32,
        go: &mut Option<u8>,
    ) {
        let intro = |ui: &mut Ui, title: &str, text: &str| {
            rise(ui, t, 0, |ui| {
                ui.label(RichText::new(title).font(display(30.0)));
                w::wrapped(ui, text, regular(14.5), theme::muted());
                ui.add_space(8.0);
            });
        };
        match step {
            0 => welcome(ui, logo, t),
            SERVER => {
                let known = active(cfg).filter(|_| !self.another);
                if let Some((a, _)) = known {
                    let text = tr_with(
                        "You are signed in as {user_name} on {server_name}.",
                        &[("user_name", &a.user_name), ("server_name", &a.server_name)],
                    );
                    intro(ui, tr("You're connected"), &text);
                    rise(ui, t, 1, |ui| {
                        if pill(ui, icon::USER_PLUS, tr("Use another account"), false).clicked() {
                            self.another = true;
                        }
                    });
                    return;
                }
                intro(
                    ui,
                    tr("Connect to Jellyfin"),
                    tr("Enter your server's address. GStream tests the connection right away."),
                );
                let width = ui.available_width();
                self.login.untitled = true;
                let done = rise(ui, t, 1, |ui| self.login.form(ui, rt, cfg, width));
                match done {
                    Some(Done::SignedIn { account, token }) => {
                        if !secrets::store(&account.key(), &token) {
                            log::warn!("the credential store refused the token");
                        }
                        cfg.remember(account);
                        self.signed_in(go);
                    }
                    Some(Done::Resume(i)) => {
                        cfg.active = Some(i);
                        self.signed_in(go);
                    }
                    None => {}
                }
            }
            HARDWARE => {
                intro(
                    ui,
                    tr("Made for this PC"),
                    tr(
                        "GStream asks your graphics driver which formats it can decode and picks a profile.",
                    ),
                );
                rise(ui, t, 1, |ui| self.optimizer.show(ui, rt, cfg));
            }
            3 => {
                intro(
                    ui,
                    tr("How do you like to watch?"),
                    tr("All of this can be changed later."),
                );
                rise(ui, t, 1, |ui| self.languages(ui, rt, cfg));
                rise(ui, t, 2, |ui| {
                    select(
                        ui,
                        tr("Streaming quality"),
                        tr(
                            "“Original” plays files untouched. Lower limits help on slow connections.",
                        ),
                        &mut cfg.max_bitrate,
                        qualities(),
                    );
                    select(ui, tr("Skip intros"), "", &mut cfg.skip_intro, &SKIP_MODES);
                    let next = tr("Play next episode automatically");
                    switch(ui, next, "", &mut cfg.autoplay_next);
                    let full = tr("Start videos in full screen");
                    switch(ui, full, "", &mut cfg.start_fullscreen);
                });
            }
            4 => {
                intro(
                    ui,
                    tr("Yours, and private"),
                    tr(
                        "GStream talks to your server only. Whatever goes beyond that is up to you.",
                    ),
                );
                rise(ui, t, 1, |ui| {
                    settings::language(ui, cfg);
                    settings::scale(ui, cfg);
                    let motion = tr("Less movement, for comfort or on slow PCs.");
                    switch(ui, tr("Reduce motion"), motion, &mut cfg.reduce_motion);
                    settings::stupid_mode(ui, cfg);
                });
                rise(ui, t, 2, |ui| {
                    // Android: the store updates the app, and there is no lock screen card yet.
                    if cfg!(target_os = "android") {
                        return;
                    }
                    let github = tr("Asks GitHub for the latest version number, once per start.");
                    switch(ui, tr("Check for updates"), github, &mut cfg.check_updates);
                    let titles =
                        tr("Lets the lock screen and volume overlay show what is playing.");
                    switch(
                        ui,
                        tr("Show titles in Windows"),
                        titles,
                        &mut cfg.show_titles,
                    );
                });
            }
            REQUESTS => {
                intro(
                    ui,
                    tr("Ask for what is missing"),
                    tr(
                        "Seerr takes requests for films and series your server doesn't have yet, and tells GStream what is on its way.",
                    ),
                );
                rise(ui, t, 1, |ui| self.requests(ui, rt, cfg));
            }
            DISCORD => {
                intro(
                    ui,
                    tr("Show friends what you play?"),
                    tr(
                        "Discord can show it on your profile. It's off until you turn it on, and you decide what is in it. Everything can be changed later.",
                    ),
                );
                rise(ui, t, 1, |ui| super::discord::setup(ui, &mut cfg.discord));
            }
            _ => summary(ui, cfg, t, go),
        }
    }

    fn signed_in(&mut self, go: &mut Option<u8>) {
        self.login = Login::default();
        self.user = Load::Idle;
        *go = Some(SERVER + 1);
    }

    /// Finds the Seerr that belongs to the server and connects it. Nothing here has to be done to
    /// go on: the home page tries it again.
    fn requests(&mut self, ui: &mut Ui, rt: &Rt, cfg: &mut Config) {
        let Some((account, client)) = active(cfg) else {
            let text = tr("Sign in to Jellyfin first.");
            return w::wrapped(ui, text, regular(14.0), theme::muted());
        };
        let user = account.user_id.clone();
        let address = cfg.requests.address(&user).to_owned();
        if !address.is_empty() {
            ui.horizontal(|ui| {
                symbol::alone(ui, icon::CHECK_CIRCLE, theme::filled(24.0), theme::green());
                ui.label(RichText::new(tr("Seerr is connected")).font(semibold(16.0)));
            });
            return w::wrapped(ui, &address, regular(13.5), theme::muted());
        }
        if self.seerr.is_idle() || self.beside != client.base() {
            client.base().clone_into(&mut self.beside);
            let server = self.beside.clone();
            self.address.clear();
            self.seerr = rt.fetch(async move { Ok(find_seerr(&server).await) });
        }
        if self.seerr.poll()
            && let Load::Ready(Some(at)) = &self.seerr
        {
            self.address.clone_from(at);
            if !refused(cfg, client.base()) {
                self.link.automatic(rt, &client, at);
            }
        }
        let busy = self.link.busy().is_some();
        let (title, text) = match &self.seerr {
            Load::Ready(Some(at)) => (
                tr("Your Seerr"),
                tr_with(
                    "Found at {address}. No password needed.",
                    &[("address", at)],
                ),
            ),
            Load::Ready(None) | Load::Failed(_) => (
                tr("No Seerr was found beside your server"),
                tr("If you have one, enter its address. Otherwise go on, this is optional.").into(),
            ),
            _ => {
                ui.horizontal(|ui| {
                    w::spinner_small(ui);
                    ui.label(tr("Looking for Seerr beside your server…"));
                });
                return;
            }
        };
        settings::row(ui, title, &text, |ui| {
            let ready = !busy && !self.address.trim().is_empty();
            ui.add_enabled_ui(ready, |ui| {
                let label = if busy {
                    tr("Connecting…")
                } else {
                    tr("Connect now")
                };
                if w::busy_pill(ui, icon::PLUG, label, true, busy).clicked() {
                    self.link
                        .start(rt, &client, &self.address, SignIn::Jellyfin);
                }
            });
        });
        if !matches!(self.seerr, Load::Ready(Some(_))) {
            let width = ui.available_width();
            let hint = "https://seerr.example.com";
            w::input(ui, "setup-seerr", &mut self.address, hint, false, width);
        }
        if !self.link.error.is_empty() {
            w::wrapped(ui, &self.link.error, regular(13.0), theme::amber());
            let text = tr("A password works under Settings › Requests.");
            w::wrapped(ui, text, regular(13.0), theme::muted());
        }
    }

    fn languages(&mut self, ui: &mut Ui, rt: &Rt, cfg: &Config) {
        if self.user.is_idle() {
            let Some((_, client)) = active(cfg) else {
                return;
            };
            self.client = Some(client.clone());
            self.user = rt.load(async move { client.me().await });
        }
        self.user.poll();
        self.saving.poll();
        let Load::Ready(user) = &mut self.user else {
            return;
        };
        let mut change = None;
        for (title, hint, key, options) in [
            (
                tr("Audio language"),
                tr("Saved in your Jellyfin profile."),
                "AudioLanguagePreference",
                &LANGUAGES[..],
            ),
            (
                tr("Show subtitles"),
                "",
                "SubtitleMode",
                &SUBTITLE_MODES[..],
            ),
        ] {
            change = preference(ui, &user.configuration, title, hint, key, options).or(change);
        }
        let subtitles = settings::subtitle_language(
            ui,
            change.as_ref().unwrap_or(&user.configuration),
            tr("Subtitle language"),
            "",
        );
        change = subtitles.or(change);
        if let (Some(c), Some(client)) = (change, self.client.clone()) {
            user.configuration.clone_from(&c);
            self.saving = rt.load(async move { client.set_configuration(&c).await });
        }
        if let Load::Failed(e) = &self.saving {
            w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red());
        }
    }
}

fn welcome(ui: &mut Ui, logo: &egui::TextureHandle, t: f32) {
    let height = (ui.ctx().content_rect().height() * 0.3).clamp(130.0, 260.0);
    ui.vertical_centered(|ui| {
        ui.add_space(height * 0.12);
        rise(ui, t, 0, |ui| {
            let [lw, lh] = logo.resolution();
            let size = vec2(height * lw as f32 / lh as f32, height);
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(logo.id(), r, uv, Color32::WHITE);
        });
        ui.add_space(12.0);
        rise(ui, t, 2, |ui| {
            ui.label(RichText::new(tr("Welcome to GStream")).font(display(34.0)));
        });
        rise(ui, t, 3, |ui| {
            ui.label(
                RichText::new(tr("Your Jellyfin library, as it should feel on Windows."))
                    .size(15.5)
                    .color(theme::muted()),
            );
        });
        ui.add_space(18.0);
        rise(ui, t, 5, |ui| {
            ui.label(
                RichText::new(tr("Connect  ·  Optimize for this PC  ·  Make it yours"))
                    .size(13.5)
                    .color(theme::faint()),
            );
        });
    });
}

fn summary(ui: &mut Ui, cfg: &Config, t: f32, go: &mut Option<u8>) {
    rise(ui, t, 0, |ui| {
        ui.horizontal(|ui| {
            symbol::alone(ui, icon::CHECK_CIRCLE, theme::filled(30.0), theme::green());
            ui.label(RichText::new(tr("All set")).font(display(30.0)));
        });
        let text = tr("This is what you chose. The setup stays available in the settings.");
        w::wrapped(ui, text, regular(14.5), theme::muted());
        ui.add_space(8.0);
    });
    let account = cfg.active.and_then(|i| cfg.accounts.get(i)).map_or_else(
        || tr("Not signed in yet").into(),
        |a| {
            tr_with(
                "{user_name} on {server_name}",
                &[("user_name", &a.user_name), ("server_name", &a.server_name)],
            )
        },
    );
    let quality = qualities()
        .iter()
        .find(|(_, v)| *v == cfg.max_bitrate)
        .map_or(tr("Custom"), |(n, _)| n);
    let on = |b: bool| if b { tr("on") } else { tr("off") };
    let user = cfg.account().map_or("", |a| a.user_id.as_str());
    let seerr = if cfg.requests.address(user).is_empty() {
        tr("Seerr isn't connected")
    } else {
        tr("Seerr is connected")
    };
    let rows = [
        (tr("Account"), account, SERVER),
        (
            tr("Performance profile"),
            Profile::current(cfg)
                .map_or(tr("Custom"), Profile::name)
                .to_owned(),
            HARDWARE,
        ),
        (
            tr("Playback"),
            tr_with(
                "{quality}, next episode {on}",
                &[("quality", &quality), ("on", &(on(cfg.autoplay_next)))],
            ),
            3,
        ),
        (
            tr("Look & privacy"),
            tr_with(
                "Size {scale}%, reduced motion {on}, update check {updates}",
                &[
                    ("scale", &format_args!("{:.0}", cfg.ui_scale * 100.0)),
                    ("on", &(on(cfg.reduce_motion))),
                    ("updates", &(on(cfg.check_updates))),
                ],
            ),
            4,
        ),
        (tr("Requests"), seerr.to_owned(), REQUESTS),
        ("Discord", on(cfg.discord.enabled).to_owned(), DISCORD),
    ];
    let discord = if cfg!(target_os = "android") { 0 } else { 1 };
    let rows = &rows[..rows.len() - 1 + discord];
    for (i, (title, value, step)) in rows.iter().enumerate() {
        rise(ui, t, i + 1, |ui| {
            ui.push_id(i, |ui| {
                settings::row(ui, title, value, |ui| {
                    if pill(ui, icon::PENCIL_SIMPLE, tr("Change"), false).clicked() {
                        *go = Some(*step);
                    }
                });
            });
        });
    }
}
