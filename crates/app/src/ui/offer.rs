//! GStream connects Seerr with the Jellyfin account by itself. This card reminds of it if that
//! didn't work. It covers nothing and blocks nothing, and "not now" is kept for good. The settings
//! still have everything.

use eframe::egui::{self, Align2, Area, Context, Frame, Id, Margin, Order, Stroke, vec2};
use egui_phosphor::regular as icon;

use super::motion;
use super::widgets::{busy_pill, pill, wrapped};
use crate::cx::{Action, Cx, Route};
use crate::i18n::{tr, tr_with};
use crate::services::{SignIn, refuse};
use crate::theme::{self, regular, semibold};

/// The address to remind of: found, not refused, and connecting it by itself failed.
fn due(cx: &Cx) -> Option<String> {
    let at = cx.services.status()?;
    let at = at.automatic(cx.cfg, cx.client.base(), &cx.me.id)?;
    // Where somebody was signed in before, the note on the page says so.
    let known = !cx.cfg.requests.address(&cx.me.id).is_empty();
    // Stays while "Try again" is at it.
    let tried = cx.link.gave_up() || (cx.link.busy().is_some() && !cx.link.alone());
    (tried && !known).then(|| at.to_owned())
}

/// Call on the home page.
pub fn show(ctx: &Context, cx: &mut Cx) {
    let at = due(cx);
    let id = Id::unique("seerr-offer");
    let k = ctx.animate_bool_with_time(id, at.is_some(), motion::secs(0.28));
    let Some(at) = at else { return };
    let shift = 24.0 * (1.0 - theme::ease_out(k));
    let width = 520.0_f32.min(ctx.content_rect().width() - 40.0);
    Area::new(id.with("card"))
        .order(Order::Middle)
        .anchor(
            Align2::CENTER_BOTTOM,
            vec2(0.0, shift - 26.0 - super::widgets::above_dock(ctx)),
        )
        .show(ctx, |ui| {
            ui.multiply_opacity(k.max(0.02));
            Frame::popup(ui.style())
                .fill(theme::surface())
                .stroke(Stroke::new(1.0, theme::alpha(theme::accent(), 0.35)))
                .corner_radius(22.0)
                .inner_margin(Margin::symmetric(24, 20))
                .show(ui, |ui| {
                    ui.set_width(width - 48.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    card(ui, cx, &at);
                });
        });
}

fn card(ui: &mut egui::Ui, cx: &mut Cx, at: &str) {
    wrapped(
        ui,
        tr("Seerr isn't connected"),
        semibold(12.5),
        theme::amber(),
    );
    let title = tr("Connect Seerr with your Jellyfin account");
    wrapped(ui, title, semibold(18.0), theme::text());
    let host = at.split("://").last().unwrap_or(at);
    let text = tr_with(
        "It answers at {address}, but signing in by itself didn't work. With it you ask for films and series your server doesn't have, right from here.",
        &[("address", &host)],
    );
    wrapped(ui, &text, regular(13.5), theme::muted());
    let error = cx.link.error.clone();
    if !error.is_empty() {
        wrapped(ui, &error, regular(13.0), theme::amber());
    }
    ui.add_space(6.0);
    let busy = cx.link.busy().is_some();
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let label = if busy {
                tr("Connecting…")
            } else {
                tr("Try again")
            };
            let r = busy_pill(ui, icon::PLUG, label, true, busy);
            if r.clicked() {
                cx.act(Action::ConnectSeerr(at.into(), SignIn::Jellyfin, r.rect));
            }
            if !error.is_empty() && pill(ui, icon::KEY, tr("Use a password"), false).clicked() {
                cx.go(Route::Requests);
            }
            if pill(ui, "", tr("Not now"), false).clicked() {
                refuse(cx.cfg, cx.client.base());
            }
        });
    });
}
