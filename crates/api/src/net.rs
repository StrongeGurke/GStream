//! The only way to the network. Every request, socket and stream of GStream starts here, so one
//! switch decides for all of them at once and nothing can be forgotten.
//!
//! Changing the route ends everything that still uses the old one: running requests fail, idle
//! connections close, sockets disconnect. Without a route nothing leaves the app at all.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::Duration;

use reqwest::{Method, StatusCode, Url, header};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;

use crate::error::{Error, Result};

/// What other servers see of this program. Without the version: they have no use for it, and yours
/// gets it with the sign-in anyway.
pub const USER_AGENT: &str = "GStream";

/// A SOCKS5 proxy on this PC that only GStream has the password for. It gets names, never
/// addresses, so nothing is looked up outside of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    pub addr: SocketAddr,
    pub user: String,
    pub password: String,
    /// Allow servers without encryption. Whoever runs the other end of the proxy could read along.
    pub plain: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Direct,
    /// Everything fails at once with `Error::Blocked`.
    Closed,
    Proxy(Proxy),
}

struct State {
    route: Route,
    /// Counts the changes of the route.
    epoch: u64,
    http: Http,
}

#[derive(Clone)]
struct Http {
    /// For reading. Follows redirects to other servers, but without credentials.
    get: reqwest::Client,
    /// For everything with a body, which stays on the server it was meant for.
    send: reqwest::Client,
}

struct Net {
    state: RwLock<State>,
    changed: watch::Sender<u64>,
}

static NET: LazyLock<Net> = LazyLock::new(|| Net {
    state: RwLock::new(State {
        route: Route::Direct,
        epoch: 0,
        http: Http::new(&Route::Direct).expect("the system's TLS is available"),
    }),
    changed: watch::Sender::new(0),
});

static ENCRYPTED_ONLY: AtomicBool = AtomicBool::new(false);

/// From now on, nothing without encryption leaves the home network. Turning it on ends everything
/// that is open already, as a change of the route does: sockets and streams checked the address
/// only when they started.
pub fn set_encrypted_only(on: bool) {
    if ENCRYPTED_ONLY.swap(on, Ordering::Relaxed) == on || !on {
        return;
    }
    let mut s = NET.state.write().unwrap_or_else(|e| e.into_inner());
    // Without idle connections. Nothing at all rather than the old ones.
    match Http::new(&s.route) {
        Ok(http) => s.http = http,
        Err(_) => s.route = Route::Closed,
    }
    s.epoch += 1;
    let epoch = s.epoch;
    drop(s);
    NET.changed.send_replace(epoch);
}

fn unencrypted_outside_home(url: &Url) -> bool {
    exposed(url) && !is_local(url.as_str())
}

/// Whether the user's own choice forbids this address.
fn insecure(url: &Url) -> bool {
    ENCRYPTED_ONLY.load(Ordering::Relaxed) && unencrypted_outside_home(url)
}

/// Takes effect at once. Setting the same route again changes nothing.
pub fn set_route(route: Route) -> Result<()> {
    if NET.state.read().unwrap_or_else(|e| e.into_inner()).route == route {
        return Ok(());
    }
    // If this fails, better nothing than something unexpected.
    let (http, route, failed) = match Http::new(&route) {
        Ok(http) => (http, route, None),
        Err(e) => (Http::new(&Route::Closed)?, Route::Closed, Some(e)),
    };
    let mut s = NET.state.write().unwrap_or_else(|e| e.into_inner());
    s.route = route;
    s.http = http;
    s.epoch += 1;
    let epoch = s.epoch;
    drop(s);
    NET.changed.send_replace(epoch);
    failed.map_or(Ok(()), Err)
}

pub fn route() -> Route {
    let s = NET.state.read().unwrap_or_else(|e| e.into_inner());
    s.route.clone()
}

/// One request on a route that isn't in use yet, to try it out.
pub async fn ask(route: Route, url: &str) -> Result<Vec<u8>> {
    #[cfg(target_os = "android")]
    android::ready().await;
    let res = Http::new(&route)?.get.get(url).send().await?;
    if !res.status().is_success() {
        return Err(Error::Server(res.status().as_u16()));
    }
    Ok(res.bytes().await?.to_vec())
}

/// Changes whenever the route does.
pub fn epoch() -> u64 {
    NET.state.read().unwrap_or_else(|e| e.into_inner()).epoch
}

