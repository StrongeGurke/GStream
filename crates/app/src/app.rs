//! Window, sign-in and wiring between pages, player and system.

use crate::i18n::{tr, tr_with};
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[cfg(not(windows))]
use crate::souvlaki;
use eframe::egui::{
    self, Area, Color32, Id, Key, Modifiers, Order, PointerButton, Rect, Shape, Ui,
    ViewportCommand, WindowLevel, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, User};
use gstream_api::{Client, Error, net};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use crate::config::{Account, Config};
use crate::cx::{Action, Dialog, Gpu, Route};
use crate::desktop::calls::{self, Call};
use crate::desktop::jump;
use crate::desktop::pad::{self, Act, Button, Pads};
use crate::desktop::toast::Toasts;
use crate::images::Images;
use crate::local::{Copy, Erase};
use crate::pet::Mood;
use crate::playback::{Notice, Playback};
use crate::resolve::Queue;
use crate::session::Change;
use crate::session::{Env, Session};
use crate::task::{Load, Rt};
use crate::taskbar::Taskbar;
use crate::theme;
use crate::tor::Status;
use crate::ui::back::{self, Target};
use crate::ui::dialogs::{DialogState, Step as DialogStep};
use crate::ui::island::{Island, Place as Where};
use crate::ui::login::{Done, Login};
use crate::ui::scroll;
use crate::ui::security;
use crate::ui::settings::auto_quality;
use crate::ui::setup::Setup;
use crate::ui::video::{Place, VideoUi};
use crate::ui::viewer::Viewer;
use crate::ui::widgets::{self as w, labels};
use crate::update::{self, Step, Updater};
use crate::{secrets, system};

#[allow(clippy::large_enum_variant)] // exists once
enum Gate {
    Setup(Box<Setup>),
    Login(Box<Login>),
    Connecting {
        client: Client,
        account: Account,
        load: Load<(User, Vec<Item>)>,
    },
    In(Box<Session>),
}

pub struct App {
    rt: Rt,
    cfg: Config,
    saved: Config,
    saved_at: Instant,
    images: Images,
    gpus: Vec<Gpu>,
    logo: egui::TextureHandle,
    discord: crate::discord::Feed,
    gate: Gate,
    pb: Playback,
    island: Island,
    pet: crate::ui::pet::Companion,
    /// When something was said about a title, for the offer to take it back.
    said_at: Option<f64>,
    /// Pictures of the pets.
    shelf: crate::ui::sprite::Shelf,
    /// The screen that asks for the PIN, while locked.
    locked: Option<Box<security::Screen>>,
    /// Last key, click or movement, for locking when idle.
    last_input: Instant,
    /// Whether the window is kept out of screen captures.
    captured: Option<bool>,
    video: VideoUi,
    place: Place,
    /// Size and position to go back to after picture in picture.
    before_pip: Option<Rect>,
    /// The window went full screen for this video and should leave with it.
    auto_fullscreen: bool,
    dialog: Option<DialogState>,
    /// Photos and books, in front of everything else.
    viewer: Option<Viewer>,
    actions: Vec<Action>,
    media: Option<MediaControls>,
    media_events: Receiver<MediaControlEvent>,
    media_shown: (String, bool, i64),
    updates: Updater,
    /// How the update went that started this process, until somebody can read it.
    updated: Option<bool>,
    frames: u8,
    /// Looks for an update as soon as there is a way to the internet.
    update_due: bool,
    /// Network route the app has adapted to.
    route: u64,
    tor_shown: Status,
    hwnd: *mut c_void,
    /// When the first page appeared; the logo makes way for it.
    opened: Option<f64>,
    /// Since when nobody can see the window.
    hidden_since: Option<Instant>,
    /// The app removes itself, so nothing may be written on exit.
    leaving: bool,
    /// Hidden for long enough that memory was given back.
    asleep: bool,
    taskbar: Taskbar,
    /// Commands from the taskbar and from notifications, until somebody is signed in.
    calls: std::sync::mpsc::Receiver<Call>,
    waiting: Vec<Call>,
    jump: jump::Writer,
    jump_titles: Load<[Vec<Item>; 3]>,
    /// Epoch and account the titles belong to, and when they were asked for.
    jump_for: Option<(u64, String, Instant)>,
    /// Whether there is a PIN, and when that was looked up.
    pin: Option<(Instant, bool)>,
    toasts: Toasts,
    pads: Pads,
    perf: crate::perf::Perf,
    #[cfg(debug_assertions)]
    driver: crate::drive::Driver,
}

