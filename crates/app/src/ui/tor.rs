//! Shows how Tor mode is doing and switches it: in the settings, the island and before sign-in.

use eframe::egui::{
    self, Align2, Area, Color32, Id, Order, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke,
    Ui, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::net;

use super::settings::{row, switch};
use super::widgets::{self as w, pill, toggle};
use super::{motion, symbol};
use crate::cx::{Action, Cx};
use crate::i18n::{tr, tr_with};
use crate::theme::{self, AMBER, FAINT, GREEN, MUTED, TEXT, display, regular, semibold};
use crate::tor::{self, Status, TorMode, Trouble};

pub fn title(s: Status) -> String {
    match s {
        Status::Off => tr("Tor mode is off").into(),
        Status::Connecting(k) => tr_with(
            "Connecting to Tor  ·  {percent}%",
            &[("percent", &format_args!("{:.0}", k * 100.0))],
        ),
        Status::Checking => tr("Checking the way out").into(),
        Status::Connected(_) => tr("Connected through Tor").into(),
        Status::Blocked(_) | Status::GaveUp(_) => tr("Blocked, no connection to Tor").into(),
    }
}

/// Fits next to a symbol.
pub fn short(s: Status) -> String {
    match s {
        Status::Off => tr("Off").into(),
        Status::Connecting(k) => format!("{:.0} %", k * 100.0),
        Status::Checking => tr("Checking").into(),
        Status::Connected(_) => tr("Connected").into(),
        Status::Blocked(_) | Status::GaveUp(_) => tr("Blocked").into(),
    }
}

fn detail(s: Status) -> String {
    match s {
        Status::Off => tr("GStream connects directly, like other programs.").into(),
        Status::Connecting(_) => {
            tr("Nothing leaves GStream until the connection stands. The first time takes longest.")
                .into()
        }
        Status::Checking => tr("GStream asks the Tor project where its requests come out.").into(),
        Status::Connected(ip) => tr_with(
            "The Tor project confirms it. Servers see the address {ip} instead of yours.",
            &[("ip", &ip)],
        ),
        Status::Blocked(t) | Status::GaveUp(t) => {
            let why = match t {
                Trouble::Offline => tr("This PC seems to be offline."),
                Trouble::Filtered => tr("This network doesn't seem to let Tor through."),
                Trouble::Clock => {
                    tr("The clock of this PC is wrong, and Tor needs the right time.")
                }
                Trouble::NoExit => tr("Tor runs, but no request came out of it."),
                Trouble::Storage => tr("The folder with the data of Tor can't be used."),
                Trouble::Unknown => tr("Tor doesn't answer."),
            };
            format!("{why} {}", tr("GStream keeps trying."))
        }
    }
}

fn color(s: Status) -> Color32 {
    match s {
        Status::Off => FAINT,
        Status::Connecting(_) | Status::Checking => TEXT,
        Status::Connected(_) => GREEN,
        Status::Blocked(_) | Status::GaveUp(_) => AMBER,
    }
}

fn glyph(s: Status) -> &'static str {
    match s {
        Status::Connected(_) => icon::SHIELD_CHECK,
        Status::Blocked(_) | Status::GaveUp(_) => icon::SHIELD_WARNING,
        Status::Off => icon::SHIELD_SLASH,
        _ => icon::SHIELD,
    }
}

/// Fades to a new color. Only paints again while it moves.
fn fade(p: &Painter, id: Id, goal: Color32) -> Color32 {
    let t = motion::secs(0.35);
    let part = |i: usize, v: u8| {
        let id = id.with(("color", i));
        p.ctx().animate_value_with_time(id, f32::from(v), t) as u8
    };
    let [r, g, b, _] = goal.to_array();
    Color32::from_rgb(part(0, r), part(1, g), part(2, b))
}

/// Progress as a ring around the symbol.
fn ring(p: &Painter, id: Id, center: Pos2, radius: f32, s: Status) {
    let color = fade(p, id, color(s));
    let width = (radius * 0.09).max(1.6);
    p.circle_filled(center, radius, theme::alpha(color, 0.09));
    p.circle_stroke(
        center,
        radius,
        Stroke::new(width, theme::alpha(color, 0.18)),
    );
    let goal = match s {
        Status::Connecting(k) => k,
        Status::Connected(_) => 1.0,
        _ => 0.0,
    };
    let k = p
        .ctx()
        .animate_value_with_time(id.with("arc"), goal, motion::secs(0.6));
    if matches!(s, Status::Checking) && !motion::still() {
        w::spin(p, center, radius, color);
    } else if k > 0.005 {
        let steps = (k * 64.0).ceil() as usize;
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = std::f32::consts::TAU * k * i as f32 / steps as f32;
                center + radius * vec2(a.sin(), -a.cos())
            })
            .collect();
        p.add(Shape::line(points, Stroke::new(width, color)));
    }
    symbol::paint(p, center, glyph(s), regular(radius * 0.95), color);
}

