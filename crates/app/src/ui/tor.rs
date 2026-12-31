//! Shows how Tor mode is doing and switches it: in the settings, the island and before sign-in.

use eframe::egui::{
    self, Align2, Area, Color32, Id, Order, Pos2, RichText, Sense, Ui, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::net;

use super::onion::{self, DEEP, DUSK, LILAC, onion};
use super::settings::row;
use super::symbol;
use super::widgets::{self as w, toggle_in};
use crate::cx::{Action, Cx};
use crate::i18n::{tr, tr_with};
use crate::theme::{self, display, regular, semibold};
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

/// A button in the colors of Tor.
fn button(ui: &mut Ui, glyph: &str, text: &str, strong: bool) -> egui::Response {
    let fills = if strong {
        [LILAC, LILAC.lerp_to_gamma(Color32::WHITE, 0.35)]
    } else {
        [DUSK, DUSK.lerp_to_gamma(LILAC, 0.25)]
    };
    w::capsule(ui, glyph, text, strong, fills)
}

fn switch(ui: &mut Ui, title: &str, hint: &str, value: &mut bool) {
    row(ui, title, hint, |ui| {
        toggle_in(ui, value, title, LILAC);
    });
}

/// What the kill switch does right now.
fn guard(s: Status, mode: &TorMode) -> (&'static str, Color32, &'static str) {
    let quiet = theme::alpha(LILAC, 0.8);
    match (s, mode.kill_switch) {
        (_, false) => (
            icon::SHIELD_SLASH,
            theme::muted(),
            tr("Kill switch off: without Tor, GStream goes on directly after a while"),
        ),
        (Status::Off, true) => (
            icon::SHIELD,
            quiet,
            tr("Kill switch ready for the next time"),
        ),
        (Status::Connected(_), true) => (
            icon::SHIELD_CHECK,
            LILAC,
            tr("Kill switch armed: if Tor fails, everything stops"),
        ),
        (Status::Connecting(_) | Status::Checking, true) => (
            icon::LOCK,
            LILAC,
            tr("Kill switch active: nothing leaves GStream yet"),
        ),
        (Status::Blocked(_) | Status::GaveUp(_), true) => (
            icon::LOCK,
            theme::amber(),
            tr("Kill switch active: nothing leaves GStream"),
        ),
    }
}

/// State, explanation, the switch, the way through Tor and the kill switch.
pub fn card(ui: &mut Ui, mode: &mut TorMode) {
    let s = tor::status();
    let (title, detail) = (title(s), detail(s));
    egui::Frame::NONE
        .fill(DEEP)
        .stroke(egui::Stroke::new(1.0, theme::alpha(LILAC, 0.16)))
        .corner_radius(22.0)
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            // The panel and the settings can be there at the same time.
            let id = ui.scope_id().with("tor");
            let width = ui.available_width();
            let room = width - 92.0 - 66.0;
            let p = ui.painter().clone();
            let head = w::layout(&p, &title, display(18.0), theme::text(), room, 2);
            let text = w::layout(&p, &detail, regular(13.0), theme::muted(), room, 6);
            let block = head.size().y + 4.0 + text.size().y;
            let (rect, _) = ui.allocate_exact_size(vec2(width, block.max(76.0)), Sense::hover());
            onion(&p, id, pos2(rect.left() + 38.0, rect.center().y), 34.0, s);
            let at = pos2(rect.left() + 92.0, rect.center().y - block / 2.0);
            let below = at + vec2(0.0, head.size().y + 4.0);
            p.galley(at, head, theme::text());
            p.galley(below, text, theme::muted());
            let spoken = format!("{title}. {detail}");
            ui.interact(rect.with_max_x(rect.right() - 60.0), id, Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &spoken));
            let right = rect.with_min_x(rect.right() - 60.0);
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(layout));
            toggle_in(&mut side, &mut mode.enabled, tr("Tor mode"), LILAC);

            ui.add_space(14.0);
            onion::way(ui, id.with("way"), s);
            ui.add_space(12.0);
            let (glyph, color, text) = guard(s, mode);
            ui.horizontal(|ui| {
                symbol::alone(ui, glyph, regular(17.0), color);
                w::wrapped(ui, text, semibold(12.5), color);
            });
        });
}

