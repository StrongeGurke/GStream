//! The card on the home page that says what Gelato and Seerr would add, until it is dismissed.

use eframe::egui::{Frame, Margin, Ui};
use egui_phosphor::regular as icon;

use super::widgets::{pill, wrapped};
use crate::cx::{Cx, Route};
use crate::i18n::{tr, tr_with};
use crate::services::Hint;
use crate::theme::{self, MARGIN, regular, semibold};

fn text(hint: &Hint) -> String {
    match hint {
        Hint::NoGelato => tr(
            "Gelato, a plugin for your Jellyfin server, finds and streams films and series the server doesn't have. Its owner can add it.",
        )
        .into(),
        Hint::NoSeerr => tr(
            "Seerr takes requests for titles your server doesn't have, and adds trending and upcoming rows.",
        )
        .into(),
        Hint::SeerrFound(at) => tr_with(
            "Your Seerr was found at {address}. Connect it to request titles from here.",
            &[("address", at)],
        ),
        Hint::SignIn => tr("Your sign-in to Seerr has ended. Sign in again to keep requesting.").into(),
    }
}

pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let Some(status) = cx.services.status() else {
        return;
    };
    let server = cx.client.base();
    let mut hints = status.hints(server, &cx.cfg.dismissed_hints);
    if super::offer::due(cx.cfg, &cx.me.id, Some(status)).is_some() {
        // Recommended on a card of its own already.
        hints.retain(|h| !matches!(h, Hint::SeerrFound(_)));
    }
    if hints.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.add_space(MARGIN);
        Frame::new()
            .fill(theme::surface())
            .corner_radius(16)
            .inner_margin(Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_max_width((ui.available_width() - MARGIN).min(720.0));
                ui.vertical(|ui| {
                    wrapped(
                        ui,
                        tr("Get more out of GStream"),
                        semibold(15.0),
                        theme::text(),
                    );
                    for hint in &hints {
                        wrapped(ui, &text(hint), regular(13.5), theme::muted());
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let seerr = hints.iter().any(|h| *h != Hint::NoGelato);
                        if seerr && pill(ui, icon::PLUG, tr("Set up Seerr"), true).clicked() {
                            cx.go(Route::Requests);
                        }
                        if pill(ui, icon::X, tr("Don't show again"), false).clicked() {
                            let keys = hints.iter().map(|h| h.key(server));
                            cx.cfg.dismissed_hints.extend(keys);
                        }
                    });
                });
            });
    });
    ui.add_space(6.0);
}