/// State, explanation and the switch.
pub fn card(ui: &mut Ui, mode: &mut TorMode) {
    let s = tor::status();
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .corner_radius(22.0)
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            let id = Id::unique("tor-card");
            let width = ui.available_width();
            let room = width - 74.0 - 66.0;
            let p = ui.painter().clone();
            let head = w::layout(&p, &title(s), display(18.0), TEXT, room, 2);
            let text = w::layout(&p, &detail(s), regular(13.0), MUTED, room, 6);
            let height = (head.size().y + 4.0 + text.size().y).max(58.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let center = pos2(rect.left() + 28.0, rect.center().y);
            ring(&p, id, center, 26.0, s);
            let block = head.size().y + 4.0 + text.size().y;
            let at = pos2(rect.left() + 74.0, rect.center().y - block / 2.0);
            let below = at + vec2(0.0, head.size().y + 4.0);
            p.galley(at, head, TEXT);
            p.galley(below, text, MUTED);
            let label = format!("{}. {}", title(s), detail(s));
            ui.interact(rect.with_max_x(rect.right() - 60.0), id, Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
            let right = Rect::from_min_max(pos2(rect.right() - 60.0, rect.top()), rect.max);
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(layout));
            toggle(&mut side, &mut mode.enabled, tr("Tor mode"));
        });
}

/// What to do about the state, if anything.
pub fn actions(ui: &mut Ui) {
    match tor::status() {
        Status::Connected(_) => {
            let hint = tr("Other relays and another address, if a server refuses this one.");
            if pill(ui, icon::SHUFFLE, tr("New route"), false)
                .on_hover_text(hint)
                .clicked()
            {
                tor::renew();
            }
        }
        Status::Blocked(_) if pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked() => {
            tor::retry();
        }
        _ => {}
    }
}

/// Why this server won't work, before somebody wonders.
fn obstacle(ui: &mut Ui, base: &str, mode: &TorMode) {
    let text = if net::is_local(base) {
        tr(
            "Your server has an address in your home network. Tor can't reach it, so there is nothing to watch while Tor mode is on. It needs an address on the internet or an onion address.",
        )
    } else if net::is_exposed(base) && !mode.plain {
        tr(
            "Your server isn't encrypted, so GStream won't use it through Tor: whoever runs the last relay could read your sign-in. HTTPS or an onion address solves that.",
        )
    } else {
        return;
    };
    egui::Frame::NONE
        .fill(theme::alpha(AMBER, 0.08))
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                symbol::alone(ui, icon::WARNING, regular(22.0), AMBER);
                ui.add_space(6.0);
                w::wrapped(ui, text, regular(13.0), TEXT);
            });
        });
}

pub fn settings(ui: &mut Ui, cx: &mut Cx) {
    card(ui, &mut cx.cfg.tor);
    let base = cx.client.base().to_owned();
    obstacle(ui, &base, &cx.cfg.tor);
    actions(ui);
    heading(ui, tr("Protection"));
    switch(
        ui,
        tr("Kill switch"),
        tr(
            "While Tor doesn't work, GStream stays offline until it does or you turn Tor mode off. Without it, Tor mode turns itself off after a while and tells you.",
        ),
        &mut cx.cfg.tor.kill_switch,
    );
    switch(
        ui,
        tr("Allow servers without encryption"),
        tr(
            "Risky: the last relay could read your sign-in and everything you watch. Onion addresses never need this.",
        ),
        &mut cx.cfg.tor.plain,
    );
    heading(ui, tr("What it covers"));
    for (glyph, title, text) in [
        (
            icon::SHIELD_CHECK,
            tr("Everything GStream loads"),
            tr(
                "Sign-in, libraries, pictures, videos, music, subtitles, remote control and the update check, redirects to other servers included. Names are looked up inside of Tor.",
            ),
        ),
        (
            icon::DESKTOP,
            tr("Nothing else on this PC"),
            tr(
                "Other programs, the Windows proxy, routes, firewall and VPN stay as they are. Links that open in your browser don't go through GStream's Tor.",
            ),
        ),
    ] {
        note(ui, glyph, title, text);
    }
    heading(ui, tr("What it can't do"));
    for (glyph, title, text) in [
        (
            icon::USER_CIRCLE,
            tr("Your account is still you"),
            tr(
                "Tor hides where you connect from. Your server knows who signs in, what you watch and the name of this device.",
            ),
        ),
        (
            icon::EYE,
            tr("Not invisible"),
            tr(
                "Your provider can see that you use Tor. Somebody who watches both ends at once can match the timing.",
            ),
        ),
        (
            icon::GAUGE,
            tr("Slower"),
            tr(
                "Three relays lie in between. Pages take longer, and films with a high bitrate may stutter. A lower streaming quality helps if your server can convert.",
            ),
        ),
        (
            icon::PROHIBIT,
            tr("Not welcome everywhere"),
            tr("Some servers and hosts of media refuse Tor. Another route sometimes helps."),
        ),
    ] {
        note(ui, glyph, title, text);
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(semibold(16.0)));
}

