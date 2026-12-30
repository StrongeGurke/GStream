//! Whether Gelato and Seerr are there, asked once after signing in and again when the connection
//! with Seerr changes. Everything works without them; this only decides what is offered.

use gstream_api::Client;
use gstream_api::services::{Presence, SeerrAnswer, find_seerr};

use crate::config::Config;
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
    SeerrFound(String),
    SignIn,
}

impl Hint {
    /// What is remembered once it was dismissed, for this server.
    pub fn key(&self, server: &str) -> String {
        let what = match self {
            Hint::NoGelato => "gelato",
            Hint::NoSeerr => "seerr",
            // News for somebody who only said that there is none.
            Hint::SeerrFound(_) => "seerr found",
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
            SeerrState::Found(at) => Some(Hint::SeerrFound(at.clone())),
            SeerrState::SignedOut => Some(Hint::SignIn),
            SeerrState::SignedIn | SeerrState::Unreachable => None,
        };
        [gelato, seerr]
            .into_iter()
            .flatten()
            .filter(|h| !dismissed.contains(&h.key(server)))
            .collect()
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
        // But one that turns up later is news.
        let found = status(Presence::Present, SeerrState::Found("a".into()));
        assert_eq!(found.hints("s", &gone), [Hint::SeerrFound("a".into())]);
        for quiet in [SeerrState::SignedIn, SeerrState::Unreachable] {
            assert!(status(Presence::Unknown, quiet).hints("s", &[]).is_empty());
        }
    }
}
