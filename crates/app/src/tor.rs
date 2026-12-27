//! Tor mode: keeps `gstream_tor` in line with the settings and tells everybody how it is doing.

use std::sync::{Mutex, MutexGuard, PoisonError};

use gstream_api::net::{self, Route};
use gstream_api::{Client, Relay};
use gstream_tor::{Options, Tor};
use serde::{Deserialize, Serialize};

pub use gstream_tor::{Status, Trouble};

use crate::task::Rt;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TorMode {
    pub enabled: bool,
    /// Stay blocked while Tor doesn't work, instead of turning Tor mode off after a while.
    pub kill_switch: bool,
    /// Allow servers without encryption.
    pub plain: bool,
}

impl Default for TorMode {
    fn default() -> Self {
        Self {
            enabled: false,
            kill_switch: true,
            plain: false,
        }
    }
}

struct Running {
    tor: Option<Tor>,
    relay: Option<Relay>,
}

static RUNNING: Mutex<Running> = Mutex::new(Running {
    tor: None,
    relay: None,
});

fn running() -> MutexGuard<'static, Running> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Call before the first request and once per frame. Both directions take effect right away.
pub fn apply(rt: &Rt, mode: &TorMode) {
    let mut r = running();
    let options = Options {
        kill_switch: mode.kill_switch,
        plain: mode.plain,
    };
    match (&r.tor, mode.enabled) {
        (None, true) => {
            let ctx = rt.ctx.clone();
            let _inside = rt.enter();
            let dir = crate::config::tor_dir();
            r.tor = Some(Tor::on(dir, options, move || ctx.request_repaint()));
        }
        (Some(tor), true) => tor.set_options(options),
        (Some(_), false) => {
            r.relay = None;
            if let Some(tor) = r.tor.take() {
                tor.off();
            }
        }
        (None, false) => {}
    }
}

pub fn status() -> Status {
    running().tor.as_ref().map_or(Status::Off, Tor::status)
}

/// Another way through the network.
pub fn renew() {
    if let Some(t) = &running().tor {
        t.renew();
    }
}

pub fn retry() {
    if let Some(t) = &running().tor {
        t.retry();
    }
}

/// What the player opens instead of `url`, and the proxy it has to use. Outside of Tor mode that
/// is the address itself.
pub fn media(rt: &Rt, client: &Client, url: &str) -> (String, Option<String>) {
    let mut r = running();
    if r.tor.is_none() && net::route() == Route::Direct {
        return (url.to_owned(), None);
    }
    if r.relay.is_none() {
        let start = async { Relay::start(gstream_tor::random()?).await };
        match rt.block(start) {
            Ok(relay) => r.relay = Some(relay),
            Err(e) => log::error!("no media relay: {e}"),
        }
    }
    match &r.relay {
        Some(relay) => (relay.url(client, url), Some(relay.proxy())),
        // Leads nowhere, which is better than past Tor.
        None => (
            "http://127.0.0.1:9/".into(),
            Some("http://127.0.0.1:9".into()),
        ),
    }
}
