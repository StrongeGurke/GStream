//! Settings → Requests: the connection with Seerr and where popular titles come from.

use eframe::egui::{Key, RichText, Ui};
use egui_phosphor::regular as icon;
use gstream_api::discover::Seerr;

use super::settings::{row, switch};
use super::widgets::{self as w, pill};
use crate::cx::Cx;
use crate::i18n::tr;
use crate::task::Load;
use crate::theme::{self, regular, semibold};

#[derive(Default)]
pub struct Page {
    address: String,
    user: String,
    password: String,
    signing_in: Load<Seerr>,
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
        match std::mem::take(&mut self.signing_in) {
            Load::Ready(session) => {
                if cx.cfg.requests.remember(&session) {
                    self.address.clear();
                    self.user.clear();
                    self.error.clear();
                } else {
                    self.error = tr("Windows didn't keep the sign-in.").into();
                }
            }
            Load::Failed(e) => {
                self.error = match e {
                    gstream_api::Error::Unauthorized => {
                        tr("Seerr didn't accept the name and password.").into()
                    }
                    e => crate::i18n::error(&e),
                };
            }
            pending => self.signing_in = pending,
        }
        if cx.cfg.requests.seerr.is_empty() {
            self.sign_in(ui, cx);
        } else {
            let address = cx.cfg.requests.seerr.clone();
            row(ui, tr("Connected with"), &address, |ui| {
                if pill(ui, icon::SIGN_OUT, tr("Disconnect"), false).clicked() {
                    if let Some(s) = cx.cfg.requests.session() {
                        cx.rt.spawn(async move { drop(s.sign_out().await) });
                    }
                    cx.cfg.requests.forget();
                }
            });
        }
        switch(
            ui,
            tr("Popular titles without Seerr"),
            tr(
                "Loads the lists of popular films and series from Stremio's public catalogue (cinemeta). It learns your IP address, nothing about you.",
            ),
            &mut cx.cfg.requests.popular,
        );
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
            let label = if self.signing_in.is_pending() {
                tr("Connecting…")
            } else {
                tr("Connect")
            };
            if pill(ui, icon::PLUG, label, true).clicked() || (entered && ready) {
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
