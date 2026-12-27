//! Hands media to the player when it can't use the network itself.
//!
//! The player only knows addresses of this relay on 127.0.0.1. The relay fetches the real ones
//! through `net`, so films and subtitles take the same route as everything else, names included.
//! It is also set as the player's proxy and refuses every address that isn't its own: whatever a
//! file or playlist refers to, the player can't get past it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::{Method, Url, header};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::net;

/// How long the source may be silent while the player waits for it.
const PATIENCE: Duration = Duration::from_secs(60);
const MAX_PLAYLIST: usize = 8 << 20;

struct Inner {
    port: u16,
    /// Part of every address, so other programs on this PC can't use the relay.
    secret: String,
    client: Mutex<Option<Client>>,
}

/// Runs until it is dropped.
pub struct Relay {
    inner: Arc<Inner>,
    task: JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Relay {
    /// `secret` must be random and only consist of letters and digits.
    pub async fn start(secret: String) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let inner = Arc::new(Inner {
            port: listener.local_addr()?.port(),
            secret,
            client: Mutex::new(None),
        });
        let shared = inner.clone();
        let task = tokio::spawn(async move {
            // Dropped with this task, which ends the connections as well.
            let mut open = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    c = listener.accept() => match c {
                        Ok((s, _)) => {
                            let inner = shared.clone();
                            open.spawn(async move {
                                let _ = answer(&inner, s).await;
                            });
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                    },
                    Some(_) = open.join_next() => {}
                }
            }
        });
        Ok(Self { inner, task })
    }

    /// Where the player gets `url` from. Only the server of `client` receives its credentials.
    pub fn url(&self, client: &Client, url: &str) -> String {
        *self.inner.client.lock().unwrap_or_else(|e| e.into_inner()) = Some(client.clone());
        self.inner.wrap(url)
    }

    /// To be set as the player's proxy.
    pub fn proxy(&self) -> String {
        format!("http://127.0.0.1:{}", self.inner.port)
    }
}

impl Inner {
    fn wrap(&self, url: &str) -> String {
        // The player looks at the ending of the name.
        let name: String = Url::parse(url)
            .ok()
            .and_then(|u| u.path_segments()?.next_back().map(str::to_owned))
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || ".-_".contains(*c))
            .collect();
        let hex: String = url.bytes().map(|b| format!("{b:02x}")).collect();
        format!(
            "http://127.0.0.1:{}/{}/{hex}/{name}",
            self.port, self.secret
        )
    }

    /// The address behind one of the relay's own, however the player asks for it.
    fn unwrap(&self, target: &str) -> Option<String> {
        let own = format!("http://127.0.0.1:{}/", self.port);
        let path = target.strip_prefix(&own).or(target.strip_prefix('/'))?;
        let rest = path.strip_prefix(&self.secret)?.strip_prefix('/')?;
        let hex = rest.split('/').next()?.as_bytes();
        let digit = |b: &u8| char::from(*b).to_digit(16).map(|d| d as u8);
        let bytes = hex
            .chunks(2)
            .map(|c| Some(digit(c.first()?)? << 4 | digit(c.get(1)?)?))
            .collect::<Option<Vec<u8>>>()?;
        String::from_utf8(bytes).ok()
    }

    fn request(&self, method: Method, url: &str, range: Option<&str>) -> net::Request {
        let mut r = net::request(method, url)
            // Films take longer than any limit. `PATIENCE` watches over them instead.
            .timeout(Duration::from_secs(7 * 24 * 3600))
            .header(header::ACCEPT_ENCODING, "identity");
        let client = self.client.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = client.as_ref().filter(|c| belongs(url, c.base())) {
            r = r.header(header::AUTHORIZATION, c.authorization());
        }
        if let Some(range) = range {
            r = r.header(header::RANGE, range);
        }
        r
    }
}

fn belongs(url: &str, base: &str) -> bool {
    match (Url::parse(url), Url::parse(base)) {
        (Ok(u), Ok(b)) => {
            let folder = b.path().trim_end_matches('/');
            let below = u.path().strip_prefix(folder);
            u.origin() == b.origin() && below.is_some_and(|p| p.starts_with('/'))
        }
        _ => false,
    }
}

async fn head(s: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut part = [0; 4096];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut part).await.ok()?;
        if n == 0 || buf.len() > 256 << 10 {
            return None;
        }
        buf.extend_from_slice(&part[..n]);
    }
    String::from_utf8(buf).ok()
}

async fn refuse(s: &mut TcpStream, status: &str) -> std::io::Result<()> {
    let text = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    s.write_all(text.as_bytes()).await?;
    s.shutdown().await
}

