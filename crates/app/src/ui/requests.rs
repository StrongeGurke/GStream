//! Settings → Requests: the connection with Seerr and where popular titles come from.

use eframe::egui::{Key, RichText, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;
use gstream_api::discover::Seerr;
use gstream_api::services::Presence;

use super::settings::row;
use super::widgets::{self as w, busy_pill, pill};
use crate::cx::{Action, Cx};
use crate::i18n::tr;
use crate::services::{SeerrState, Status};
use crate::task::Load;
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
    signing_in: Load<Seerr>,
    /// Through Jellyfin, without a password.
    quick: bool,
    error: String,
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
        self.signing_in.poll();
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
        match std::mem::take(&mut self.signing_in) {
            Load::Ready(session) => {
                if cx.cfg.requests.remember(&session, &cx.me.id) {
                    let ended = crate::services::Hint::SignIn.key(cx.client.base());
                    cx.cfg.dismissed_hints.retain(|k| *k != ended);
                    cx.act(Action::CheckServices);
                    self.address.clear();
                    self.user.clear();
                    self.error.clear();
                } else {
                    self.error = tr("Windows didn't keep the sign-in.").into();
                }
            }
            Load::Failed(e) => {
                self.error = match e {
                    // An older Seerr, or Quick Connect is off on one of the two.
                    gstream_api::Error::Unauthorized
                    | gstream_api::Error::Forbidden
                    | gstream_api::Error::NotFound
                    | gstream_api::Error::Server(_)
                        if self.quick =>
                    {
                        tr("That isn't possible with this Seerr or server. Use your password instead.")
                            .into()
                    }
                    gstream_api::Error::Unauthorized => {
                        tr("Seerr didn't accept the name and password.").into()
                    }
                    e => crate::i18n::error(&e),
                };
            }
            pending => self.signing_in = pending,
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
        let busy = self.signing_in.is_pending();
        let address = self.address.trim().to_owned();
        row(
            ui,
            tr("With your Jellyfin account"),
            tr(
                "Without a password: your server gives this Seerr a sign-in of its own, as if you signed in there.",
            ),
            |ui| {
                ui.add_enabled_ui(!busy && !address.is_empty(), |ui| {
                    let label = if busy && self.quick {
                        tr("Connecting…")
                    } else {
                        tr("Connect")
                    };
                    if busy_pill(ui, icon::PLUG, label, true, busy && self.quick).clicked() {
                        let client = cx.client.clone();
                        (self.quick, self.error) = (true, String::new());
                        self.signing_in = cx
                            .rt
                            .load(async move { Seerr::sign_in_with(&address, &client).await });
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
            && !self.signing_in.is_pending();
        ui.add_enabled_ui(ready, |ui| {
            let busy = busy && !self.quick;
            let label = if busy {
                tr("Connecting…")
            } else {
                tr("Connect")
            };
            if busy_pill(ui, icon::PLUG, label, false, busy).clicked() || (entered && ready) {
                self.quick = false;
                let (address, user) = (self.address.clone(), self.user.trim().to_owned());
                let password = std::mem::take(&mut self.password);
                self.error.clear();
                self.signing_in = cx
                    .rt
                    .load(async move { Seerr::sign_in(&address, &user, &password).await });
            }
        });
        if !self.error.is_empty() {
            w::wrapped(ui, &self.error, regular(13.0), theme::amber());
        }
    }
}
