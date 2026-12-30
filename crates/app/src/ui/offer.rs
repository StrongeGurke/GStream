//! Recommends connecting Seerr, once for every account: new ones are asked in the setup, everybody
//! else on the home page after an update. It covers nothing and blocks nothing, and "not now" is
//! kept for good. The settings still have everything.

use eframe::egui::{self, Align2, Area, Context, Frame, Id, Margin, Order, Stroke, vec2};
use egui_phosphor::regular as icon;

use super::motion;
use super::widgets::{busy_pill, pill, wrapped};
use crate::config::Config;
use crate::cx::{Action, Cx, Route};
use crate::i18n::{tr, tr_with};
use crate::services::{Hint, SeerrState, SignIn, Status};
use crate::theme::{self, regular, semibold};

/// The address to recommend, if this account should be asked.
pub fn due<'a>(cfg: &Config, account: &str, status: Option<&'a Status>) -> Option<&'a str> {
    let SeerrState::Found(at) = &status?.seerr else {
        // Connected, not there, or not known yet.
        return None;
    };
    let asked = cfg.requests.answered.contains(&cfg.account_key());
    let connected = !cfg.requests.address(account).is_empty();
    (!asked && !connected).then_some(at)
}

/// Call on the home page.
pub fn show(ctx: &Context, cx: &mut Cx) {
    let at = due(cx.cfg, &cx.me.id, cx.services.status()).map(str::to_owned);
    let id = Id::unique("seerr-offer");
    let k = ctx.animate_bool_with_time(id, at.is_some(), motion::secs(0.28));
    let Some(at) = at else { return };
    let shift = 24.0 * (1.0 - theme::ease_out(k));
    let width = 520.0_f32.min(ctx.content_rect().width() - 40.0);
    Area::new(id.with("card"))
        .order(Order::Middle)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, shift - 26.0))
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
    wrapped(ui, tr("Recommended"), semibold(12.5), theme::green());
    let title = tr("Connect Seerr with your Jellyfin account");
    wrapped(ui, title, semibold(18.0), theme::text());
    let host = at.split("://").last().unwrap_or(at);
    let text = tr_with(
        "Ask for films and series your server doesn't have, right from here. Found at {address}, no password needed.",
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
                tr("Connect now")
            };
            let r = busy_pill(ui, icon::PLUG, label, true, busy);
            if r.clicked() {
                cx.act(Action::ConnectSeerr(at.into(), SignIn::Jellyfin, r.rect));
            }
            if !error.is_empty() && pill(ui, icon::KEY, tr("Use a password"), false).clicked() {
                cx.go(Route::Requests);
            }
            if pill(ui, "", tr("Not now"), false).clicked() {
                decline(cx.cfg, cx.client.base(), at);
            }
        });
    });
}

/// Kept for this account. The quiet note on the home page goes as well.
fn decline(cfg: &mut Config, server: &str, at: &str) {
    let key = cfg.account_key();
    cfg.requests.answered.insert(key);
    let hint = Hint::SeerrFound(at.into()).key(server);
    if !cfg.dismissed_hints.contains(&hint) {
        cfg.dismissed_hints.push(hint);
    }
}

#[cfg(test)]
mod tests {
    use gstream_api::services::Presence;

    use super::*;
    use crate::config::Account;

    fn config(user: &str) -> Config {
        let mut cfg = Config::default();
        cfg.remember(Account {
            server: "https://media.example".into(),
            user_id: user.into(),
            user_name: user.into(),
            ..Default::default()
        });
        cfg
    }

    fn found(state: SeerrState) -> Status {
        Status {
            gelato: Presence::Present,
            seerr: state,
        }
    }

    #[test]
    fn asks_every_account_once_and_only_if_there_is_something_to_connect() {
        let at = "https://request.example";
        let status = found(SeerrState::Found(at.into()));
        let mut cfg = config("a");
        // Somebody who updates from 3.1.0 has nothing in the settings about this.
        assert_eq!(due(&cfg, "a", Some(&status)), Some(at));
        assert_eq!(due(&cfg, "a", None), None);
        for other in [
            SeerrState::None,
            SeerrState::SignedIn,
            SeerrState::SignedOut,
            SeerrState::Unreachable,
        ] {
            assert_eq!(due(&cfg, "a", Some(&found(other))), None);
        }
        decline(&mut cfg, "https://media.example", at);
        assert_eq!(due(&cfg, "a", Some(&status)), None);
        assert!(
            status
                .hints("https://media.example", &cfg.dismissed_hints)
                .is_empty()
        );
        // It survives a restart, and another account is asked for itself.
        let saved = serde_json::to_string(&cfg).unwrap();
        let mut cfg: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(due(&cfg, "a", Some(&status)), None);
        cfg.remember(config("b").accounts.remove(0));
        assert_eq!(due(&cfg, "b", Some(&status)), Some(at));
    }

    #[test]
    fn whoever_is_connected_is_not_asked() {
        let mut cfg = config("a");
        (cfg.requests.seerr, cfg.requests.owner) = ("https://r.example".into(), "a".into());
        let status = found(SeerrState::Found("https://r.example".into()));
        assert_eq!(due(&cfg, "a", Some(&status)), None);
    }

    #[test]
    fn settings_of_3_1_are_read_as_they_are() {
        let old = r#"{"requests":{"seerr":"https://r.example","owner":"a","popular":false}}"#;
        let cfg: Config = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.requests.seerr, "https://r.example");
        assert!(!cfg.requests.popular && cfg.requests.answered.is_empty());
    }
}