async fn answer(inner: &Inner, mut s: TcpStream) -> std::io::Result<()> {
    let _ = s.set_nodelay(true);
    let Ok(Some(request)) = timeout(Duration::from_secs(20), head(&mut s)).await else {
        return Ok(());
    };
    let mut first = request.split(' ');
    let method = match first.next() {
        Some("GET") => Method::GET,
        Some("HEAD") => Method::HEAD,
        _ => return refuse(&mut s, "403 Forbidden").await,
    };
    let Some(url) = first.next().and_then(|t| inner.unwrap(t)) else {
        return refuse(&mut s, "403 Forbidden").await;
    };
    let range = request.lines().skip(1).find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.eq_ignore_ascii_case("range").then(|| value.trim())
    });
    let (mut from_player, mut to_player) = s.split();
    // The player hangs up when it seeks, which has to end the request to the server too.
    let mut rest = [0; 256];
    let gone = async { while from_player.read(&mut rest).await.is_ok_and(|n| n > 0) {} };
    tokio::select! {
        () = gone => Ok(()),
        r = pass_on(inner, &method, &url, range, &mut to_player) => r,
    }
}

async fn fetch(inner: &Inner, m: &Method, url: &str, range: Option<&str>) -> Result<net::Answer> {
    let sent = inner.request(m.clone(), url, range).send();
    timeout(PATIENCE * 2, sent)
        .await
        .map_err(|_| Error::Timeout)?
}

async fn pass_on(
    inner: &Inner,
    method: &Method,
    url: &str,
    range: Option<&str>,
    out: &mut (impl AsyncWriteExt + Unpin),
) -> std::io::Result<()> {
    let mut res = match fetch(inner, method, url, range).await {
        Ok(res) => res,
        Err(e) => {
            log::info!("media relay: {e}");
            let status =
                "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            return out.write_all(status.as_bytes()).await;
        }
    };
    let kind = res.header(header::CONTENT_TYPE).unwrap_or_default();
    let playlist =
        kind.to_ascii_lowercase().contains("mpegurl") || res.url().path().ends_with(".m3u8");
    if playlist && res.status().is_success() && *method == Method::GET {
        let base = res.url().clone();
        let mut text = Vec::new();
        while let Ok(Ok(Some(part))) = timeout(PATIENCE, res.chunk()).await {
            text.extend_from_slice(&part);
            if text.len() > MAX_PLAYLIST {
                return Ok(());
            }
        }
        let text = rewrite(&String::from_utf8_lossy(&text), &base, |u| inner.wrap(u));
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            text.len()
        );
        out.write_all(head.as_bytes()).await?;
        return out.write_all(text.as_bytes()).await;
    }
    let mut head = format!("HTTP/1.1 {}\r\n", res.status());
    let length = res
        .header(header::CONTENT_LENGTH)
        .and_then(|l| l.parse::<u64>().ok())
        .or(res.content_length().filter(|_| *method == Method::GET));
    if let Some(l) = length {
        head += &format!("Content-Length: {l}\r\n");
    }
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(v) = res.header(name.clone()) {
            head += &format!("{name}: {v}\r\n");
        }
    }
    head += "Connection: close\r\n\r\n";
    out.write_all(head.as_bytes()).await?;
    if *method == Method::HEAD || !res.status().is_success() {
        return Ok(());
    }
    // Position in the whole file and its end, to go on where a broken connection stopped.
    let span = match res.header(header::CONTENT_RANGE).and_then(parse_range) {
        Some(span) => Some(span),
        None if res.header(header::ACCEPT_RANGES) == Some("bytes") => length.map(|l| (0, l)),
        None => None,
    };
    let (mut at, end) = span.map_or((0, None), |(from, to)| (from, Some(to)));
    let mut failures = 0;
    loop {
        match timeout(PATIENCE, res.chunk()).await {
            Ok(Ok(Some(part))) => {
                failures = 0;
                at += part.len() as u64;
                out.write_all(&part).await?;
            }
            Ok(Ok(None)) => return Ok(()),
            // The route changed, which has to end the playback.
            Ok(Err(Error::Interrupted | Error::Blocked)) => return Ok(()),
            Ok(Err(_)) | Err(_) => loop {
                let Some(end) = end.filter(|end| at < *end && failures < 4) else {
                    return Ok(());
                };
                failures += 1;
                tokio::time::sleep(Duration::from_millis(500 * failures)).await;
                let range = format!("bytes={at}-{}", end - 1);
                match fetch(inner, method, url, Some(&range)).await {
                    Ok(next)
                        if next.header(header::CONTENT_RANGE).and_then(parse_range)
                            == Some((at, end)) =>
                    {
                        res = next;
                        break;
                    }
                    Err(Error::Interrupted | Error::Blocked) => return Ok(()),
                    _ => {}
                }
            },
        }
    }
}

/// First byte and the one after the last of `bytes 5-9/20`.
fn parse_range(v: &str) -> Option<(u64, u64)> {
    let (range, _) = v.strip_prefix("bytes ")?.split_once('/')?;
    let (from, to) = range.split_once('-')?;
    Some((from.parse().ok()?, to.parse::<u64>().ok()? + 1))
}

