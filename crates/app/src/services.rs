//! Whether Gelato and Seerr are there, asked once after signing in and again when the connection
//! with Seerr changes. Everything works without them; this only decides what is offered.

use gstream_api::discover::Seerr;
use gstream_api::services::{Presence, SeerrAnswer, find_seerr};
use gstream_api::{Client, Error};

use crate::config::Config;
use crate::i18n::tr;
use crate::task::{Load, Rt};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeerrState {
    /// Not connected, and none found beside the server.
    None,
    /// Not connected, but one answers at this address.
    Found(String),
    SignedIn,
    SignedOut,
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub gelato: Presence,
    pub seerr: SeerrState,
}

/// Something worth telling somebody once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hint {
    NoGelato,
    NoSeerr,
    SignIn,
}

impl Hint {
    /// What is remembered once it was dismissed, for this server.
    pub fn key(&self, server: &str) -> String {
        let what = match self {
            Hint::NoGelato => "gelato",
            Hint::NoSeerr => "seerr",
            Hint::SignIn => "sign-in",
        };
        format!("{what} {server}")
    }
}

impl Status {
    /// What is missing and wasn't dismissed yet. A service that couldn't be checked, or a Seerr
    /// that is only down for now, is not worth a hint.
    pub fn hints(&self, server: &str, dismissed: &[String]) -> Vec<Hint> {
        let gelato = (self.gelato == Presence::Absent).then_some(Hint::NoGelato);
        let seerr = match &self.seerr {
            SeerrState::None => Some(Hint::NoSeerr),
            SeerrState::SignedOut => Some(Hint::SignIn),
            // One that is there is connected by itself, and `ui::offer` tells if that failed.
            SeerrState::Found(_) | SeerrState::SignedIn | SeerrState::Unreachable => None,
        };
        [gelato, seerr]
            .into_iter()
            .flatten()
            .filter(|h| !dismissed.contains(&h.key(server)))
            .collect()
    }

    /// The Seerr to connect with the Jellyfin account without asking: one that belongs to the
    /// server, or the one whose sign-in has ended. Not after somebody said no to it.
    pub fn automatic<'a>(
        &'a self,
        cfg: &'a Config,
        server: &str,
        account: &str,
    ) -> Option<&'a str> {
        match &self.seerr {
            SeerrState::Found(at) => (!refused(cfg, server)).then_some(at),
            SeerrState::SignedOut => Some(cfg.requests.address(account)).filter(|a| !a.is_empty()),
            _ => None,
        }
    }
}

/// Versions before 3.6 kept a "not now" under the same name.
fn refusal(server: &str) -> String {
    format!("seerr found {server}")
}

/// Whether somebody said no to the Seerr of this server.
pub fn refused(cfg: &Config, server: &str) -> bool {
    cfg.dismissed_hints.contains(&refusal(server))
}

/// Keeps a no: this Seerr is neither connected by itself nor recommended any more.
pub fn refuse(cfg: &mut Config, server: &str) {
    if !refused(cfg, server) {
        cfg.dismissed_hints.push(refusal(server));
    }
}

/// Connected: what was said about it before is over.
pub fn welcome(cfg: &mut Config, server: &str) {
    let old = [Hint::SignIn.key(server), refusal(server)];
    cfg.dismissed_hints.retain(|k| !old.contains(k));
}

/// How somebody signs in to Seerr.
#[derive(Clone)]
pub enum SignIn {
    /// With the Jellyfin session there is, through Quick Connect.
    Jellyfin,
    Password {
        user: String,
        password: String,
    },
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Jellyfin => "Jellyfin",
            Self::Password { .. } => "Password",
        })
    }
}

/// Signing in to Seerr, from wherever somebody started it.
#[derive(Default)]
pub struct Link {
    load: Load<Seerr>,
    quick: bool,
    /// Whether it was tried since the start, by itself or by somebody.
    tried: bool,
    /// Nobody asked for the sign-in that is or was under way.
    alone: bool,
    /// What went wrong the last time.
    pub error: String,
}

impl Link {
    /// The kind of sign-in that is under way.
    pub fn busy(&self) -> Option<bool> {
        self.load.is_pending().then_some(self.quick)
    }

    /// It was tried and didn't work, so somebody has to be told.
    pub fn gave_up(&self) -> bool {
        self.tried && !self.load.is_pending()
    }

    /// Connects with the Jellyfin account by itself, once per start.
    pub fn automatic(&mut self, rt: &Rt, client: &Client, address: &str) {
        if !self.tried {
            self.start(rt, client, address, SignIn::Jellyfin);
            self.alone = true;
        }
    }

    pub fn alone(&self) -> bool {
        self.alone
    }

    pub fn start(&mut self, rt: &Rt, client: &Client, address: &str, how: SignIn) -> bool {
        if self.load.is_pending() {
            return false;
        }
        self.error.clear();
        (self.tried, self.alone) = (true, false);
        self.quick = matches!(how, SignIn::Jellyfin);
        let (client, address) = (client.clone(), address.trim().to_owned());
        self.load = rt.load(async move {
            match how {
                SignIn::Jellyfin => Seerr::sign_in_with(&address, &client).await,
                SignIn::Password { user, password } => {
                    Seerr::sign_in(&address, &user, &password).await
                }
            }
        });
        true
    }

