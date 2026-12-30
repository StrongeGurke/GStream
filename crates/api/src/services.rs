//! Which of the optional server side services are there: the Gelato plugin and Seerr. Each check is
//! one request with a short timeout, so that a service that is missing or hangs costs nothing.

use std::time::Duration;

use reqwest::{Method, Url};
use serde_json::Value;

use crate::discover::{Seerr, read, seerr_address};
use crate::{Client, Error, net};

/// Where Seerr listens unless somebody moved it.
const SEERR_PORT: u16 = 5055;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    Present,
    Absent,
    /// The server didn't give a clear answer. Nothing is hidden or suggested then.
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeerrAnswer {
    SignedIn,
    /// It answers, but the session is over.
    SignedOut,
    Unreachable,
}

fn patience() -> Duration {
    Duration::from_secs(match net::route() {
        net::Route::Proxy(_) => 45,
        _ => 8,
    })
}

impl Client {
    /// Gelato has one address for people without administrator rights. A request that can't be
    /// valid is refused by the plugin (400) and unknown without it (404), and starts nothing.
    pub async fn gelato(&self) -> Presence {
        let request = self
            .request(Method::GET, "/gelato/meta/none/none")
            .timeout(patience());
        match request.send().await.map(|r| r.status().as_u16()) {
            Ok(200 | 400) => Presence::Present,
            Ok(404) => Presence::Absent,
            _ => Presence::Unknown,
        }
    }
}

impl Seerr {
    pub async fn check(&self) -> SeerrAnswer {
        let request = self.request(Method::GET, "/auth/me").timeout(patience());
        match request.send().await.map(|r| r.status().as_u16()) {
            Ok(200..300) => SeerrAnswer::SignedIn,
            Ok(401 | 403) => SeerrAnswer::SignedOut,
            _ => SeerrAnswer::Unreachable,
        }
    }
}

/// The address Seerr would have beside this Jellyfin server.
fn beside(server: &str) -> Option<String> {
    let mut url = Url::parse(server).ok()?;
    url.set_port(Some(SEERR_PORT)).ok()?;
    url.set_path("");
    seerr_address(url.as_str()).ok()
}

async fn status_of(base: &str) -> Result<bool, Error> {
    let url = format!("{base}/api/v1/status");
    let res = net::request(Method::GET, &url)
        .timeout(patience())
        .send()
        .await?;
    if !res.status().is_success() {
        return Ok(false);
    }
    let status: Value = serde_json::from_slice(&read(res, 64 << 10).await?).unwrap_or_default();
    Ok(status["version"].is_string())
}

/// Looks for a Seerr on the same host as the Jellyfin server. Nothing of the user is sent.
pub async fn find_seerr(server: &str) -> Option<String> {
    let base = beside(server)?;
    status_of(&base).await.ok()?.then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceInfo;
    use crate::client::tests::serve;

    async fn gelato(status: &'static str) -> Presence {
        let (base, _seen) = serve(status, "{}").await;
        let device = DeviceInfo {
            name: "t".into(),
            id: "t".into(),
            version: "0",
        };
        Client::new(&base, device).unwrap().gelato().await
    }

    #[tokio::test]
    async fn tells_whether_gelato_is_there() {
        assert_eq!(gelato("400 Bad Request").await, Presence::Present);
        assert_eq!(gelato("404 Not Found").await, Presence::Absent);
        assert_eq!(gelato("503 Service Unavailable").await, Presence::Unknown);
        assert_eq!(gelato("401 Unauthorized").await, Presence::Unknown);
    }

    #[tokio::test]
    async fn tells_how_seerr_answers() {
        for (status, answer) in [
            ("200 OK", SeerrAnswer::SignedIn),
            ("403 Forbidden", SeerrAnswer::SignedOut),
            ("502 Bad Gateway", SeerrAnswer::Unreachable),
        ] {
            let (base, _seen) = serve(status, "{}").await;
            assert_eq!(Seerr::resume(&base, "").check().await, answer);
        }
        // Nobody listens.
        let gone = Seerr::resume("http://127.0.0.1:1", "");
        assert_eq!(gone.check().await, SeerrAnswer::Unreachable);
    }

    #[test]
    fn looks_for_seerr_only_where_a_password_may_go() {
        assert_eq!(
            beside("https://media.example.com/jellyfin").as_deref(),
            Some("https://media.example.com:5055")
        );
        assert_eq!(
            beside("http://192.168.1.10:8096").as_deref(),
            Some("http://192.168.1.10:5055")
        );
        assert_eq!(beside("http://media.example.com:8096"), None);
    }
}