fn note(ui: &mut Ui, glyph: &str, title: &str, text: &str) {
    row(ui, title, text, |ui| {
        symbol::alone(ui, glyph, regular(24.0), MUTED);
    });
}

/// The same in the island.
pub fn panel(ui: &mut Ui, cx: &mut Cx) {
    ui.spacing_mut().item_spacing.y = 10.0;
    card(ui, &mut cx.cfg.tor);
    if cx.cfg.tor.enabled {
        let base = cx.client.base().to_owned();
        obstacle(ui, &base, &cx.cfg.tor);
    }
    ui.horizontal(|ui| {
        actions(ui);
        if pill(ui, icon::GEAR, tr("More about Tor mode"), false).clicked() {
            cx.act(Action::Go(crate::cx::Route::Tor));
        }
    });
}

/// Where there is no island yet: a small switch in the corner. The first contact with a server
/// may already need Tor.
pub fn corner(ctx: &egui::Context, mode: &mut TorMode) {
    let s = tor::status();
    Area::new(Id::unique("tor-corner"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_TOP, vec2(-18.0, 18.0))
        .show(ctx, |ui| {
            let p = ui.painter().clone();
            let text = format!("Tor  ·  {}", short(s));
            let g = w::layout(&p, &text, semibold(13.0), TEXT, 240.0, 1);
            let size = vec2(g.size().x + 60.0, 38.0);
            let (rect, r) = ui.allocate_exact_size(size, Sense::click());
            let t = ui.ctx().animate_bool(r.id, r.hovered());
            p.rect_filled(rect, 19.0, theme::RAISED.lerp_to_gamma(theme::HOVER, t));
            let id = Id::unique("tor-corner-ring");
            ring(&p, id, pos2(rect.left() + 20.0, rect.center().y), 11.0, s);
            p.galley(
                pos2(rect.left() + 40.0, rect.center().y - g.size().y / 2.0),
                g,
                TEXT,
            );
            w::focus_ring(&p, &r, rect, 19.0);
            r.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, mode.enabled, &text)
            });
            let r = r
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{}\n{}", title(s), detail(s)));
            if r.clicked() {
                mode.enabled = !mode.enabled;
            }
        });
}

/// In the navigation, while Tor mode is on.
pub fn badge(ui: &mut Ui) -> egui::Response {
    let s = tor::status();
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
    let p = ui.painter();
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    p.circle_filled(
        rect.center(),
        19.0,
        theme::alpha(Color32::from_white_alpha(28), t),
    );
    ring(p, Id::unique("tor-badge"), rect.center(), 12.5, s);
    w::focus_ring(p, &r, rect, 19.0);
    let text = title(s);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(text)
}

/// Instead of an error while there is no way out.
pub fn waiting(ui: &mut Ui) {
    let s = tor::status();
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).clamp(24.0, 260.0));
        let (r, _) = ui.allocate_exact_size(Vec2::splat(84.0), Sense::hover());
        ring(ui.painter(), Id::unique("tor-waiting"), r.center(), 34.0, s);
        ui.add_space(8.0);
        ui.label(RichText::new(title(s)).font(semibold(19.0)));
        ui.label(RichText::new(detail(s)).color(MUTED));
    });
}

/// On top of a paused picture.
pub fn floating(ui: &mut Ui, center: Pos2) {
    let s = tor::status();
    let p = ui.painter();
    ring(p, Id::unique("tor-floating"), center, 34.0, s);
    let g = w::layout(p, &title(s), semibold(16.0), TEXT, 420.0, 2);
    let at = center + vec2(-g.size().x / 2.0, 52.0);
    w::shadowed(p, at, g, TEXT);
}