    /// Call once per frame. Keeps the session and returns what to tell once it is decided.
    pub fn poll(&mut self, cfg: &mut Config, account: &str) -> Option<Result<(), String>> {
        let kept = match self.load.take()? {
            Ok(session) if cfg.requests.remember(&session, account) => Ok(()),
            Ok(_) => Err(tr("Windows didn't keep the sign-in.").to_owned()),
            Err(e) => Err(self.why(&e)),
        };
        if let Err(e) = &kept {
            self.error.clone_from(e);
        }
        Some(kept)
    }

    fn why(&self, e: &Error) -> String {
        match e {
            // An older Seerr, or Quick Connect is off on one of the two.
            Error::Unauthorized | Error::Forbidden | Error::NotFound | Error::Server(_)
                if self.quick =>
            {
                tr("That isn't possible with this Seerr or server. Use your password instead.")
                    .into()
            }
            Error::Unauthorized => tr("Seerr didn't accept the name and password.").into(),
            Error::Unreachable | Error::Timeout => tr("Seerr doesn't answer right now.").into(),
            e => crate::i18n::error(e),
        }
    }
}

#[derive(Default)]
pub struct Services {
    check: Load<Status>,
    /// The Seerr address the check is about.
    about: String,
}

impl Services {
    /// Call once per frame. Starts a check when there is none for the current settings.
    pub fn tick(&mut self, client: &Client, rt: &Rt, cfg: &mut Config, account: &str) {
        // A sign-in from 2.0.0 has no owner yet.
        if cfg.requests.owner.is_empty() && !cfg.requests.seerr.is_empty() {
            account.clone_into(&mut cfg.requests.owner);
        }
        let address = cfg.requests.address(account);
        if self.check.is_idle() || self.about != address {
            address.clone_into(&mut self.about);
            let (client, session) = (client.clone(), cfg.requests.session(account));
            let connected = !self.about.is_empty();
            self.check = rt.fetch(async move {
                let seerr = async {
                    match session {
                        Some(s) => match s.check().await {
                            SeerrAnswer::SignedIn => SeerrState::SignedIn,
                            SeerrAnswer::SignedOut => SeerrState::SignedOut,
                            SeerrAnswer::Unreachable => SeerrState::Unreachable,
                        },
                        // Connected before, but the sign-in is gone.
                        None if connected => SeerrState::SignedOut,
                        None => find_seerr(client.base())
                            .await
                            .map_or(SeerrState::None, SeerrState::Found),
                    }
                };
                let (gelato, seerr) = tokio::join!(client.gelato(), seerr);
                Ok(Status { gelato, seerr })
            });
        }
        self.check.poll();
    }

    /// `None` while the check runs.
    pub fn status(&self) -> Option<&Status> {
        self.check.ready()
    }

    pub fn again(&mut self) {
        self.check = Load::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(gelato: Presence, seerr: SeerrState) -> Status {
        Status { gelato, seerr }
    }

    #[test]
    fn hints_only_at_what_is_known_to_be_missing_and_only_until_dismissed() {
        let none = status(Presence::Absent, SeerrState::None);
        assert_eq!(none.hints("s", &[]), [Hint::NoGelato, Hint::NoSeerr]);
        let gone = [Hint::NoGelato.key("s"), Hint::NoSeerr.key("s")];
        assert!(none.hints("s", &gone).is_empty());
        // Another server has its own.
        assert_eq!(none.hints("other", &gone).len(), 2);
        for quiet in [
            SeerrState::Found("a".into()),
            SeerrState::SignedIn,
            SeerrState::Unreachable,
        ] {
            assert!(status(Presence::Unknown, quiet).hints("s", &[]).is_empty());
        }
    }

    #[test]
    fn connects_by_itself_unless_somebody_said_no() {
        let mut cfg = Config::default();
        let of = |state, cfg: &Config| {
            let status = status(Presence::Unknown, state);
            status.automatic(cfg, "s", "a").map(str::to_owned)
        };
        let found = || SeerrState::Found("https://r.example".into());
        assert_eq!(of(found(), &cfg).as_deref(), Some("https://r.example"));
        for nothing in [
            SeerrState::None,
            SeerrState::SignedIn,
            SeerrState::Unreachable,
            // Signed out of what isn't known.
            SeerrState::SignedOut,
        ] {
            assert_eq!(of(nothing, &cfg), None);
        }
        refuse(&mut cfg, "s");
        refuse(&mut cfg, "s");
        assert_eq!((of(found(), &cfg), cfg.dismissed_hints.len()), (None, 1));
        // Connecting it by hand takes the no back.
        welcome(&mut cfg, "other");
        assert!(refused(&cfg, "s"));
        welcome(&mut cfg, "s");
        assert!(of(found(), &cfg).is_some());
        // A sign-in that ended is renewed where it was, but not in the name of somebody else.
        (cfg.requests.seerr, cfg.requests.owner) = ("https://mine.example".into(), "a".into());
        let ended = of(SeerrState::SignedOut, &cfg);
        assert_eq!(ended.as_deref(), Some("https://mine.example"));
        cfg.requests.owner = "b".into();
        assert_eq!(of(SeerrState::SignedOut, &cfg), None);
    }
}