/// Waits until the route isn't the one of `epoch` any more.
pub async fn changed(epoch: u64) {
    let mut rx = NET.changed.subscribe();
    let _ = rx.wait_for(|now| *now != epoch).await;
}

/// Runs something that belongs to one route and ends it together with that.
async fn during<T>(epoch: u64, f: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::select! {
        biased;
        () = changed(epoch) => Err(Error::Interrupted),
        r = f => r,
    }
}

impl Http {
    fn new(route: &Route) -> Result<Self> {
        let slow = matches!(route, Route::Proxy(_));
        let base = || {
            let b = reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(Duration::from_secs(if slow { 45 } else { 8 }))
                .timeout(Duration::from_secs(if slow { 90 } else { 30 }))
                .pool_idle_timeout(Duration::from_secs(90))
                // Would tell other servers the address of the user's server.
                .referer(false);
            // HTTP/2 keeps its connection when the player jumps. A new one takes seconds here.
            let web = || {
                let mut c = tls();
                c.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
                c
            };
            Ok::<_, Error>(match route {
                // The system's TLS, named because both are built in.
                #[cfg(not(target_os = "android"))]
                Route::Direct => b.tls_backend_native(),
                #[cfg(target_os = "android")]
                Route::Direct => b.tls_backend_preconfigured(web()),
                // Requests are refused before they get here. If one was forgotten, it ends in a
                // proxy that can't exist.
                Route::Closed => b.proxy(reqwest::Proxy::all("socks5h://127.0.0.1:0")?),
                Route::Proxy(p) => b
                    // `h`: names are resolved by the proxy.
                    .proxy(
                        reqwest::Proxy::all(format!("socks5h://{}", p.addr))?
                            .basic_auth(&p.user, &p.password),
                    )
                    .tls_backend_preconfigured(web()),
            })
        };
        let plain = match route {
            Route::Proxy(p) => p.plain,
            _ => true,
        };
        let get = reqwest::redirect::Policy::custom(move |a| {
            if (!plain && exposed(a.url())) || insecure(a.url()) {
                return a.error(Exposed);
            }
            if a.previous().len() > 8 {
                return a.error(TooMany);
            }
            a.follow()
        });
        let send = reqwest::redirect::Policy::custom(move |a| {
            let same = a
                .previous()
                .last()
                .is_some_and(|p| p.host() == a.url().host());
            if !same || a.previous().len() > 3 || (!plain && exposed(a.url())) || insecure(a.url())
            {
                return a.error(TooMany);
            }
            a.follow()
        });
        Ok(Self {
            get: base()?.redirect(get).build()?,
            send: base()?.redirect(send).build()?,
        })
    }
}

#[derive(Debug)]
struct Exposed;
#[derive(Debug)]
struct TooMany;
impl std::fmt::Display for Exposed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not encrypted")
    }
}
impl std::fmt::Display for TooMany {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("redirect not followed")
    }
}
impl std::error::Error for Exposed {}
impl std::error::Error for TooMany {}

/// Without encryption and not to an onion service, which has its own.
fn exposed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "ws")
        && !url
            .host_str()
            .is_some_and(|h| h.trim_end_matches('.').ends_with(".onion"))
}

/// TLS for the proxy route. Windows' own would fetch missing certificates and revocation lists by
/// itself, past the proxy. It still decides which authorities count.
fn tls() -> rustls::ClientConfig {
    static CONFIG: LazyLock<rustls::ClientConfig> = LazyLock::new(|| {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .expect("aws-lc supports TLS 1.2 and 1.3");
        #[cfg(target_os = "android")]
        return config
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(android::Verifier::new(provider)))
            .with_no_client_auth();
        #[cfg(not(target_os = "android"))]
        {
            let _ = provider;
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            // Private authorities are only known to Windows.
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            config.with_root_certificates(roots).with_no_client_auth()
        }
    });
    CONFIG.clone()
}

#[cfg(target_os = "android")]
pub use android::set_system_roots;

/// Android's certificate authorities. Rust can't ask for them by itself, and reading them takes
/// Java a moment, so the app does that beside its start and the first handshake waits for it.
#[cfg(target_os = "android")]
mod android {
    use std::sync::{Arc, LazyLock, OnceLock};

