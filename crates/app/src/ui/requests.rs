//! Settings → Requests: the connection with Seerr and where popular titles come from.

use eframe::egui::{Key, RichText, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;
use gstream_api::services::Presence;

use super::settings::row;
use super::widgets::{self as w, busy_pill, pill};
use crate::cx::{Action, Cx};
use crate::i18n::tr;
use crate::services::{SeerrState, SignIn, Status};
use crate::theme::{self, regular, semibold};

/// One line for each service: whether it is there.
fn services(ui: &mut Ui, cx: &mut Cx) {
    let status = cx.services.status().cloned();
    let checking = tr("Checking…");
    let gelato = match status.as_ref().map(|s| s.gelato) {
        None => checking,
        Some(Presence::Present) => {
            tr("On your server. Search and playback include what it offers.")
        }
        Some(Presence::Absent) => tr("Not on your server. Its owner can add the plugin."),
        Some(Presence::Unknown) => tr("Couldn't be checked."),
    };
    let seerr = match status.as_ref().map(|s| &s.seerr) {
        None => checking,
        Some(SeerrState::SignedIn) => tr("Connected and answering."),
        Some(SeerrState::SignedOut) => tr("Your sign-in has ended. Sign in again."),
        Some(SeerrState::Unreachable) => tr("Connected, but it doesn't answer right now."),
        Some(SeerrState::Found(_)) => tr("Found. Connect it below."),
        Some(SeerrState::None) => tr("Not connected. Enter its address below."),
    };
    row(ui, tr("Gelato"), gelato, |ui| {
        if status.is_none() {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            w::spin(ui.painter(), r.center(), 10.0, theme::text());
        } else if pill(ui, icon::ARROWS_CLOCKWISE, tr("Check again"), false).clicked() {
            cx.act(Action::CheckServices);
        }
    });
    row(ui, tr("Seerr"), seerr, |_| {});
}

#[derive(Default)]
pub struct Page {
    address: String,
    user: String,
    password: String,
}

impl Page {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.label(RichText::new(tr("Seerr")).font(semibold(16.0)));
        w::wrapped(
            ui,
            tr(
                "Seerr takes requests for titles your server doesn't have. Connected, GStream also shows its trending and upcoming titles.",
            ),
            regular(13.0),
            theme::muted(),
        );
        services(ui, cx);
        // Found beside the server: nobody has to type it.
        if self.address.is_empty()
            && let Some(Status {
                seerr: SeerrState::Found(at),
                ..
            }) = cx.services.status()
        {
            self.address.clone_from(at);
        }
        // It worked: nothing of the form is needed any more.
        if !cx.cfg.requests.address(&cx.me.id).is_empty() && cx.link.busy().is_none() {
            self.user.clear();
        }
        let signed_out = matches!(
            cx.services.status(),
            Some(Status {
                seerr: SeerrState::SignedOut,
                ..
            })
        );
        let address = cx.cfg.requests.address(&cx.me.id).to_owned();
        if address.is_empty() {
            self.sign_in(ui, cx);
        } else {
            row(ui, tr("Connected with"), &address, |ui| {
                if pill(ui, icon::SIGN_OUT, tr("Disconnect"), false).clicked() {
                    if let Some(s) = cx.cfg.requests.session(&cx.me.id) {
                        cx.rt.spawn(async move { drop(s.sign_out().await) });
                    }
                    cx.cfg.requests.forget();
                    // Or it would be connected again right away.
                    crate::services::refuse(cx.cfg, cx.client.base());
                }
            });
            if signed_out {
                if self.address.is_empty() {
                    self.address.clone_from(&address);
                }
                self.sign_in(ui, cx);
            }
        }
    }

    fn sign_in(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let field = |ui: &mut Ui, id: &str, title: &str, hint: &str, value: &mut String, hide| {
            let mut entered = false;
            row(ui, title, hint, |ui| {
                let r = w::input(ui, id, value, title, hide, 260.0);
                entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
            entered
        };
        field(
            ui,
            "seerr-address",
            tr("Address"),
            tr("Outside of your own network it has to start with https://."),
            &mut self.address,
            false,
        );
        let busy = cx.link.busy();
        let address = self.address.trim().to_owned();
        row(
            ui,
            tr("With your Jellyfin account"),
            tr(
                "Without a password: your server gives this Seerr a sign-in of its own, as if you signed in there.",
            ),
            |ui| {
                ui.add_enabled_ui(busy.is_none() && !address.is_empty(), |ui| {
                    let mine = busy == Some(true);
                    let label = if mine {
                        tr("Connecting…")
                    } else {
                        tr("Connect")
                    };
                    let r = busy_pill(ui, icon::PLUG, label, true, mine);
                    if r.clicked() {
                        cx.act(Action::ConnectSeerr(address, SignIn::Jellyfin, r.rect));
                    }
                });
            },
        );
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Or with a password")).font(semibold(14.0)));
        field(
            ui,
            "seerr-user",
            tr("User name"),
            tr("Your Jellyfin name, or the e-mail address of a Seerr account."),
            &mut self.user,
            false,
        );
        let entered = field(
            ui,
            "seerr-password",
            tr("Password"),
            tr("Used once to sign in and not stored."),
            &mut self.password,
            true,
        );
        let ready = !self.address.trim().is_empty()
            && !self.user.trim().is_empty()
            && !self.password.is_empty()
            && busy.is_none();
        ui.add_enabled_ui(ready, |ui| {
            let mine = busy == Some(false);
            let label = if mine {
                tr("Connecting…")
            } else {
                tr("Connect")
            };
            let r = busy_pill(ui, icon::PLUG, label, false, mine);
            if r.clicked() || (entered && ready) {
                let how = SignIn::Password {
                    user: self.user.trim().to_owned(),
                    password: std::mem::take(&mut self.password),
                };
                cx.act(Action::ConnectSeerr(self.address.clone(), how, r.rect));
            }
        });
        if !cx.link.error.is_empty() {
            w::wrapped(ui, &cx.link.error, regular(13.0), theme::amber());
        }
    }
}