fn mini_size(window: Rect) -> egui::Vec2 {
    let width = (window.width() * 0.3).clamp(280.0, 420.0);
    vec2(width, width * 9.0 / 16.0)
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext,
        hwnd: *mut c_void,
        mut cfg: Config,
        updated: Option<bool>,
        call: Option<Call>,
    ) -> std::io::Result<Self> {
        let ctx = cc.egui_ctx.clone();
        #[cfg(target_os = "android")]
        crate::android::attach(&ctx);
        theme::install(&ctx);
        theme::apply(&ctx, cfg.theme);
        if crate::ui::TOUCH {
            crate::ui::touch::install(&ctx);
        }
        system::set_window(hwnd);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_zoom_factor(cfg.ui_scale);
        let rt = Rt::new(ctx.clone())?;
        // Before anything else could use the network.
        gstream_api::net::set_encrypted_only(cfg.security.https_only);
        crate::tor::apply(&rt, &cfg.tor);
        #[cfg(windows)]
        let gpus = cc
            .wgpu_render_state
            .as_ref()
            .map(crate::cx::gpus)
            .unwrap_or_default();
        #[cfg(not(windows))]
        let gpus: Vec<crate::cx::Gpu> = Vec::new();
        for g in &gpus {
            log::info!(
                "GPU: {} (vendor {:04x}, active {})",
                g.name,
                g.vendor,
                g.active
            );
        }
        cfg.player.quality = cfg.quality.unwrap_or_else(|| auto_quality(&gpus));
        let logo = crate::images::decode(include_bytes!("../../../assets/logo-full.png"))
            .unwrap_or_default();
        let logo = ctx.load_texture("logo", logo, egui::TextureOptions::LINEAR);

        let (tx, media_events) = channel();
        let media = MediaControls::new(PlatformConfig {
            display_name: "GStream",
            dbus_name: "gstream",
            hwnd: Some(hwnd),
        })
        .and_then(|mut m| {
            let ctx = ctx.clone();
            m.attach(move |e| {
                let _ = tx.send(e);
                ctx.request_repaint();
            })?;
            Ok(m)
        })
        .map_err(|e| log::warn!("no media keys: {e:?}"))
        .ok();

        let calls = calls::listen(&rt);
        let mut app = Self {
            images: Images::new(rt.clone(), cfg.artwork_mb),
            pb: Playback::new(rt.clone(), hwnd),
            rt,
            update_due: cfg.check_updates,
            saved: cfg.clone(),
            saved_at: Instant::now(),
            cfg,
            gpus,
            logo,
            discord: Default::default(),
            gate: Gate::Login(Box::default()),
            island: Island::default(),
            pet: Default::default(),
            said_at: None,
            shelf: Default::default(),
            locked: crate::lock::has_pin().then(Box::default),
            last_input: Instant::now(),
            captured: None,
            video: VideoUi::default(),
            place: Place::Full,
            before_pip: None,
            auto_fullscreen: false,
            dialog: None,
            viewer: None,
            actions: Vec::new(),
            media,
            media_events,
            media_shown: Default::default(),
            updates: Updater::default(),
            updated,
            frames: 0,
            route: net::epoch(),
            tor_shown: Status::Off,
            hidden_since: None,
            hwnd,
            opened: None,
            asleep: false,
            taskbar: Taskbar::new(hwnd),
            calls,
            waiting: call.into_iter().collect(),
            jump: Default::default(),
            jump_titles: Load::Idle,
            jump_for: None,
            pin: None,
            toasts: Default::default(),
            perf: crate::perf::Perf::new(),
            pads: Default::default(),
            leaving: false,
            #[cfg(debug_assertions)]
            driver: crate::drive::Driver::new(&ctx),
        };
        if app.cfg.setup.is_some() {
            app.gate = Gate::Setup(Box::default());
        } else {
            app.start();
        }
        Ok(app)
    }

    // --- Signing in ---

    /// Signs in with the last account, or asks for one.
    fn start(&mut self) {
        match self.cfg.active {
            Some(i) => self.resume(i),
            None => self.ask_login(None),
        }
    }

    fn lock(&mut self) {
        if self.locked.is_some() || !crate::lock::has_pin() {
            return;
        }
        self.locked = Some(Box::default());
        self.pb.set_paused(true);
        if let Some(h) = &mut self.pb.host {
            h.set_visible(false);
        }
        self.dialog = None;
        self.viewer = None;
        self.island.close();
    }

    /// The lock screen, in place of everything else.
    fn show_lock(&mut self, ui: &mut Ui) {
        let Some(screen) = &mut self.locked else {
            return;
        };
        match screen.show(ui, &self.rt) {
            security::Outcome::Locked => {}
            security::Outcome::Unlocked => {
                self.locked = None;
                self.last_input = Instant::now();
                ui.ctx().request_repaint();
            }
            security::Outcome::Forget => {
                self.rt.spawn(self.revoke());
                for a in &self.cfg.accounts {
                    secrets::delete(&a.key());
                }
                self.cfg.accounts.clear();
                self.cfg.active = None;
                crate::lock::remove();
                self.locked = None;
                self.ask_login(None);
            }
        }
    }

    /// Applies the security choices and locks when it is time.
    fn guard(&mut self, ctx: &egui::Context) {
        let s = self.cfg.security.clone();
        gstream_api::net::set_encrypted_only(s.https_only);
        if self.captured != Some(s.hide_from_capture) {
            self.captured = Some(s.hide_from_capture);
            if !system::hide_from_capture(s.hide_from_capture) && s.hide_from_capture {
                log::warn!("Windows couldn't hide the window from screen capture");
            }
        }
        if self.locked.is_some() {
            return;
        }
        let playing = self.pb.current.is_some() && !self.pb.state.paused;
        if ctx.input(|i| !i.raw.events.is_empty()) || playing {
            self.last_input = Instant::now();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L)) {
            self.lock();
        }
        let hidden = ctx.input(|i| {
            i.viewport().minimized == Some(true) || i.viewport().visible() == Some(false)
        });
        if s.lock_hidden && hidden {
            self.lock();
        }
        if s.idle_minutes > 0 && crate::lock::has_pin() {
            let after = Duration::from_secs(u64::from(s.idle_minutes) * 60);
            match after.checked_sub(self.last_input.elapsed()) {
                Some(left) => ctx.request_repaint_after(left + Duration::from_millis(100)),
                None => self.lock(),
            }
        }
    }

    fn resume(&mut self, index: usize) {
        self.pet = Default::default();
        let Some(account) = self.cfg.accounts.get(index).cloned() else {
            return;
        };
        match secrets::load(&account.key()) {
            Some(token) => self.connect(account, &token),
            None => self.ask_again(account.server, tr("Please sign in again.")),
        }
    }

    fn connect(&mut self, account: Account, token: &str) {
        match Client::new(&account.server, self.cfg.device()) {
            Ok(c) => {
                let client = c.with_session(token, &account.user_id);
                let load = connect(&self.rt, &client);
                self.gate = Gate::Connecting {
                    client,
                    account,
                    load,
                };
            }
            Err(e) => self.ask_login(Some(crate::i18n::error(&e))),
        }
    }

    fn ask_login(&mut self, error: Option<String>) {
        // Nothing of who was signed in stays on the taskbar.
        self.jump.show(jump::menu(false, &[], &[], &[]));
        (self.jump_for, self.jump_titles) = (None, Load::Idle);
        self.pet = Default::default();
        if let Gate::In(s) = &self.gate {
            self.pb.stop(&s.client);
        }
        self.dialog = None;
        self.viewer = None;
        let mut login = Login::default();
        login.error = error;
        self.gate = Gate::Login(Box::new(login));
    }

    /// Straight to the sign-in form of a known server.
    fn ask_again(&mut self, server: String, why: &str) {
        self.ask_login(Some(why.into()));
        if let Gate::Login(l) = &mut self.gate {
            l.server_hint = Some(server);
        }
    }

    fn connecting(&mut self, ui: &mut Ui) {
        let Gate::Connecting {
            client,
            account,
            load,
        } = &mut self.gate
        else {
            return;
        };
        load.poll();
        match load {
            Load::Ready(_) => {
                let Load::Ready((me, views)) = std::mem::take(load) else {
                    return;
                };
                let account = Account {
                    user_name: me.name.clone(),
                    image_tag: me.primary_image_tag.clone(),
                    ..account.clone()
                };
                self.cfg.remember(account);
                self.pb.policy = me.policy.clone();
                self.pb.know(&me.configuration);
                let s = Session::new(client.clone(), me, views, &self.rt);
                self.gate = Gate::In(Box::new(s));
                self.pet.react(Mood::Greet);
                ui.ctx().request_repaint();
            }
            Load::Failed(Error::Unauthorized) => {
                let server = std::mem::take(&mut account.server);
                self.ask_again(server, tr("Your session has ended. Please sign in again."));
            }
            Load::Failed(e) => {
                let mut leave = false;
                let mut retry = false;
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.3);
                    retry = w::failed(ui, e);
                    ui.add_space(8.0);
                    leave = w::pill(
                        ui,
                        icon::ARROWS_LEFT_RIGHT,
                        tr("Choose another server"),
                        false,
                    )
                    .clicked();
                });
                if retry {
                    *load = connect(&self.rt, client);
                }
                if leave {
                    self.cfg.active = None;
                    self.ask_login(None);
                }
            }
            _ => {
                self.splash(ui.painter(), 1.0, 1.0);
                let c = ui.max_rect().center();
                // Fast servers answer before a spinner would be anything but a flicker.
                let id = ui.scope_id().with("connecting");
                let now = ui.input(|i| i.time);
                let since = ui.data_mut(|d| *d.get_temp_mut_or(id, now));
                let left = since + 0.6 - now;
                if left > 0.0 {
                    ui.ctx()
                        .request_repaint_after(Duration::from_secs_f64(left));
                } else {
                    w::spin(ui.painter(), c + vec2(0.0, 110.0), 14.0, theme::muted());
                }
            }
        }
    }

    fn splash(&self, p: &egui::Painter, scale: f32, opacity: f32) {
        let [lw, lh] = self.logo.resolution();
        let size = vec2(200.0 * lw as f32 / lh as f32, 200.0) * scale;
        let c = p.clip_rect().center() - vec2(0.0, 40.0);
        p.image(
            self.logo.id(),
            Rect::from_center_size(c, size),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE.gamma_multiply(opacity),
        );
    }

    /// The first page is already there and working; the start screen fades away above it.
    fn opening(&mut self, ctx: &egui::Context) {
        const TIME: f64 = 0.38;
        let now = ctx.input(|i| i.time);
        let since = *self.opened.get_or_insert(now);
        let t = ((now - since) / TIME) as f32;
        if t >= 1.0 || self.cfg.reduce_motion {
            return;
        }
        let k = theme::ease_out(t);
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("opening"),
        ));
        p.rect_filled(p.clip_rect(), 0.0, theme::alpha(theme::bg(), 1.0 - k));
        self.splash(&p, 1.0 + 0.12 * k, 1.0 - (t * 1.8).min(1.0));
        ctx.request_repaint();
    }

    // --- Window ---

    fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        if on && self.place == Place::Pip {
            self.leave_pip(ctx);
        }
        self.auto_fullscreen &= on;
        #[cfg(target_os = "android")]
        crate::droid::set_fullscreen(on);
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    fn enter_pip(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        self.auto_fullscreen = false;
        let (outer, inner, monitor) = ctx.input(|i| {
            (
                i.viewport().outer_rect,
                i.viewport().inner_rect,
                i.viewport().monitor_size,
            )
        });
        self.before_pip = outer
            .zip(inner)
            .map(|(o, i)| Rect::from_min_size(o.min, i.size()));
        self.place = Place::Pip;
        let size = vec2(480.0, 270.0);
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(240.0, 135.0)));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        if let Some(m) = monitor {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                m.x - size.x - 24.0,
                m.y - size.y - 72.0,
            )));
        }
    }

    fn leave_pip(&mut self, ctx: &egui::Context) {
        self.place = Place::Full;
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(crate::MIN_SIZE.into()));
        if let Some(r) = self.before_pip.take() {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(r.size()));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(r.min));
        }
    }

    // --- Player surface ---

    /// Puts the native video surface below `rect` and leaves a hole for it.
    fn place_video(&mut self, ui: &Ui, rect: Rect) {
        let visible = self
            .pb
            .current
            .as_ref()
            .is_some_and(|c| c.loaded && !c.is_audio());
        let scale = ui.ctx().pixels_per_point();
        #[cfg(not(windows))]
        let video = self.pb.video_output();
        let Some(h) = &mut self.pb.host else { return };
        if visible {
            let r = rect * scale;
            h.place(
                r.left().round() as i32,
                r.top().round() as i32,
                r.width().round() as i32,
                r.height().round() as i32,
            );
        }
        h.set_visible(visible);
        #[cfg(windows)]
        if visible {
            ui.painter().add(Shape::Clear(rect));
        }
        #[cfg(not(windows))]
        if visible && let Some(video) = video {
            ui.painter().add(crate::video_layer::shape(rect, video));
        }
    }

    fn video(&mut self, ui: &mut Ui, session: &Session) {
        let ctx = ui.ctx().clone();
        if self.place != Place::Mini {
            return self.video_in(ui, session);
        }
        let screen = ui.max_rect();
        if crate::ui::TOUCH {
            return self.video_bar(&ctx, session);
        }
        let size = mini_size(screen);
        let rect = Rect::from_min_size(screen.max - size - vec2(24.0, 24.0), size);
        Area::new(Id::unique("mini"))
            .order(Order::Middle)
            .fixed_pos(rect.min)
            .constrain(false)
            .show(&ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let mut ui =
                    ui.new_child(egui::UiBuilder::new().id_salt("mini-video").max_rect(rect));
                self.video_in(&mut ui, session);
            });
    }

    /// The small player of a phone: a bar on the dock with the picture, the title and two
    /// buttons. A tap on it opens the video again.
    fn video_bar(&mut self, ctx: &egui::Context, session: &Session) {
        let bar = crate::ui::island::bar_rect(ctx.content_rect());
        let thumb = crate::ui::island::thumb(bar);
        Area::new(Id::unique("mini"))
            .order(Order::Middle)
            .fixed_pos(bar.min)
            .constrain(false)
            .show(ctx, |ui| {
                let (rect, r) = ui.allocate_exact_size(bar.size(), egui::Sense::click());
                crate::ui::island::card(ui.painter(), rect);
                let mut picture =
                    ui.new_child(egui::UiBuilder::new().id_salt("mini-video").max_rect(thumb));
                picture.set_clip_rect(thumb);
                self.video_in(&mut picture, session);
                let Some(current) = &self.pb.current else {
                    return;
                };
                let (title, sub) = labels(&current.item);
                let p = ui.painter();
                let x = thumb.right() + 12.0;
                let room = rect.right() - 104.0 - x;
                let y = rect.center().y;
                let font = theme::semibold(13.5);
                w::line(p, pos2(x, y - 18.0), &title, font, theme::text(), room);
                let font = theme::regular(12.5);
                w::line(p, pos2(x, y + 2.0), &sub, font, theme::muted(), room);
                let slot = |from_right: f32| {
                    let center = pos2(rect.right() - from_right, y);
                    Rect::from_center_size(center, vec2(44.0, 44.0))
                };
                let mut play =
                    ui.new_child(egui::UiBuilder::new().id_salt("play").max_rect(slot(76.0)));
                crate::ui::now_playing::play_button(&mut play, &mut self.pb, 44.0);
                let mut stop =
                    ui.new_child(egui::UiBuilder::new().id_salt("stop").max_rect(slot(28.0)));
                if w::round(&mut stop, icon::X, tr("Stop"), 44.0, false).clicked() {
                    self.pb.stop(&session.client);
                }
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
                if r.clicked() {
                    self.place = Place::Full;
                }
            });
    }

    fn video_in(&mut self, ui: &mut Ui, session: &Session) {
        let ctx = ui.ctx().clone();
        let fullscreen = is_fullscreen(&ctx);
        let rect = ui.max_rect();
        // Too small to explain what went wrong.
        if self.pb.failure.is_some() {
            match self.place {
                Place::Full => {}
                Place::Mini => self.place = Place::Full,
                Place::Pip => self.leave_pip(&ctx),
            }
        }
        self.place_video(ui, rect);
        let playing = self.pb.current.as_ref().map(|c| c.item.id.clone());
        let mut env = Env {
            rt: &self.rt,
            images: &mut self.images,
            pets: &mut self.shelf,
            cfg: &mut self.cfg,
            gpus: &self.gpus,
            updates: &mut self.updates,
            actions: &mut self.actions,
        };
        let mut cx = session.cx(&mut env, playing.as_deref());
        let mut out = self
            .video
            .show(ui, &mut cx, &mut self.pb, fullscreen, self.place);
        if let Some((text, glyph)) = self.video.flash.take() {
            self.island.flash(text, glyph, ctx.input(|i| i.time));
        }
        if let Some(on) = out.fullscreen {
            self.set_fullscreen(&ctx, on);
        }
        if out.pip {
            match self.place {
                Place::Full => self.enter_pip(&ctx),
                Place::Mini => self.place = Place::Full,
                Place::Pip => self.leave_pip(&ctx),
            }
        }
        if out.leave {
            if self.place == Place::Pip {
                self.leave_pip(&ctx);
            }
            if std::mem::take(&mut self.auto_fullscreen) {
                self.set_fullscreen(&ctx, false);
            }
            self.place = Place::Mini;
            // There is nothing to keep playing.
            out.close |= self.pb.failure.is_some();
        }
        if out.close {
            self.pb.stop(&session.client);
        }
    }

    /// Called whenever playback ended for good.
    fn player_closed(&mut self, ctx: &egui::Context) {
        if self.place == Place::Pip {
            self.leave_pip(ctx);
        }
        self.place = Place::Full;
        if std::mem::take(&mut self.auto_fullscreen) {
            self.set_fullscreen(ctx, false);
        }
    }

    // --- Requests from pages ---

    fn run(&mut self, ctx: &egui::Context, session: &mut Session) {
        for a in std::mem::take(&mut self.actions) {
            // Following a link while a video fills the window shrinks the video.
            if matches!(a, Action::Go(_)) && self.pb.is_video() && self.place == Place::Full {
                self.place = Place::Mini;
            }
            if matches!(
                a,
                Action::Go(_)
                    | Action::SwitchAccount(_)
                    | Action::AddAccount
                    | Action::Setup
                    | Action::SignOut
                    | Action::Dialog(_)
            ) {
                self.island.close();
            }
            match a {
                Action::Go(r) => {
                    if matches!(r, Route::Search) {
                        self.island.open_search();
                    }
                    self.island.on_scroll(f32::MAX);
                    session.go(r);
                }
                Action::Search(text) => {
                    self.island.search = text;
                    self.island.open_search();
                    self.island.on_scroll(f32::MAX);
                    session.go(Route::Search);
                }
                Action::Instead(route) => {
                    self.island.on_scroll(f32::MAX);
                    session.instead(route);
                }
                Action::Request(title, from) => {
                    session.request(&self.rt, &self.cfg, &mut self.island, &title, from);
                }
                Action::ConnectSeerr(address, how, from) => {
                    session.connect_seerr(&self.rt, &mut self.island, &address, how, from);
                }
                Action::Back => {
                    self.island.on_scroll(f32::MAX);
                    session.back();
                }
                Action::Play {
                    item,
                    from_start,
                    shuffle,
                } => match crate::discover::not_yet(&item) {
                    // Whatever Gelato found for it would be something else.
                    Some(_) if item.kind == gstream_api::models::Kind::Episode => {
                        let text = tr("This episode isn't released yet.");
                        self.island.toast(text, icon::CALENDAR_BLANK);
                    }
                    Some(_) => session.go(Route::Find {
                        missing: Some(crate::discover::Missing::NotYet),
                        title: crate::discover::title_of(&item).unwrap_or_default(),
                    }),
                    None => session.play(&self.rt, item, from_start, shuffle),
                },
                Action::PlayQueue { items, index } => {
                    session.play_queue(
                        &self.cfg,
                        &self.rt,
                        &mut self.pb,
                        Queue {
                            items,
                            index,
                            start: 0.0,
                        },
                        false,
                    );
                }
                Action::Enqueue { item, next } => session.enqueue(&self.rt, item, next),
                Action::Mix(item) => session.mix(&self.rt, &item),
                Action::ShuffleAll(from) => session.shuffle_all(&self.rt, from),
                Action::Favorite(item, on) => {
                    session.mark(&self.rt, &item, Change::Favorite(on), None);
                }
                Action::Played(item, on) => {
                    session.mark(&self.rt, &item, Change::Played(on), None);
                }
                Action::Photos { from, slideshow } => {
                    self.viewer = Some(Viewer::photos(from, slideshow, &session.client, &self.rt));
                }
                Action::Read(item) => {
                    self.viewer = Some(Viewer::book(item, &session.client, &self.rt))
                }
                Action::Toast(t) => self.island.toast(t, icon::CHECK_CIRCLE),
                Action::Dialog(d) => {
                    let covered = self.pb.is_video() && self.place != Place::Mini;
                    let long = matches!(
                        d,
                        Dialog::Overview(..)
                            | Dialog::Shortcuts
                            | Dialog::Subtitles(_)
                            | Dialog::Equalizer
                            | Dialog::EditCollection(_)
                            | Dialog::FillCollection(_)
                            | Dialog::Report(_)
                            | Dialog::Stupid
                    );
                    if covered || long {
                        self.dialog = Some(DialogState::new(d));
                    } else {
                        self.island.host(d, false);
                    }
                }
                // Links come from server metadata, and anything but the web could start a program.
                Action::OpenUrl(url) if web_address(&url) || mail_to_developer(&url) => {
                    ctx.open_url(egui::OpenUrl::new_tab(url))
                }
                Action::OpenUrl(_) => {}
                Action::Changed(gone) => session.changed(gone.as_deref()),
                Action::Say {
                    about,
                    genres,
                    opinion,
                    item,
                } => {
                    let key = self.cfg.account_key();
                    session.forget_rating();
                    if let Some(item) = item {
                        session.rate(&self.rt, &self.cfg.discovery, &key, &item, &about, opinion);
                    }
                    self.cfg.discovery.change(&key, |f| match opinion {
                        Some(o) => f.say(about, &genres, o),
                        None => f.forget(&about),
                    });
                    self.said_at = Some(ctx.input(|i| i.time));
                }
                Action::NotSaid => {
                    self.said_at = None;
                    session.forget_rating();
                }
                Action::HideGenre(genre, on) => {
                    session.forget_rating();
                    let key = self.cfg.account_key();
                    self.cfg.discovery.change(&key, |f| {
                        if on {
                            f.hidden_genres.insert(genre);
                        } else {
                            f.hidden_genres.remove(&genre);
                        }
                    });
                    self.said_at = Some(ctx.input(|i| i.time));
                }
                Action::Undo => {
                    let key = self.cfg.account_key();
                    self.cfg.discovery.undo(&key);
                    session.undo_rating(&self.rt);
                    self.said_at = None;
                }
                Action::ApplyPlayer => {
                    self.cfg.player.quality =
                        self.cfg.quality.unwrap_or_else(|| auto_quality(&self.gpus));
                    self.pb.apply_options(&self.cfg);
                }
                Action::SwitchAccount(i) => {
                    self.pb.stop(&session.client);
                    self.cfg.active = Some(i);
                    self.resume(i);
                }
                Action::AddAccount => {
                    self.cfg.active = None;
                    self.pb.stop(&session.client);
                    self.ask_login(None);
                }
                Action::Setup => {
                    self.pb.stop(&session.client);
                    self.cfg.setup = Some(0);
                    self.gate = Gate::Setup(Box::default());
                }
                Action::Lock => self.lock(),
                Action::SignOut => {
                    self.pb.stop(&session.client);
                    if let Some(key) = self
                        .cfg
                        .active
                        .and_then(|i| self.cfg.accounts.get(i))
                        .map(Account::key)
                    {
                        secrets::delete(&key);
                        self.cfg.forget(&key);
                    }
                    let c = session.client.clone();
                    self.rt.spawn(async move { drop(c.logout().await) });
                    self.ask_login(None);
                }
                Action::Erase(kind) => self.erase(ctx, kind, &session.client),
                Action::Configure(c) => {
                    self.pb.know(&c);
                    session.configure(&self.rt, c);
                }
                Action::Me(me) => {
                    self.pb.policy = me.policy.clone();
                    session.me = *me;
                }
                Action::TryNotification => {
                    if !self.toasts.try_out(&self.rt) {
                        let text = tr("Windows didn't show the notification.");
                        self.island.toast(text, icon::WARNING_CIRCLE);
                    }
                }
                Action::CheckServices => session.services.again(),
                Action::CheckUpdates => {
                    self.updates.check(&self.rt, true);
                }
                Action::Restart => self.restart(ctx),
                Action::ToggleFullscreen => self.set_fullscreen(ctx, !is_fullscreen(ctx)),
                Action::ToggleStats => self.video.stats = !self.video.stats,
            }
        }
    }

    // --- Local data ---

    /// Tells the servers that the saved sign-ins are no longer in use.
    fn revoke(&self) -> impl Future<Output = ()> + Send + 'static {
        let clients: Vec<Client> = self
            .cfg
            .accounts
            .iter()
            .filter_map(|a| {
                let token = secrets::load(&a.key())?;
                let c = Client::new(&a.server, self.cfg.device()).ok()?;
                Some(c.with_session(&token, &a.user_id))
            })
            .collect();
        async move {
            let mut all = tokio::task::JoinSet::new();
            for c in clients {
                all.spawn(async move { drop(c.logout().await) });
            }
            while all.join_next().await.is_some() {}
        }
    }

    fn erase(&mut self, ctx: &egui::Context, kind: Erase, client: &Client) {
        if kind != Erase::Data
            && let Err(e) = Copy::detect().remove(kind == Erase::Everything)
        {
            log::warn!("could not start the removal: {e}");
            self.island.toast(
                tr("The removal could not be started. Nothing was deleted."),
                icon::WARNING_CIRCLE,
            );
            return;
        }
        self.pb.stop(client);
        match kind {
            Erase::Data => {
                self.rt.spawn(self.revoke());
                self.images.release();
                self.images.clear_disk();
                Config::reset();
                crate::local::clear_log();
                // Nothing goes past Tor just because of a fresh start.
                let tor = self.cfg.tor.clone();
                self.cfg = Config::load();
                self.cfg.tor = tor;
                self.images.set_limit(self.cfg.artwork_mb);
                self.island = Island::default();
                self.dialog = None;
                self.gate = Gate::Setup(Box::default());
            }
            Erase::App => ctx.send_viewport_cmd(ViewportCommand::Close),
            Erase::Everything => {
                let _ = self.rt.finish(self.revoke());
                self.leaving = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Whether music is open, which goes on with the app out of sight on Android, and whether it
    /// plays or waits.
    #[cfg(target_os = "android")]
    pub(crate) fn music(&self) -> Option<bool> {
        self.pb.is_audio().then_some(!self.pb.state.paused)
    }

    /// What goes on whether or not anything is drawn: playback, the server, the queue.
    pub(crate) fn advance(&mut self, ctx: &egui::Context) {
        self.network();

        self.take_calls(ctx);
        if let Gate::In(_) = &self.gate {
            let gate = std::mem::replace(&mut self.gate, Gate::Login(Box::default()));
            let Gate::In(mut session) = gate else { return };
            self.tick(ctx, &mut session);
            self.desktop(ctx, &mut session);
            self.gate = Gate::In(session);
        } else {
            self.discord.tick(&self.rt, &self.cfg.discord, None);
        }
        self.taskbar.update(self.cfg.taskbar_progress, &self.pb);
        self.guard(ctx);
        self.housekeeping(ctx);
    }

    /// What Back would do with what is open, for the gesture that shows it before it happens.
    fn back_target(&self, ctx: &egui::Context, session: &Session) -> Target {
        let video_covers = self.pb.is_video() && self.place != Place::Mini;
        if self.dialog.is_some()
            || self.viewer.is_some()
            || self.island.is_open()
            || self.pet.is_open()
            || video_covers
            || egui::Popup::is_any_open(ctx)
            || is_fullscreen(ctx)
        {
            Target::Closes
        } else if session.can_go_back() {
            Target::Page
        } else {
            Target::Leaves
        }
    }

    fn keys(&mut self, ctx: &egui::Context, session: &mut Session) {
        if self.dialog.as_ref().is_some_and(|d| !d.is_closing())
            || (self.pb.is_video() && self.place != Place::Mini)
        {
            return;
        }
        if let Some(s) = session.settings() {
            s.finder.keys(ctx);
        }
        let typing = ctx.egui_wants_keyboard_input();
        let focused = ctx.memory(|m| m.focused().is_some());
        let popup = egui::Popup::is_any_open(ctx);
        let pressed = |m: Modifiers, k| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::F) || (!typing && pressed(Modifiers::NONE, Key::Slash))
        {
            self.actions.push(Action::Go(Route::Search));
        }
        let mouse_back = ctx.input(|i| i.pointer.button_pressed(PointerButton::Extra1));
        let escape = !popup && ctx.input(|i| i.key_pressed(Key::Escape));
        if escape && self.island.back() {
            // It only closed what was open.
        } else if escape && is_fullscreen(ctx) {
            self.set_fullscreen(ctx, false);
        } else if mouse_back
            || pressed(Modifiers::ALT, Key::ArrowLeft)
            || (!typing && pressed(Modifiers::NONE, Key::Backspace))
            || (escape && session.can_go_back())
        {
            self.actions.push(Action::Back);
        } else if escape {
            // Back on the first page leaves the app, as Android expects.
            #[cfg(target_os = "android")]
            crate::droid::leave();
        }
        if pressed(Modifiers::COMMAND, Key::H) {
            self.actions.push(Action::Go(Route::Home));
        }
        if pressed(Modifiers::COMMAND, Key::Comma) {
            self.actions.push(Action::Go(Route::Settings));
        }
        if pressed(Modifiers::NONE, Key::F11) {
            self.set_fullscreen(ctx, !is_fullscreen(ctx));
        }
        if self.pb.current.is_some() && !typing && !focused && pressed(Modifiers::NONE, Key::Space)
        {
            self.pb.set_paused(!self.pb.state.paused);
        }
    }

    // --- System media controls ---

    fn media(&mut self, client: &Client) {
        while let Ok(e) = self.media_events.try_recv() {
            if self.locked.is_some() {
                continue;
            }
            let position = self.pb.state.position;
            let sign = |d| {
                if d == SeekDirection::Forward {
                    1.0
                } else {
                    -1.0
                }
            };
            self.pb.attended();
            match e {
                MediaControlEvent::Play => self.pb.set_paused(false),
                MediaControlEvent::Pause => self.pb.set_paused(true),
                MediaControlEvent::Toggle => self.pb.set_paused(!self.pb.state.paused),
                MediaControlEvent::Next => self.pb.next(client, &self.cfg),
                MediaControlEvent::Previous => self.pb.previous(client, &self.cfg),
                MediaControlEvent::Stop => self.pb.stop(client),
                MediaControlEvent::Seek(d) => self.pb.seek(position + 10.0 * sign(d)),
                MediaControlEvent::SeekBy(d, by) => {
                    self.pb.seek(position + by.as_secs_f64() * sign(d))
                }
                MediaControlEvent::SetPosition(p) => self.pb.seek(p.0.as_secs_f64()),
                _ => {}
            }
        }
        let Some(m) = &mut self.media else { return };
        let Some(c) = self.pb.current.as_ref().filter(|c| c.loaded) else {
            if !self.media_shown.0.is_empty() && self.pb.current.is_none() {
                self.media_shown = Default::default();
                let _ = m.set_playback(MediaPlayback::Stopped);
            }
            return;
        };
        let state = &self.pb.state;
        if self.media_shown.0 != c.item.id {
            let (mut title, mut sub) = labels(&c.item);
            if !self.cfg.show_titles {
                (title, sub) = ("GStream".into(), String::new());
            }
            let cover = c
                .item
                .poster()
                // Windows would fetch it on its own, past Tor.
                .filter(|_| self.cfg.show_titles && !self.cfg.tor.enabled)
                .map(|i| format!("{}{}", client.base(), i.path(400)));
            let duration = self.pb.duration();
            // Android gets the cover as a file, through the same way to the network as the app.
            #[cfg(target_os = "android")]
            {
                crate::droid::media_item(&c.item.id, self.pb.is_audio());
                if let Some(image) = c.item.poster().filter(|_| self.cfg.show_titles) {
                    let (client, id) = (client.clone(), c.item.id.clone());
                    self.rt.spawn(async move {
                        if let Ok(picture) = client.bytes(&image.path(480)).await {
                            crate::droid::media_art(&id, &picture);
                        }
                    });
                }
            }
            let _ = m.set_metadata(MediaMetadata {
                title: Some(&title),
                artist: Some(&sub),
                album: self.cfg.show_titles.then_some(c.item.album.as_str()),
                cover_url: cover.as_deref(),
                duration: (duration > 0.0).then(|| Duration::from_secs_f64(duration)),
            });
        }
        // Windows interpolates, so an update every few seconds is plenty.
        let shown = (
            c.item.id.clone(),
            state.paused,
            (state.position / 5.0) as i64,
        );
        if self.media_shown != shown {
            let progress = Some(MediaPosition(Duration::from_secs_f64(
                state.position.max(0.0),
            )));
            let _ = m.set_playback(if state.paused {
                MediaPlayback::Paused { progress }
            } else {
                MediaPlayback::Playing { progress }
            });
            self.media_shown = shown;
        }
    }

    // --- Network ---

    /// Follows the Tor switch and whatever happens to the connection.
    fn network(&mut self) {
        crate::tor::apply(&self.rt, &self.cfg.tor);
        let status = crate::tor::status();
        if let Status::GaveUp(_) = status {
            self.cfg.tor.enabled = false;
            crate::tor::apply(&self.rt, &self.cfg.tor);
            self.tor_shown = Status::Off;
            self.island.toast(
                tr("Tor didn't work, so Tor mode is off now and GStream connects directly."),
                icon::SHIELD_WARNING,
            );
        } else if status != self.tor_shown {
            match (self.tor_shown, status) {
                (Status::Connected(_), Status::Connected(_)) => {}
                (Status::Checking, Status::Connected(_)) => self
                    .island
                    .toast(tr("Connected through Tor"), icon::SHIELD_CHECK),
                (Status::Connected(_), Status::Off) => {
                    self.island.toast(tr("Tor mode is off"), icon::SHIELD_SLASH)
                }
                (Status::Blocked(_), _) => {}
                (_, Status::Blocked(_)) => self.island.toast(
                    tr("Tor doesn't work right now. Everything is blocked until it does."),
                    icon::SHIELD_WARNING,
                ),
                _ => {}
            }
            self.tor_shown = status;
        }
        let route = net::epoch();
        let open = net::route() != net::Route::Closed;
        if route != self.route {
            self.route = route;
            // Also what Windows shows, as its picture depends on the route.
            self.media_shown = Default::default();
            if let Gate::In(s) = &mut self.gate {
                self.pb.rerouted(&s.client, &self.cfg);
                if open {
                    s.changed(None);
                }
            }
            if open {
                self.images.retry();
            }
        }
        if open && std::mem::take(&mut self.update_due) {
            self.updates.check(&self.rt, false);
        }
    }

    #[cfg(debug_assertions)]
    fn feed_script(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if log::log_enabled!(log::Level::Trace) {
            for c in ctx.repaint_causes() {
                log::trace!("repaint {c}");
            }
        }
        self.driver.feed(input);
    }

    // --- The Windows desktop ---

    /// Commands from outside, the taskbar's menu and notifications. Call while signed in, also
    /// while minimized.
    fn desktop(&mut self, ctx: &egui::Context, session: &mut Session) {
        let front = ctx.input(|i| i.viewport().focused) != Some(false)
            && ctx.input(|i| i.viewport().minimized) != Some(true);
        if session.library_changed() {
            self.toasts.library_changed();
        }
        self.toasts.tick(
            &self.rt,
            &session.client,
            &mut self.cfg,
            &session.me.id,
            front,
        );
        self.jump_list(session);
        if self.locked.is_some() {
            return;
        }
        for call in std::mem::take(&mut self.waiting) {
            match call {
                Call::Show => {}
                Call::Resume => session.resume_last(&self.rt),
                Call::Favorites => self.actions.push(Action::Go(Route::Favorites)),
                Call::Search => self.actions.push(Action::Go(Route::Search)),
                Call::Open(id) => {
                    let item = Item {
                        id,
                        ..Default::default()
                    };
                    self.actions.push(Action::Go(Route::Detail(item)));
                }
            }
        }
    }

    /// Takes commands and brings the window to the front for them, signed in or not.
    fn take_calls(&mut self, ctx: &egui::Context) {
        let new: Vec<Call> = self
            .calls
            .try_iter()
            .chain(self.toasts.clicked.try_iter())
            .collect();
        if new.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.waiting.extend(new);
    }

    fn jump_list(&mut self, session: &Session) {
        const REST: Duration = Duration::from_secs(60);
        let account = self.cfg.account_key();
        // Whoever locks GStream doesn't want its titles beside the lock. Asked every few seconds, as
        // a PIN can be set at any time.
        if self
            .pin
            .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(5))
        {
            self.pin = Some((Instant::now(), crate::lock::has_pin()));
        }
        let open = self.pin.is_some_and(|(_, pin)| !pin);
        let titles = self.cfg.desktop.jump_titles && self.cfg.show_titles && open;
        if !titles {
            if self.jump_for.take().is_some() || self.jump.is_new() {
                self.jump.show(jump::menu(false, &[], &[], &[]));
            }
            return;
        }
        let due = match &self.jump_for {
            Some((epoch, who, at)) => {
                *who != account || (*epoch != session.epoch() && at.elapsed() > REST)
            }
            None => true,
        };
        if due && !self.jump_titles.is_pending() {
            if self
                .jump_for
                .as_ref()
                .is_some_and(|(_, who, _)| *who != account)
            {
                // Nothing of somebody else stays while the new list is on its way.
                self.jump.show(jump::menu(false, &[], &[], &[]));
            }
            self.jump_for = Some((session.epoch(), account, Instant::now()));
            let c = session.client.clone();
            self.jump_titles = self.rt.fetch(async move { c.lately().await });
        }
        if let Some(Ok([resume, recent, favorites])) = self.jump_titles.take() {
            self.jump
                .show(jump::menu(true, &resume, &recent, &favorites));
        }
    }

    /// Buttons that no key stands for.
    fn pad_buttons(&mut self, act: Act) {
        let volume = match act {
            Act::Press(Button::Quieter) => -5.0,
            Act::Press(Button::Louder) => 5.0,
            Act::Press(Button::Play) if self.pb.current.is_some() && !self.pb.is_video() => {
                self.pb.set_paused(!self.pb.state.paused);
                return;
            }
            _ => return,
        };
        if self.pb.current.is_some() {
            let v = (self.pb.state.volume + volume).clamp(0.0, 100.0);
            self.pb.set_volume(&mut self.cfg, v);
        }
    }

    // --- One frame while signed in ---

    /// Everything that must go on while the window is minimized or covered.
    fn tick(&mut self, ctx: &egui::Context, session: &mut Session) {
        let now = ctx.input(|i| i.time);
        let was_playing = self.pb.current.is_some();
        for n in self.pb.tick(&session.client, &mut self.cfg) {
            match n {
                Notice::Error(e) => self.island.toast(e, icon::WARNING_CIRCLE),
                Notice::Info(t) => self.island.toast(t, icon::INFO),
                Notice::Closed => self.player_closed(ctx),
                // The report needs a moment to arrive before pages reload.
                Notice::Progressed => session.refresh_soon(now, 1.0),
                Notice::Ended => {
                    let (c, entry) = (session.client.clone(), session.sync.entry());
                    self.rt
                        .spawn(async move { drop(c.sync_skip(true, &entry).await) });
                }
                Notice::Loaded => {
                    session.sync.on_loaded(&self.rt, &session.client, &self.pb);
                    self.video.reset();
                    self.video.wake(now);
                }
            }
        }
        session.tick(
            now,
            &self.rt,
            &mut self.cfg,
            &mut self.pb,
            &mut self.island,
            &mut self.actions,
        );
        self.media(&session.client);
        // Nothing starts behind the lock, not even from another device.
        if self.locked.is_some() && self.pb.current.is_some() && !self.pb.state.paused {
            self.pb.set_paused(true);
        }
        let player = self.locked.is_none().then_some((&session.client, &self.pb));
        self.discord.tick(&self.rt, &self.cfg.discord, player);
        if !was_playing && self.pb.is_video() {
            self.place = Place::Full;
            self.video.wake(now);
            if self.cfg.start_fullscreen && !is_fullscreen(ctx) {
                self.set_fullscreen(ctx, true);
                self.auto_fullscreen = true;
            }
        }
        if self.pb.current.is_some() {
            // Keeps progress reports and segment skipping going.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn signed_in(&mut self, ui: &mut Ui, session: &mut Session) {
        let ctx = ui.ctx().clone();
        if let Some(v) = &mut self.viewer {
            if let Some(h) = &mut self.pb.host {
                h.set_visible(false);
            }
            let mut env = Env {
                rt: &self.rt,
                images: &mut self.images,
                pets: &mut self.shelf,
                cfg: &mut self.cfg,
                gpus: &self.gpus,
                updates: &mut self.updates,
                actions: &mut self.actions,
            };
            let mut cx = session.cx(&mut env, None);
            if !v.show(ui, &mut cx) {
                // "Continue reading" and progress bars follow.
                cx.act(Action::Changed(None));
                self.viewer = None;
                if is_fullscreen(&ctx) {
                    self.set_fullscreen(&ctx, false);
                }
            }
            self.run(&ctx, session);
            return;
        }
        let drawn = self.place != Place::Pip
            && self.dialog.is_none()
            && (!self.pb.is_video() || self.place == Place::Mini || self.cfg.pet.during_video);
        self.pet.keys(&ctx, &self.cfg.pet, drawn);
        self.keys(&ctx, session);
        back::set_target(&ctx, self.back_target(&ctx, session));
        let dragged = crate::ui::touch::scrolled(&ctx);
        if dragged != 0.0 && session.is_search() {
            // Somebody who scrolls through results is done typing: the keyboard makes room.
            ctx.memory_mut(|m| m.surrender_focus(crate::ui::island::search_id()));
        }
        self.island
            .on_scroll(ctx.input(|i| i.smooth_scroll_delta().y) + dragged);

        let video = self.pb.is_video();
        let covered = video && self.place != Place::Mini;
        let bottom = if crate::ui::TOUCH {
            let music = self.pb.is_audio() && !session.is_now_playing();
            let bar = music || (video && !covered);
            crate::ui::island::covered(bar)
        } else if video && !covered {
            mini_size(ui.max_rect()).y
        } else {
            0.0
        };
        w::set_covered(&ctx, bottom);
        if !covered {
            ui.painter().rect_filled(ui.max_rect(), 0.0, theme::bg());
            if crate::ui::cute::on() {
                crate::ui::cute::backdrop(ui.painter(), ui.max_rect());
            }
            let mut env = Env {
                rt: &self.rt,
                images: &mut self.images,
                pets: &mut self.shelf,
                cfg: &mut self.cfg,
                gpus: &self.gpus,
                updates: &mut self.updates,
                actions: &mut self.actions,
            };
            theme::set_back_button(session.has_back_button());
            session.show(ui, &mut env, &mut self.pb, &self.island.search);
            // Content fades out under the island, which is at the bottom where a thumb is.
            let page = ui.max_rect();
            let fade = [Color32::from_black_alpha(190), Color32::TRANSPARENT];
            let (area, from) = if crate::ui::TOUCH {
                let height = crate::ui::island::covered(false) + 24.0;
                let min = pos2(page.left(), page.bottom() - height);
                (Rect::from_min_max(min, page.max), egui::Direction::BottomUp)
            } else {
                let area = Rect::from_min_size(page.min, vec2(page.width(), 84.0));
                (area, egui::Direction::TopDown)
            };
            ui.painter().add(Shape::gradient_rect(area, from, fade));
        }
        if video {
            self.video(ui, session);
        } else if let Some(h) = &mut self.pb.host {
            h.set_visible(false);
        }
        if session.is_resolving() && !video {
            w::spin(ui.painter(), ui.max_rect().center(), 20.0, theme::text());
        }

        let playing = self.pb.current.as_ref().map(|c| c.item.id.clone());
        let mut env = Env {
            rt: &self.rt,
            images: &mut self.images,
            pets: &mut self.shelf,
            cfg: &mut self.cfg,
            gpus: &self.gpus,
            updates: &mut self.updates,
            actions: &mut self.actions,
        };
        let mut cx = session.cx(&mut env, playing.as_deref());
        if self.place != Place::Pip {
            let place = Where {
                section: session.section(),
                back_button: session.has_back_button(),
                player_page: session.is_now_playing(),
                title: session.title(),
                tab: session.tab(),
                searching: session.is_search(),
                video: covered,
                can_go_back: session.can_go_back(),
            };
            self.island
                .show(&ctx, &mut cx, &mut self.pb, &session.sync, &place);
        }
        // Out of the way of dialogs, small windows and, unless wanted, of videos.
        // Asked again: the keys above may have changed the page.
        if self.place != Place::Pip
            && self.dialog.is_none()
            && (!covered || cx.cfg.pet.during_video)
        {
            let screen = ctx.content_rect();
            let area =
                Rect::from_min_max(screen.min + vec2(8.0, 80.0), screen.max - vec2(8.0, 8.0));
            let scene = crate::ui::pet::Scene {
                area,
                tip: session.tip(),
                page: session.title(),
            };
            self.pet.show(&ctx, &mut cx, &mut self.pb, &scene);
        }
        if !covered && self.place != Place::Pip && self.dialog.is_none() {
            crate::ui::update::notice(&ctx, &mut cx);
            if session.is_home() && self.said_at.is_none() {
                crate::ui::offer::show(&ctx, &mut cx);
            }
            crate::ui::taste::undo(&ctx, &mut cx, &mut self.said_at);
        }
        if let Some(d) = &mut self.dialog {
            match d.show(&ctx, &mut cx, &mut self.pb, &session.sync) {
                DialogStep::Open => {}
                DialogStep::Close => self.dialog = None,
                DialogStep::Done { message, close } => {
                    if !message.is_empty() {
                        self.island.toast(message, icon::CHECK_CIRCLE);
                    }
                    if close {
                        d.close();
                    }
                }
            }
        }
        self.run(&ctx, session);
        crate::ui::poring::farewell(&ctx);
        crate::ui::cute::bursts(&ctx, self.cfg.reduce_motion);
        self.opening(&ctx);
    }

    /// Gives back what isn't needed right now. Uses real time, egui's clock stops while hidden.
    fn save_resources(&mut self, ctx: &egui::Context) {
        const SLEEP_AFTER: Duration = Duration::from_secs(8);
        let mut again: Option<Duration> = self.pb.rest();
        if ctx.input(|i| i.viewport().visible()) == Some(false) {
            let since = self.hidden_since.get_or_insert_with(Instant::now).elapsed();
            if !self.asleep && since >= SLEEP_AFTER {
                self.asleep = true;
                log::debug!("hidden, releasing textures");
                self.images.release();
                self.shelf.release();
                crate::ui::poring::release(ctx);
                // Textures are freed by painting, so paint one last, empty frame.
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            } else if !self.asleep {
                let left = SLEEP_AFTER - since;
                again = Some(again.map_or(left, |a| a.min(left)));
            }
            system::efficiency(self.asleep && self.pb.current.is_none());
        } else {
            self.hidden_since = None;
            self.asleep = false;
            system::efficiency(false);
            if let Some(s) = self.images.trim(ctx.input(|i| i.time)) {
                let s = Duration::from_secs_f64(s);
                again = Some(again.map_or(s, |a| a.min(s)));
            }
        }
        if let Some(d) = again {
            ctx.request_repaint_after(d + Duration::from_millis(50));
        }
    }

    fn housekeeping(&mut self, ctx: &egui::Context) {
        self.save_resources(ctx);
        self.look_after_updates(ctx);
        if (ctx.zoom_factor() - self.cfg.ui_scale).abs() > 0.001 {
            ctx.set_zoom_factor(self.cfg.ui_scale);
        }
        if self.cfg != self.saved {
            if self.saved_at.elapsed() > Duration::from_secs(1) {
                self.save();
            } else {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }

    fn look_after_updates(&mut self, ctx: &egui::Context) {
        if self.updates.poll() {
            let asked = std::mem::take(&mut self.updates.asked);
            let new = self.updates.available().map(|r| r.version.clone());
            let failed = self.updates.error.is_some();
            match new {
                // The notification with its button shows up by itself.
                Some(_) if !failed => {
                    self.pet.react(Mood::Talk);
                    let front = ctx.input(|i| i.viewport().focused) != Some(false);
                    let version = new.clone().unwrap_or_default();
                    self.toasts
                        .update_ready(&self.rt, &self.cfg, &version, front);
                    if self.cfg.prepare_updates && self.updates.obstacle().is_none() {
                        self.updates.prepare(&self.rt);
                    }
                }
                _ if !asked => {}
                _ if failed => self
                    .island
                    .toast(tr("Couldn't reach GitHub"), icon::WARNING_CIRCLE),
                _ => self
                    .island
                    .toast(tr("You have the latest version"), icon::CHECK_CIRCLE),
            }
        }
        if self.updates.step() == Step::Ready && std::mem::take(&mut self.updates.restart) {
            if self.pb.current.is_none() {
                self.restart(ctx);
            } else {
                self.island.toast(
                    tr("The update is ready. Restart GStream in Settings › Updates."),
                    icon::CHECK_CIRCLE,
                );
            }
        }
    }

    fn after_update(&mut self, ctx: &egui::Context) {
        /// By then the window has really shown something.
        const SURE: u8 = 3;
        if self.updated.is_none() {
            return;
        }
        if self.frames < SURE {
            self.frames += 1;
            if self.frames == SURE {
                update::works(self.updated == Some(true));
            }
            ctx.request_repaint();
        } else if matches!(self.gate, Gate::In(_)) {
            let (text, glyph) = if self.updated.take() == Some(true) {
                let version = [("version", &update::VERSION as &dyn std::fmt::Display)];
                (
                    tr_with("GStream was updated to {version}", &version),
                    icon::CHECK_CIRCLE,
                )
            } else {
                (
                    tr("The update didn't work, so the version from before is back.").to_owned(),
                    icon::WARNING_CIRCLE,
                )
            };
            self.island.toast(text, glyph);
        }
    }

    fn restart(&mut self, ctx: &egui::Context) {
        if self.updates.hand_over() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn save(&mut self) {
        if self.cfg != self.saved {
            self.cfg.save();
            self.saved = self.cfg.clone();
        }
        self.saved_at = Instant::now();
    }
}

/// The one mail address GStream itself opens, for problem reports.
fn mail_to_developer(url: &str) -> bool {
    url.strip_prefix("mailto:")
        .and_then(|u| u.strip_prefix(crate::ui::report::MAIL))
        .is_some_and(|rest| rest.starts_with('?'))
}

fn is_fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

fn connect(rt: &Rt, client: &Client) -> Load<(User, Vec<Item>)> {
    let c = client.clone();
    rt.load(async move { tokio::try_join!(c.me(), c.views()) })
}

impl eframe::App for App {
    /// Transparent on Windows: wherever nothing is painted, the video surface below shows.
    /// Elsewhere the video is drawn into the frame itself.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        if cfg!(windows) {
            [0.0; 4]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        #[cfg(target_os = "android")]
        crate::android::input(ctx, input);
        self.pads
            .set_active(self.cfg.desktop.controller && input.focused, ctx);
        let acts = self.pads.take();
        if !acts.is_empty() && self.locked.is_none() {
            let at = pad::Place {
                video: self.pb.is_video() && self.place == Place::Full,
                focused: ctx.memory(|m| m.focused().is_some()),
            };
            if at.video {
                self.video.wake(ctx.input(|i| i.time));
            }
            for act in acts {
                input.events.extend(pad::events(act, at));
                self.pad_buttons(act);
            }
        }
        #[cfg(debug_assertions)]
        self.feed_script(ctx, input);
        scroll::wheel(input, self.cfg.scroll_speed);
        if crate::ui::TOUCH {
            crate::ui::touch::prepare(ctx, input);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.advance(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let built = Instant::now();
        if crate::ui::TOUCH {
            crate::ui::touch::begin(ui.ctx());
        }
        // Phones: keep out from under the status bar, navigation bar, cutout and keyboard. egui's
        // root `Ui` covers all of the screen, so the app takes only the safe part of it.
        let (all, safe) = (ui.max_rect(), ui.ctx().content_rect());
        if safe == all {
            self.draw(ui);
        } else {
            ui.painter().rect_filled(all, 0.0, theme::bg());
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(safe));
            inner.set_clip_rect(safe);
            self.draw(&mut inner);
        }
        #[cfg(target_os = "android")]
        crate::android::output(ui.ctx());
        (self.perf).frame(ui.ctx(), built.elapsed(), frame.info().cpu_usage);
    }
    #[cfg(not(windows))]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.close();
    }

    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.close();
    }
}

impl App {
    fn draw(&mut self, ui: &mut Ui) {
        if self.asleep {
            ui.painter().rect_filled(ui.max_rect(), 0.0, theme::bg());
            return;
        }
        let ctx = ui.ctx().clone();
        // Signed out, there is nothing to go back to but in the steps of the setup.
        let in_setup = matches!(self.gate, Gate::Setup(_)) && self.cfg.setup.is_some_and(|s| s > 0);
        back::set_target(
            &ctx,
            if in_setup {
                Target::Closes
            } else {
                Target::Leaves
            },
        );
        if self.locked.is_none() && !matches!(self.gate, Gate::In(_)) {
            crate::ui::tor::corner(&ctx, &mut self.cfg.tor);
        }
        crate::i18n::set(self.cfg.language);
        crate::stupid::set(self.cfg.stupid);
        if theme::current() != self.cfg.theme {
            theme::apply(&ctx, self.cfg.theme);
        }
        crate::ui::cute::set(self.cfg.cat_effects);
        self.after_update(&ctx);
        crate::ui::motion::set_still(&ctx, self.cfg.reduce_motion);
        w::set_card_size(self.cfg.card_size);
        scroll::apply(&ctx, self.cfg.scroll_speed);
        self.images.begin_frame(ctx.input(|i| i.time));
        if self.locked.is_some() {
            if let Some(h) = &mut self.pb.host {
                h.set_visible(false);
            }
            self.show_lock(ui);
            return;
        }
        // Taken out so that the session and the rest of the app can be borrowed side by side.
        let mut gate = std::mem::replace(&mut self.gate, Gate::Login(Box::default()));
        match &mut gate {
            Gate::In(session) => {
                let user = session.client.clone();
                self.gate = Gate::Connecting {
                    client: user,
                    account: Account::default(),
                    load: Load::Idle,
                };
                self.signed_in(ui, session);
                // `run` may have moved on to another account or the sign-in page.
                if matches!(
                    self.gate,
                    Gate::Connecting {
                        load: Load::Idle,
                        ..
                    }
                ) {
                    self.gate = gate;
                }
            }
            Gate::Setup(setup) => {
                ui.painter().rect_filled(ui.max_rect(), 0.0, theme::bg());
                if setup.show(ui, &self.rt, &mut self.cfg, &self.logo) {
                    self.start();
                } else {
                    self.gate = gate;
                }
            }
            Gate::Login(login) => {
                ui.painter().rect_filled(ui.max_rect(), 0.0, theme::bg());
                match login.show(ui, &self.rt, &self.cfg, &self.logo) {
                    Some(Done::SignedIn { account, token }) => {
                        if !secrets::store(&account.key(), &token) {
                            log::warn!(
                                "the credential store refused the token; sign-in lasts until the app closes"
                            );
                        }
                        self.connect(account, &token);
                    }
                    Some(Done::Resume(i)) => {
                        self.cfg.active = Some(i);
                        self.resume(i);
                    }
                    None => self.gate = gate,
                }
            }
            Gate::Connecting { .. } => {
                self.gate = gate;
                ui.painter().rect_filled(ui.max_rect(), 0.0, theme::bg());
                self.connecting(ui);
            }
        }
    }

    fn close(&mut self) {
        // The window goes first, the last requests may take a moment.
        system::animate_window(self.hwnd, !self.cfg.reduce_motion);
        system::hide_window(self.hwnd);
        if !self.leaving {
            self.save();
        }
        // What was playing must not stay on the profile.
        let _ = self.rt.finish(self.discord.close());
        if let Gate::In(s) = &self.gate {
            if s.sync.active() {
                let _ = self.rt.finish(s.client.sync_command("Leave"));
            }
            self.pb.shutdown(&s.client);
        }
        self.media = None;
        if self.cfg.security.sign_out_on_exit && !self.leaving {
            let sessions = self.revoke();
            let _ = self.rt.finish(sessions);
            for a in &self.cfg.accounts {
                secrets::delete(&a.key());
            }
        }
        if self.cfg.security.clear_on_exit && !self.leaving {
            self.images.release();
            self.images.clear_disk();
            crate::local::clear_log();
        }
    }
}

fn web_address(url: &str) -> bool {
    ["http://", "https://"].iter().any(|s| {
        url.get(..s.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(s))
    })
}

#[cfg(test)]
mod link_tests {
    #[test]
    fn only_web_addresses_are_opened() {
        assert!(super::web_address("HTTPS://example.org/a"));
        for url in [
            "file:///C:/a.exe",
            "C:\\a.exe",
            "ms-msdt:x",
            "\\\\host\\a",
            "http:",
            "",
        ] {
            assert!(!super::web_address(url), "{url}");
        }
    }
}