    use rustls::client::WebPkiServerVerifier;
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::CryptoProvider;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, Error, SignatureScheme};

    static ROOTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();

    /// Has to be called once, or no encrypted connection ever opens. Empty if they couldn't be
    /// read.
    pub fn set_system_roots(certificates: Vec<Vec<u8>>) {
        let _ = ROOTS.set(certificates);
    }

    /// Until the authorities are there. Before a request starts, so that this doesn't count as a
    /// server that takes too long.
    pub async fn ready() {
        if ROOTS.get().is_none() {
            let _ = tokio::task::spawn_blocking(|| ROOTS.wait().len()).await;
        }
    }

    type Inner =
        LazyLock<Arc<WebPkiServerVerifier>, Box<dyn FnOnce() -> Arc<WebPkiServerVerifier> + Send>>;

    /// Checks everything rustls' own verifier checks, by being it: only made at the first use.
    pub struct Verifier {
        inner: Inner,
        provider: Arc<CryptoProvider>,
    }

    impl std::fmt::Debug for Verifier {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Verifier")
        }
    }

    impl Verifier {
        pub fn new(provider: Arc<CryptoProvider>) -> Self {
            let with = provider.clone();
            Self {
                inner: LazyLock::new(Box::new(move || {
                    let mut roots = rustls::RootCertStore::empty();
                    // Has the public authorities, the ones the user added, and leaves out the
                    // ones the user switched off. The built-in list only if it couldn't be read.
                    let system = ROOTS.wait().iter().cloned();
                    roots.add_parsable_certificates(system.map(Into::into));
                    if roots.is_empty() {
                        log::warn!(
                            "no certificate authorities from Android, using the built-in ones"
                        );
                        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
                    }
                    WebPkiServerVerifier::builder_with_provider(Arc::new(roots), with)
                        .build()
                        .expect("there are authorities")
                })),
                provider,
            }
        }
    }

    impl ServerCertVerifier for Verifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            intermediates: &[CertificateDer<'_>],
            server_name: &ServerName<'_>,
            ocsp_response: &[u8],
            now: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            self.inner.verify_server_cert(
                end_entity,
                intermediates,
                server_name,
                ocsp_response,
                now,
            )
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            self.inner.verify_tls12_signature(message, cert, dss)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            self.inner.verify_tls13_signature(message, cert, dss)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            // Known without the authorities: asked for before the server says anything.
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }
}

/// A request that belongs to the route it was made for.
pub(crate) struct Request {
    inner: reqwest::RequestBuilder,
    epoch: u64,
}

/// The answer to it. Reading the body ends with the route as well.
#[derive(Debug)]
pub(crate) struct Answer {
    inner: reqwest::Response,
    epoch: u64,
}

pub(crate) fn request(method: Method, url: &str) -> Request {
    let s = NET.state.read().unwrap_or_else(|e| e.into_inner());
    let reads = method == Method::GET || method == Method::HEAD;
    let http = if reads { &s.http.get } else { &s.http.send };
    Request {
        inner: http.request(method, url),
        epoch: s.epoch,
    }
}

/// For reading something that has to come from this very server: a redirect to another one is an
/// error instead of a request there.
pub(crate) fn request_here(url: &str) -> Request {
    let s = NET.state.read().unwrap_or_else(|e| e.into_inner());
    Request {
        inner: s.http.send.get(url),
        epoch: s.epoch,
    }
}

impl Request {
    pub fn header(mut self, name: header::HeaderName, value: impl AsRef<str>) -> Self {
        self.inner = self.inner.header(name, value.as_ref());
        self
    }

    pub fn query<T: Serialize + ?Sized>(mut self, q: &T) -> Self {
        self.inner = self.inner.query(q);
        self
    }

    pub fn json<T: Serialize + ?Sized>(mut self, body: &T) -> Self {
        self.inner = self.inner.json(body);
        self
    }

    pub fn body(mut self, body: impl Into<reqwest::Body>) -> Self {
        self.inner = self.inner.body(body);
        self
    }

    pub fn timeout(mut self, t: Duration) -> Self {
        self.inner = self.inner.timeout(t);
        self
    }

    pub async fn send(self) -> Result<Answer> {
        let epoch = self.epoch;
        during(epoch, async {
            let (client, request) = self.inner.build_split();
            let request = request?;
            if insecure(request.url()) {
                return Err(Error::Insecure);
            }
            match route() {
                Route::Closed => return Err(Error::Blocked),
                Route::Proxy(_) if is_local(request.url().as_str()) => return Err(Error::Local),
                Route::Proxy(p) if !p.plain && exposed(request.url()) => {
                    return Err(Error::Exposed);
                }
                _ => {}
            }
            #[cfg(target_os = "android")]
            if request.url().scheme() == "https" {
                android::ready().await;
            }
            let inner = client.execute(request).await?;
            Ok(Answer { inner, epoch })
        })
        .await
    }
}