/// Sends every address in an HLS playlist through the relay.
fn rewrite(text: &str, base: &Url, wrap: impl Fn(&str) -> String) -> String {
    let own = |u: &str| match base.join(u.trim()) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => wrap(u.as_str()),
        // Keys in `data:` and the like need no network.
        _ => u.to_owned(),
    };
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        if line.starts_with('#') {
            let mut rest = line;
            while let Some(i) = rest.find("URI=\"") {
                let (before, after) = rest.split_at(i + 5);
                let (uri, tail) = after.split_once('"').unwrap_or((after, ""));
                out += before;
                out += &own(uri);
                out.push('"');
                rest = tail;
            }
            out += rest;
        } else if !line.trim().is_empty() {
            out += &own(line);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::device;
    use std::sync::Arc;

    #[test]
    fn playlists_only_lead_to_the_relay() {
        let base = Url::parse("https://cdn.example/a/master.m3u8?x=1").unwrap();
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\",IV=1\n#EXT-X-MAP:URI=\"data:x\"\nseg.ts?y=2\n/root.ts\nhttp://other.example/z.ts\n";
        let out = rewrite(text, &base, |u| format!("<{u}>"));
        assert_eq!(
            out,
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"<https://cdn.example/a/key.bin>\",IV=1\n#EXT-X-MAP:URI=\"data:x\"\n<https://cdn.example/a/seg.ts?y=2>\n<https://cdn.example/root.ts>\n<http://other.example/z.ts>\n"
        );
    }

    /// Answers with what `f` makes of the request and hangs up. Counts the requests.
    async fn server(
        f: impl Fn(&str) -> Vec<u8> + Send + 'static,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let Some(r) = head(&mut s).await else {
                    continue;
                };
                let out = f(&r);
                log.lock().unwrap().push(r);
                let _ = s.write_all(&out).await;
                let _ = s.shutdown().await;
            }
        });
        (base, seen)
    }

    async fn ask(proxy: &str, request: &str) -> String {
        let mut s = TcpStream::connect(proxy.trim_start_matches("http://"))
            .await
            .unwrap();
        s.write_all(request.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        String::from_utf8(out).unwrap()
    }

    #[tokio::test]
    async fn credentials_stay_on_the_server_and_broken_connections_go_on() {
        // The CDN breaks off in the middle of the first answer.
        let (cdn, at_cdn) = server(|r| {
            if r.contains("range: bytes=4-9") {
                b"HTTP/1.1 206 Partial Content\r\nContent-Length: 6\r\nContent-Range: bytes 4-9/10\r\n\r\n456789".to_vec()
            } else {
                b"HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: 10\r\n\r\n0123".to_vec()
            }
        })
        .await;
        let to = cdn.replace("127.0.0.1", "localhost");
        let (jf, at_jf) = server(move |_| {
            format!("HTTP/1.1 302 Found\r\nLocation: {to}/film.mkv\r\nContent-Length: 0\r\n\r\n")
                .into_bytes()
        })
        .await;
        let relay = Relay::start("s3cret".into()).await.unwrap();
        let client = Client::new(&jf, device()).unwrap().with_session("tok", "u");
        let url = relay.url(&client, &format!("{jf}/Videos/1/stream.mkv?static=true"));
        assert!(url.ends_with("/stream.mkv") && !url.contains("tok"));
        let got = ask(&relay.proxy(), &format!("GET {url} HTTP/1.1\r\n\r\n")).await;
        assert!(got.ends_with("\r\n\r\n0123456789"), "{got}");
        assert!(at_jf.lock().unwrap()[0].contains("Token=\"tok\""));
        let cdn = at_cdn.lock().unwrap().clone();
        assert_eq!(cdn.len(), 2);
        assert!(
            cdn.iter()
                .all(|r| !r.contains("tok") && !r.to_lowercase().contains("referer"))
        );
    }

    #[tokio::test]
    async fn nothing_else_gets_through() {
        let (other, seen) = server(|_| b"HTTP/1.1 200 OK\r\n\r\n".to_vec()).await;
        let relay = Relay::start("s3cret".into()).await.unwrap();
        for request in [
            format!("GET {other}/x HTTP/1.1\r\n\r\n"),
            "CONNECT example.com:443 HTTP/1.1\r\n\r\n".into(),
            "GET /wrong/00/x HTTP/1.1\r\n\r\n".into(),
        ] {
            let got = ask(&relay.proxy(), &request).await;
            assert!(got.starts_with("HTTP/1.1 403"), "{got}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn credentials_need_the_same_server_and_folder() {
        assert!(belongs(
            "https://a.example/jf/Videos/1",
            "https://a.example/jf"
        ));
        for foreign in [
            "https://a.example/other",
            "https://b.example/jf/x",
            "http://a.example/jf/x",
            "https://a.example/jfx",
        ] {
            assert!(!belongs(foreign, "https://a.example/jf"), "{foreign}");
        }
    }
}