/// What to do about the state, if anything.
pub fn actions(ui: &mut Ui) {
    match tor::status() {
        Status::Connected(_) => {
            let hint = tr("Other relays and another address, if a server refuses this one.");
            if button(ui, icon::SHUFFLE, tr("New route"), true)
                .on_hover_text(hint)
                .clicked()
            {
                tor::renew();
            }
        }
        Status::Blocked(_)
            if button(ui, icon::ARROW_CLOCKWISE, tr("Try again"), true).clicked() =>
        {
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
        .fill(theme::alpha(theme::amber(), 0.08))
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                symbol::alone(ui, icon::WARNING, regular(22.0), theme::amber());
                ui.add_space(6.0);
                w::wrapped(ui, text, regular(13.0), theme::text());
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
    let r = ui.label(RichText::new(text).font(semibold(16.0)).color(onion::PALE));
    super::finder::mark_place(ui, text, r.rect.expand2(vec2(10.0, 4.0)));
}

fn note(ui: &mut Ui, glyph: &str, title: &str, text: &str) {
    row(ui, title, text, |ui| {
        symbol::alone(ui, glyph, regular(24.0), theme::alpha(LILAC, 0.75));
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
        if button(ui, icon::GEAR, tr("More about Tor mode"), false).clicked() {
            cx.act(Action::Go(crate::cx::Route::Tor));
        }
    });
}

/// Where there is no island yet: a small switch in the corner. The first contact with a server
/// may already need Tor.
pub fn corner(ctx: &egui::Context, mode: &mut TorMode) {
    let s = tor::status();
    let narrow = ctx.content_rect().width() < 600.0;
    if narrow && cfg!(target_os = "android") && ctx.egui_wants_keyboard_input() {
        // Above the soft keyboard it would lie on the field that is typed into.
        return;
    }
    Area::new(Id::unique("tor-corner"))
        .order(Order::Foreground)
        .anchor(
            // A phone's width is taken by the island at the top.
            if narrow {
                Align2::RIGHT_BOTTOM
            } else {
                Align2::RIGHT_TOP
            },
            if narrow {
                vec2(-18.0, -84.0)
            } else {
                vec2(-18.0, 18.0)
            },
        )
        .show(ctx, |ui| {
            let p = ui.painter().clone();
            let text = format!("Tor  ·  {}", short(s));
            let g = w::layout(&p, &text, semibold(13.0), theme::text(), 240.0, 1);
            let size = vec2(g.size().x + 60.0, 38.0);
            let (rect, r) = ui.allocate_exact_size(size, Sense::click());
            let t = ui.ctx().animate_bool(r.id, r.hovered());
            p.rect_filled(rect, 19.0, DEEP.lerp_to_gamma(DUSK, t));
            let edge = egui::Stroke::new(1.0, theme::alpha(LILAC, 0.2));
            p.rect_stroke(rect, 19.0, edge, egui::StrokeKind::Inside);
            let id = Id::unique("tor-corner-onion");
            onion(&p, id, pos2(rect.left() + 21.0, rect.center().y), 11.0, s);
            p.galley(
                pos2(rect.left() + 40.0, rect.center().y - g.size().y / 2.0),
                g,
                theme::text(),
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
    onion(p, Id::unique("tor-badge"), rect.center(), 12.0, s);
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
        let (r, _) = ui.allocate_exact_size(Vec2::splat(120.0), Sense::hover());
        onion(ui.painter(), Id::unique("tor-waiting"), r.center(), 50.0, s);
        ui.add_space(8.0);
        ui.label(RichText::new(title(s)).font(semibold(19.0)));
        ui.label(RichText::new(detail(s)).color(theme::muted()));
        ui.add_space(18.0);
        ui.scope(|ui| {
            ui.set_width(ui.available_width().min(460.0));
            onion::way(ui, Id::unique("tor-waiting-way"), s);
        });
    });
}

/// On top of a paused picture.
pub fn floating(ui: &mut Ui, center: Pos2) {
    let s = tor::status();
    let p = ui.painter();
    onion(p, Id::unique("tor-floating"), center, 36.0, s);
    let g = w::layout(p, &title(s), semibold(16.0), theme::text(), 420.0, 2);
    let at = center + vec2(-g.size().x / 2.0, 52.0);
    w::shadowed(p, at, g, theme::text());
}
