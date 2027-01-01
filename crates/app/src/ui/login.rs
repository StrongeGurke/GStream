//! Finding a server and signing in.

use crate::i18n::{tr, tr_with};
use std::time::Duration;

use eframe::egui::{self, Color32, Key, Rect, RichText, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::models::{AuthResult, QuickConnect, ServerInfo, User};
use gstream_api::{Client, Discovered, Error, discover, probe};

use super::symbol;
use super::widgets::{self as w, chip, input, pill, spin};
use crate::config::{Account, Config};
use crate::task::{Load, Rt};
use crate::theme::{self, display, regular, semibold};

pub enum Done {
    /// Fresh credentials.
    SignedIn { account: Account, token: String },
    /// A known account was picked.
    Resume(usize),
}

#[derive(Default)]
pub struct Login {
    address: String,
    discovered: Load<Vec<Discovered>>,
    /// Network route that `discovered` belongs to.
    route: u64,
    probing: Load<(String, ServerInfo)>,
    server: Option<Server>,
    pub error: Option<String>,
    /// Server to go to right away, e.g. after a session has expired.
    pub server_hint: Option<String>,
    /// The page around the form has a title already.
    pub untitled: bool,
}

struct Server {
    client: Client,
    info: ServerInfo,
    users: Load<Vec<User>>,
    quick_enabled: Load<bool>,
    name: String,
    password: String,
    auth: Load<AuthResult>,
    quick: Option<Quick>,
}

struct Quick {
    code: Load<QuickConnect>,
    auth: Load<AuthResult>,
}

impl Login {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rt: &Rt,
        cfg: &Config,
        logo: &egui::TextureHandle,
    ) -> Option<Done> {
        let rect = ui.max_rect();
        let width = 400.0f32.min(rect.width() - 40.0);
        let mut done = None;
        let scrolled = egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((rect.height() * 0.09).max(20.0));
                    let [lw, lh] = logo.resolution();
                    let h = (rect.height() * 0.27).clamp(130.0, 230.0);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(h * lw as f32 / lh as f32, h), Sense::hover());
                    ui.painter().image(
                        logo.id(),
                        r,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.add_space(10.0);
                    let left = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(vec2(width, 0.0), left, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 10.0;
                        done = self.form(ui, rt, cfg, width);
                    });
                    // Room below the Tor switch, which floats at the bottom of a phone.
                    let tor = super::phone(rect.width(), 600.0);
                    ui.add_space(if tor { 90.0 } else { 40.0 });
                });
            });
        super::touch::page(ui, &scrolled);
        done
    }

    /// Address, sign-in and errors, without the page around them.
    pub fn form(&mut self, ui: &mut Ui, rt: &Rt, cfg: &Config, width: f32) -> Option<Done> {
        if let Some(address) = self.server_hint.take() {
            let why = self.error.take();
            self.connect(rt, cfg, address);
            self.error = why;
        }
        let done = if self.server.is_some() {
            self.sign_in(ui, rt, width)
        } else {
            self.pick_server(ui, rt, cfg, width)
        };
        if let Some(e) = &self.error {
            ui.add_space(6.0);
            w::wrapped(ui, e, regular(13.5), theme::red());
        }
        done
    }

    fn pick_server(&mut self, ui: &mut Ui, rt: &Rt, cfg: &Config, width: f32) -> Option<Done> {
        let route = gstream_api::net::epoch();
        if self.discovered.is_idle() || self.route != route {
            self.route = route;
            self.discovered = rt.load(async { Ok(discover(Duration::from_secs(3)).await) });
        }
        self.discovered.poll();
        let mut done = None;

        if !cfg.accounts.is_empty() {
            ui.label(RichText::new(tr("Welcome back")).font(display(24.0)));
            for (i, a) in cfg.accounts.iter().enumerate() {
                if tile(ui, icon::USER_CIRCLE, &a.user_name, &a.server_name, width) {
                    done = Some(Done::Resume(i));
                }
            }
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Or connect to another server")).color(theme::muted()));
        } else if !self.untitled {
            ui.label(RichText::new(tr("Connect to your server")).font(display(24.0)));
        }

        let edit = input(
            ui,
            "server",
            &mut self.address,
            tr("jellyfin.example.com or 192.168.1.10"),
            false,
            width,
        );
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if self.probing.is_pending() {
            busy(ui);
        } else if (pill(ui, icon::ARROW_RIGHT, tr("Connect"), true).clicked() || enter)
            && !self.address.trim().is_empty()
        {
            self.connect(rt, cfg, self.address.clone());
        }
        match self.probing.take() {
            Some(Ok((base, info))) => match Client::new(&base, cfg.device()) {
                Ok(client) => {
                    let (a, b) = (client.clone(), client.clone());
                    self.server = Some(Server {
                        info,
                        users: rt.load(async move { a.public_users().await }),
                        quick_enabled: rt.load(async move { b.quick_connect_enabled().await }),
                        client,
                        name: String::new(),
                        password: String::new(),
                        auth: Load::Idle,
                        quick: None,
                    });
                }
                Err(e) => self.error = Some(crate::i18n::error(&e)),
            },
            Some(Err(e)) => self.error = Some(crate::i18n::error(&e)),
            None => {}
        }

        if let Some(list) = self.discovered.ready().filter(|l| !l.is_empty()) {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Found on your network")).color(theme::muted()));
            let mut pick = None;
            for d in list {
                if tile(ui, icon::HARD_DRIVES, &d.name, &d.address, width) {
                    pick = Some(d.address.clone());
                }
            }
            if let Some(address) = pick {
                self.address.clone_from(&address);
                self.connect(rt, cfg, address);
            }
        }
        done
    }

    fn connect(&mut self, rt: &Rt, cfg: &Config, address: String) {
        self.error = None;
        let device = cfg.device();
        self.probing = rt.load(async move { probe(&address, device).await });
    }

    fn sign_in(&mut self, ui: &mut Ui, rt: &Rt, width: f32) -> Option<Done> {
        let s = self.server.as_mut()?;
        s.users.poll();
        s.quick_enabled.poll();
        ui.label(RichText::new(&s.info.server_name).font(display(24.0)));
        ui.label(
            RichText::new(tr_with(
                "Jellyfin {version}",
                &[("version", &s.info.version)],
            ))
            .font(regular(12.5))
            .color(theme::faint()),
        );

        let mut outcome = s.auth.take();
        let mut back = false;
        if let Some(q) = &mut s.quick {
            q.code.poll();
            match &q.code {
                Load::Ready(code) => {
                    ui.add_space(8.0);
                    ui.label(RichText::new(&code.code).font(display(46.0)));
                    w::wrapped(
                        ui,
                        tr(
                            "Enter this code in Jellyfin on a device where you are signed in: Settings → Quick Connect.",
                        ),
                        regular(14.0),
                        theme::muted(),
                    );
                    if q.auth.is_idle() {
                        let (client, secret) = (s.client.clone(), code.secret.clone());
                        q.auth = rt.load(async move {
                            for _ in 0..150 {
                                tokio::time::sleep(Duration::from_secs(2)).await;
                                if client.quick_connect_poll(&secret).await?.authenticated {
                                    return client.quick_connect_finish(&secret).await;
                                }
                            }
                            Err(Error::Playback(
                                tr("The code has expired. Please try again.").into(),
                            ))
                        });
                    }
                }
                Load::Failed(e) => outcome = Some(Err(e.clone())),
                _ => busy(ui),
            }
            outcome = outcome.or_else(|| q.auth.take());
            if pill(ui, icon::PASSWORD, tr("Use password instead"), false).clicked() {
                s.quick = None;
            }
        } else {
            let mut picked = false;
            if let Some(users) = s.users.ready().filter(|u| !u.is_empty()) {
                ui.horizontal_wrapped(|ui| {
                    for u in users {
                        if chip(ui, &u.name, u.name == s.name).clicked() {
                            s.name.clone_from(&u.name);
                            picked = true;
                        }
                    }
                });
            }
            let a = input(ui, "username", &mut s.name, tr("Username"), false, width);
            let b = input(ui, "password", &mut s.password, tr("Password"), true, width);
            if picked {
                // Not earlier: the field drops its focus when a click lands outside of it.
                b.request_focus();
            }
            let enter =
                (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            if s.auth.is_pending() {
                busy(ui);
            } else {
                let mut submit = enter;
                ui.horizontal(|ui| {
                    submit |= pill(ui, icon::SIGN_IN, tr("Sign in"), true).clicked();
                    if s.quick_enabled.ready() == Some(&true)
                        && pill(ui, icon::LIGHTNING, tr("Quick Connect"), false).clicked()
                    {
                        let client = s.client.clone();
                        s.quick = Some(Quick {
                            code: rt.load(async move { client.quick_connect_start().await }),
                            auth: Load::Idle,
                        });
                        self.error = None;
                    }
                });
                if submit && !s.name.trim().is_empty() {
                    self.error = None;
                    let (client, name, password) = (
                        s.client.clone(),
                        s.name.trim().to_owned(),
                        std::mem::take(&mut s.password),
                    );
                    s.auth = rt.load(async move { client.login(&name, &password).await });
                }
            }
        }
        ui.add_space(4.0);
        if ui
            .link(RichText::new(tr("Use a different server")).color(theme::muted()))
            .clicked()
        {
            back = true;
        }

        let mut done = None;
        match outcome {
            Some(Ok(auth)) => {
                let account = Account {
                    server: s.client.base().to_owned(),
                    server_name: s.info.server_name.clone(),
                    user_id: auth.user.id,
                    user_name: auth.user.name,
                    image_tag: auth.user.primary_image_tag,
                    ..Default::default()
                };
                done = Some(Done::SignedIn {
                    account,
                    token: auth.access_token,
                });
            }
            Some(Err(e)) => {
                s.quick = None;
                self.error = Some(match e {
                    Error::Unauthorized => tr("Wrong username or password.").into(),
                    e => crate::i18n::error(&e),
                });
            }
            None => {}
        }
        if back {
            self.server = None;
            self.error = None;
        }
        done
    }
}

fn busy(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
    spin(ui.painter(), r.center(), 11.0, theme::text());
}

fn tile(ui: &mut Ui, glyph: &str, title: &str, sub: &str, width: f32) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 60.0), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    ui.painter().rect_filled(
        rect,
        18.0,
        theme::surface().lerp_to_gamma(theme::raised(), 0.4 + 0.6 * t),
    );
    w::focus_ring(ui.painter(), &r, rect, 18.0);
    let ui = ui.new_child(UiBuilder::new().max_rect(rect));
    let p = ui.painter();
    symbol::paint(
        p,
        pos2(rect.left() + 32.0, rect.center().y),
        glyph,
        regular(26.0),
        theme::muted(),
    );
    w::line(
        p,
        pos2(rect.left() + 60.0, rect.top() + 11.0),
        title,
        semibold(14.5),
        theme::text(),
        width - 80.0,
    );
    w::line(
        p,
        pos2(rect.left() + 60.0, rect.top() + 31.0),
        sub,
        regular(12.5),
        theme::muted(),
        width - 80.0,
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