impl Answer {
    /// Every value of a header that may repeat.
    pub fn headers_all(&self, name: header::HeaderName) -> Vec<String> {
        self.inner
            .headers()
            .get_all(name)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_owned))
            .collect()
    }

    pub fn status(&self) -> StatusCode {
        self.inner.status()
    }

    pub fn url(&self) -> &Url {
        self.inner.url()
    }

    pub fn header(&self, name: header::HeaderName) -> Option<&str> {
        self.inner.headers().get(name)?.to_str().ok()
    }

    pub fn content_length(&self) -> Option<u64> {
        self.inner.content_length()
    }

    pub async fn bytes(self) -> Result<Vec<u8>> {
        during(self.epoch, async { Ok(self.inner.bytes().await?.to_vec()) }).await
    }

    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>> {
        let epoch = self.epoch;
        during(epoch, async {
            Ok(self.inner.chunk().await?.map(|b| b.to_vec()))
        })
        .await
    }
}

/// A connection for things that aren't HTTP requests, with TLS settings where the system's
/// shouldn't be used.
pub(crate) async fn connect(
    url: &Url,
) -> Result<(TcpStream, Option<tokio_tungstenite::Connector>)> {
    if insecure(url) {
        return Err(Error::Insecure);
    }
    #[cfg(target_os = "android")]
    android::ready().await;
    let host = url.host_str().ok_or(Error::Unreachable)?;
    let port = url.port_or_known_default().ok_or(Error::Unreachable)?;
    let wait = |s| Duration::from_secs(s);
    match route() {
        Route::Closed => Err(Error::Blocked),
        Route::Direct => {
            let host = host.trim_matches(['[', ']']);
            let s = tokio::time::timeout(wait(8), TcpStream::connect((host, port)));
            let s = s.await.map_err(|_| Error::Timeout)?;
            let tls = cfg!(target_os = "android")
                .then(|| tokio_tungstenite::Connector::Rustls(Arc::new(tls())));
            Ok((s.map_err(|_| Error::Unreachable)?, tls))
        }
        Route::Proxy(p) => {
            if !p.plain && exposed(url) {
                return Err(Error::Exposed);
            }
            let s = tokio::time::timeout(wait(45), through(&p, host, port));
            let s = s.await.map_err(|_| Error::Timeout)?;
            let s = s.map_err(|_| Error::Unreachable)?;
            let tls = tokio_tungstenite::Connector::Rustls(Arc::new(tls()));
            Ok((s, Some(tls)))
        }
    }
}

/// SOCKS5 with a password (RFC 1928 and 1929), always by name.
async fn through(p: &Proxy, host: &str, port: u16) -> std::io::Result<TcpStream> {
    let refused = || std::io::Error::other("refused by the proxy");
    let mut s = TcpStream::connect(p.addr).await?;
    let part = |s: &str| {
        let mut out = vec![s.len() as u8];
        out.extend(s.as_bytes());
        out
    };
    if host.len() > 255 {
        return Err(refused());
    }
    let mut hello = vec![5, 1, 2, 1];
    hello.extend(part(&p.user));
    hello.extend(part(&p.password));
    s.write_all(&hello[..3]).await?;
    let mut two = [0; 2];
    s.read_exact(&mut two).await?;
    if two != [5, 2] {
        return Err(refused());
    }
    s.write_all(&hello[3..]).await?;
    s.read_exact(&mut two).await?;
    if two[1] != 0 {
        return Err(refused());
    }
    let mut ask = vec![5, 1, 0, 3];
    ask.extend(part(host));
    ask.extend(port.to_be_bytes());
    s.write_all(&ask).await?;
    // Our own proxy always answers with an IPv4 address.
    let mut answer = [0; 10];
    s.read_exact(&mut answer).await?;
    if answer[1] != 0 {
        return Err(refused());
    }
    Ok(s)
}

