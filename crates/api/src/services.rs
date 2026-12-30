//! Which of the optional server side services are there: the Gelato plugin and Seerr. Each check is
//! one request with a short timeout, so that a service that is missing or hangs costs nothing.

use std::time::Duration;

use reqwest::{Method, Url, header};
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
        match self.gelato_once().await {
            // A server that just woke up or a hiccup of its proxy.
            Presence::Unknown => {
                tokio::time::sleep(AGAIN).await;
                self.gelato_once().await
            }
            clear => clear,
        }
    }

    async fn gelato_once(&self) -> Presence {
        let request = self
            .request(Method::GET, "/gelato/meta/none/none")
            .timeout(patience());
        let Ok(res) = request.send().await else {
            return Presence::Unknown;
        };
        // A proxy in between answers with pages of its own.
        let page = res
            .header(header::CONTENT_TYPE)
            .is_some_and(|t| t.starts_with("text/html"));
        match res.status().as_u16() {
            200 | 400 if !page => Presence::Present,
            404 if !page => Presence::Absent,
            // 401 and 403 only say something about the sign-in, not about the plugin.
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

/// Names people give a Seerr beside their Jellyfin, by its own documentation and its earlier names.
const NAMES: [&str; 5] = ["seerr", "request", "requests", "jellyseerr", "overseerr"];
/// Endings of names that only exist in the own network.
const HOME: [&str; 5] = [".local", ".lan", ".home", ".internal", ".home.arpa"];

/// The domain that everything on it belongs to the same people as `host`, or `None` where that
/// can't be told. `media.example.co.uk` and `media.name.duckdns.org` are theirs up to
/// `example.co.uk` and `name.duckdns.org`; what is above belongs to everybody.
fn own_domain(host: &str) -> Option<&str> {
    if let Some(end) = HOME.iter().find(|e| host.ends_with(**e)) {
        return host.contains('.').then_some(&end[1..]);
    }
    let known = psl::suffix(host.as_bytes()).is_some_and(|s| s.is_known());
    let domain = psl::domain_str(host).filter(|_| known)?;
    (!domain.ends_with(".onion")).then_some(domain)
}

/// Where a Seerr that belongs to this Jellyfin server may be, the likeliest first: at its usual
/// port on the same host, and under a few usual names on the same domain. Never anywhere a
/// stranger could wait for a password, and outside of the own network only encrypted.
fn beside(server: &str) -> Vec<String> {
    let Ok(url) = Url::parse(server) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut same = url.clone();
    same.set_path("");
    if same.set_port(Some(SEERR_PORT)).is_ok() {
        out.extend(seerr_address(same.as_str()));
    }
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if url.domain().is_some()
        && let Some(own) = own_domain(host)
    {
        // Beside the server's name, or below it if that is all of the domain.
        let parent = match host.split_once('.') {
            Some((_, parent)) if host != own => parent,
            _ => host,
        };
        let scheme = if net::is_local(server) {
            url.scheme()
        } else {
            "https"
        };
        let names = NAMES.iter().map(|n| format!("{scheme}://{n}.{parent}"));
        let known: Vec<String> = names
            .filter(|a| Url::parse(a).is_ok_and(|a| a.host_str() != Some(host)))
            .filter_map(|a| seerr_address(&a).ok())
            .collect();
        out.extend(known);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Seerr,
    Other,
    /// It hung or is overloaded, so it is worth another try.
    Unclear,
}

/// Asks for the version, which Seerr tells everybody. The request has nothing of the user in it
/// and never ends up at another host.
async fn ask(base: &str, patience: Duration) -> Answer {
    let request = net::request_here(&format!("{base}/api/v1/status")).timeout(patience);
    let res = match request.send().await {
        Ok(res) => res,
        Err(Error::Timeout) => return Answer::Unclear,
        Err(_) => return Answer::Other,
    };
    match res.status().as_u16() {
        200 => {}
        429 | 500..600 => return Answer::Unclear,
        _ => return Answer::Other,
    }
    let Ok(body) = read(res, 64 << 10).await else {
        return Answer::Other;
    };
    let status: Value = serde_json::from_slice(&body).unwrap_or_default();
    // Other programs have a version too, but not together with this.
    if status["version"].is_string() && status["commitTag"].is_string() {
        Answer::Seerr
    } else {
        Answer::Other
    }
}

/// How long a likelier address may still take once another one has answered.
const GRACE: Duration = Duration::from_millis(500);
const AGAIN: Duration = Duration::from_secs(2);

/// Asks all at the same time. Returns the first in order that is one, and which to try again.
async fn first(candidates: &[String], patience: Duration) -> (Option<String>, Vec<String>) {
    let mut asked = tokio::task::JoinSet::new();
    for (n, base) in candidates.iter().cloned().enumerate() {
        asked.spawn(async move { (n, ask(&base, patience).await) });
    }
    let mut answers = vec![None; candidates.len()];
    let mut until = None;
    loop {
        let next = async {
            match until {
                Some(at) => tokio::time::timeout_at(at, asked.join_next())
                    .await
                    .unwrap_or_default(),
                None => asked.join_next().await,
            }
        };
        let Some(done) = next.await else { break };
        let Ok((n, answer)) = done else { continue };
        answers[n] = Some(answer);
        if answer == Answer::Seerr {
            until.get_or_insert(tokio::time::Instant::now() + GRACE);
        }
        // Nothing better can come any more.
        let best = answers.iter().position(|a| *a == Some(Answer::Seerr));
        if best.is_some_and(|b| answers[..b].iter().all(Option::is_some)) {
            break;
        }
    }
    let with = |wanted: Answer| {
        let all = candidates.iter().zip(&answers);
        all.filter(move |(_, a)| **a == Some(wanted))
            .map(|(c, _)| c.clone())
    };
    let found = with(Answer::Seerr).next();
    let again = with(Answer::Unclear).collect();
    (found, again)
}

/// Looks for the Seerr that belongs to this Jellyfin server, at a handful of addresses. Nothing of
/// the user is sent.
pub async fn find_seerr(server: &str) -> Option<String> {
    let patience = match net::route() {
        net::Route::Proxy(_) => Duration::from_secs(30),
        _ => Duration::from_secs(5),
    };
    let (found, again) = first(&beside(server), patience).await;
    if found.is_some() || again.is_empty() {
        return found;
    }
    tokio::time::sleep(AGAIN).await;
    first(&again, patience).await.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceInfo;
    use crate::client::tests::{serve, serve_raw};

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

    #[tokio::test]
    async fn a_page_of_a_proxy_says_nothing_about_gelato() {
        for status in ["200 OK", "400 Bad Request", "404 Not Found"] {
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi"
            );
            let (base, _seen) = serve_raw(answer).await;
            let device = DeviceInfo {
                name: "t".into(),
                id: "t".into(),
                version: "0",
            };
            let client = Client::new(&base, device).unwrap();
            assert_eq!(client.gelato_once().await, Presence::Unknown, "{status}");
        }
    }

    #[test]
    fn looks_for_seerr_only_where_a_password_may_go() {
        let names = |domain: &str| NAMES.map(|n| format!("https://{n}.{domain}")).to_vec();
        let all = |first: &str, domain: &str| {
            let mut all = vec![first.to_owned()];
            all.extend(names(domain));
            all
        };
        assert_eq!(
            beside("https://media.example.com/jellyfin"),
            all("https://media.example.com:5055", "example.com")
        );
        // The domain itself: only below it.
        assert_eq!(
            beside("https://example.co.uk"),
            all("https://example.co.uk:5055", "example.co.uk")
        );
        // Everybody can have a name beside these.
        assert_eq!(
            beside("https://name.duckdns.org:8920"),
            all("https://name.duckdns.org:5055", "name.duckdns.org")
        );
        assert_eq!(
            beside("https://tv.name.duckdns.org"),
            all("https://tv.name.duckdns.org:5055", "name.duckdns.org")
        );
        // Deeper names stay on their own level.
        assert_eq!(
            beside("https://tv.home.example.com")[1],
            "https://seerr.home.example.com"
        );
        // Never without encryption outside.
        assert_eq!(
            beside("http://media.example.com:8096"),
            names("example.com")
        );
        for own in [
            "http://192.168.1.10:8096",
            "http://nas:8096",
            "http://[fd00::1]:8096",
        ] {
            assert_eq!(beside(own).len(), 1, "{own}");
        }
        assert_eq!(
            beside("http://jellyfin.lan:8096")[..2],
            ["http://jellyfin.lan:5055", "http://seerr.lan"]
        );
        assert!(beside("http://abcdefghijklmnop.onion").len() <= 1);
        assert!(beside("nonsense").is_empty());
        // The server itself is never one of them.
        assert_eq!(beside("https://request.example.com").len(), 5);
    }

    const STATUS: &str = r#"{"version":"3.5.2","commitTag":"local"}"#;

    #[tokio::test]
    async fn only_a_real_answer_of_seerr_counts_and_the_likeliest_wins() {
        let (seerr, mut seen) = serve("200 OK", STATUS).await;
        let (second, _s) = serve("200 OK", STATUS).await;
        let (page, _p) = serve("200 OK", "<html>").await;
        let (jellyfin, _j) = serve("200 OK", r#"{"version":"12"}"#).await;
        let (gone, _g) = serve("404 Not Found", STATUS).await;
        let list = [page, jellyfin, gone, seerr.clone(), second];
        let wait = Duration::from_secs(5);
        assert_eq!(first(&list, wait).await, (Some(seerr), vec![]));
        let request = seen.recv().await.unwrap().to_lowercase();
        assert!(request.starts_with("get /api/v1/status "));
        for secret in ["authorization", "cookie", "token", "x-emby"] {
            assert!(!request.contains(secret), "{request}");
        }
    }

    #[tokio::test]
    async fn one_that_hangs_holds_nobody_up() {
        // Accepts and never answers, like a port behind some proxies.
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hangs = format!("http://{}", silent.local_addr().unwrap());
        let (seerr, _s) = serve("200 OK", STATUS).await;
        let begun = std::time::Instant::now();
        let list = [hangs.clone(), seerr.clone()];
        let (found, _) = first(&list, Duration::from_secs(20)).await;
        assert_eq!(found, Some(seerr));
        assert!(begun.elapsed() < Duration::from_secs(4));
        // Alone it is worth a second try, as is one that is overloaded.
        let (busy, _b) = serve("503 Service Unavailable", "").await;
        let list = [hangs, busy];
        let (found, again) = first(&list, Duration::from_millis(300)).await;
        assert_eq!((found, again), (None, list.to_vec()));
    }

    #[tokio::test]
    async fn a_redirect_leads_nowhere_else() {
        let (seerr, mut seen) = serve("200 OK", STATUS).await;
        let elsewhere = seerr.replace("127.0.0.1", "localhost");
        let (base, _seen) = serve_raw(format!(
            "HTTP/1.1 302 Found\r\nLocation: {elsewhere}/api/v1/status\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ))
        .await;
        assert_eq!(ask(&base, Duration::from_secs(5)).await, Answer::Other);
        assert!(seen.try_recv().is_err());
    }

    /// Needs `GSTREAM_TEST_FIND`, the address of a Jellyfin server with a Seerr beside it.
    #[tokio::test]
    #[ignore = "asks a real server"]
    async fn finds_the_seerr_of_a_real_server() {
        let server = std::env::var("GSTREAM_TEST_FIND").unwrap();
        let begun = std::time::Instant::now();
        let found = find_seerr(&server).await;
        println!("{found:?} after {:?}", begun.elapsed());
        assert!(found.is_some());
    }
}