/// Whether an address may be shown to strangers: encrypted, on the internet, without anything that
/// looks like credentials, and not on the user's own server or a neighbour of it.
pub fn is_public(link: &str, server: &str) -> bool {
    let Ok(url) = Url::parse(link) else {
        return false;
    };
    let Some(host) = url.domain() else {
        return false;
    };
    let secret = |name: &str| {
        let name = name.to_lowercase();
        ["key", "token", "auth", "pass", "secret", "session", "sig"]
            .iter()
            .any(|w| name.contains(w))
    };
    // The last two labels, which is one more than needed for some countries. Better too strict.
    let owner = |host: &str| {
        let mut labels = host.trim_end_matches('.').rsplit('.');
        (
            labels.next().map(str::to_lowercase),
            labels.next().map(str::to_lowercase),
        )
    };
    let home = Url::parse(server).ok();
    let home = home.as_ref().and_then(Url::host_str).map(owner);
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && !is_local(link)
        && !host.ends_with(".onion")
        && !url.query_pairs().any(|(name, _)| secret(&name))
        && home != Some(owner(host))
}

/// The address of another service as the user typed it, without a slash at the end, or why it
/// can't be used. Secrets go there, so it is only sent unencrypted inside of the own network.
pub fn service_address(base: &str) -> std::result::Result<String, &'static str> {
    let url = Url::parse(base.trim()).map_err(|_| "That isn't a web address.")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("That isn't a web address.");
    }
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() {
        return Err("The address must not contain credentials or a question mark.");
    }
    if url.scheme() == "http" && !is_local(url.as_str()) {
        return Err("Outside of your own network the address has to start with https://.");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// Whether an address only means something inside the user's own network. Tor can't reach those.
pub fn is_local(base: &str) -> bool {
    let Ok(url) = Url::parse(base) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_lowercase();
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        // 100.64.0.0/10 is what Tailscale and carriers use.
        let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
        return ip.is_private() || ip.is_loopback() || ip.is_link_local() || shared;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        let first = ip.segments()[0];
        return ip.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80;
    }
    !host.contains('.')
        || [
            ".local",
            ".lan",
            ".home",
            ".internal",
            ".home.arpa",
            ".localhost",
            ".ts.net",
        ]
        .iter()
        .any(|end| host.ends_with(end))
}

/// Not encrypted on its way through a proxy, see `Error::Exposed`.
pub fn is_exposed(base: &str) -> bool {
    Url::parse(base).is_ok_and(|u| exposed(&u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_only_spares_the_home_network() {
        let url = |s| Url::parse(s).unwrap();
        assert!(unencrypted_outside_home(&url("http://media.example.com/")));
        assert!(unencrypted_outside_home(&url(
            "ws://203.0.113.7:8096/socket"
        )));
        for fine in [
            "https://media.example.com/",
            "http://192.168.1.10:8096/",
            "http://127.0.0.1:8098/",
            "http://nas.local/",
            "http://abc.onion/",
        ] {
            assert!(!unencrypted_outside_home(&url(fine)), "{fine}");
        }
    }

    #[test]
    fn only_harmless_links_are_public() {
        let home = "https://jellyfin.example.com/jf";
        for good in [
            "https://image.tmdb.org/t/p/w500/abc.jpg",
            "https://www.youtube.com/watch?v=abc",
        ] {
            assert!(is_public(good, home), "{good}");
        }
        for bad in [
            "https://jellyfin.example.com/Items/1/Images/Primary",
            "https://cdn.EXAMPLE.com/poster.jpg",
            "http://image.tmdb.org/a.jpg",
            "https://192.168.1.2/a.jpg",
            "https://8.8.8.8/a.jpg",
            "https://nas/a.jpg",
            "https://me:pw@example.org/",
            "https://example.org/a?api_key=1",
            "https://example.org/a?X-Amz-Signature=1",
            "file:///C:/films/a.jpg",
            "C:\\films\\a.jpg",
            "",
        ] {
            assert!(!is_public(bad, home), "{bad}");
        }
    }

    #[test]
    fn knows_addresses_of_the_home_network() {
        for local in [
            "http://192.168.1.5:8096",
            "http://nas:8096",
            "https://media.local",
            "http://[fd12::1]:8096",
            "http://100.100.1.1",
            "http://localhost:8096/jf",
        ] {
            assert!(is_local(local), "{local}");
        }
        for public in [
            "https://media.example.com",
            "http://8.8.8.8",
            "https://[2606:4700::1]",
            "http://abcdef.onion",
        ] {
            assert!(!is_local(public), "{public}");
        }
        assert!(is_exposed("http://media.example.com") && !is_exposed("http://abcdef.onion"));
        assert!(!is_exposed("https://media.example.com"));
    }
}
