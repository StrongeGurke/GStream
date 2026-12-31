use std::sync::Arc;
use std::time::Duration;

use reqwest::{Method, StatusCode, header};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::models::{AuthResult, QuickConnect, ServerInfo, User};
use crate::net::{self, Answer, Request};

/// How this installation identifies itself to servers.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub name: String,
    /// Random and stable per installation.
    pub id: String,
    pub version: &'static str,
}

struct Inner {
    base: String,
    device: DeviceInfo,
    token: String,
    user_id: String,
}

/// Cheap to clone. Holds the credentials of one user on one server.
#[derive(Clone)]
pub struct Client(Arc<Inner>);

pub type Query<'a> = Vec<(&'a str, String)>;

impl Client {
    pub fn new(base: &str, device: DeviceInfo) -> Result<Self> {
        Ok(Self(Arc::new(Inner {
            base: base.trim_end_matches('/').to_owned(),
            device,
            token: String::new(),
            user_id: String::new(),
        })))
    }

    pub fn with_session(&self, token: &str, user_id: &str) -> Self {
        Self(Arc::new(Inner {
            base: self.0.base.clone(),
            device: self.0.device.clone(),
            token: token.to_owned(),
            user_id: user_id.to_owned(),
        }))
    }

    pub fn base(&self) -> &str {
        &self.0.base
    }

    pub fn user_id(&self) -> &str {
        &self.0.user_id
    }

    pub fn device_id(&self) -> &str {
        &self.0.device.id
    }

    /// Value of the `Authorization` header. Secret once logged in.
    pub fn authorization(&self) -> String {
        let clean = |s: &str| {
            s.chars()
                .filter(|c| c.is_ascii() && !c.is_control() && !"\",".contains(*c))
                .collect::<String>()
        };
        let d = &self.0.device;
        let mut out = format!(
            r#"MediaBrowser Client="GStream", Device="{}", DeviceId="{}", Version="{}""#,
            clean(&d.name),
            clean(&d.id),
            d.version
        );
        if !self.0.token.is_empty() {
            out += &format!(r#", Token="{}""#, self.0.token);
        }
        out
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> Request {
        net::request(method, &format!("{}{path}", self.0.base))
            .header(header::AUTHORIZATION, self.authorization())
    }

    pub(crate) async fn json<T: DeserializeOwned>(&self, req: Request) -> Result<T> {
        let bytes = check(req.send().await?)?.bytes().await?;
        decode(&bytes)
    }

    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        self.json(self.request(Method::GET, path).query(query))
            .await
    }

    pub(crate) async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<()> {
        let mut req = self.request(method, path).query(query);
        if let Some(body) = body {
            req = req.json(&body);
        }
        check(req.send().await?).map(drop)
    }

    pub(crate) fn user_query(&self) -> Query<'static> {
        vec![("userId", self.0.user_id.clone())]
    }

    /// Raw bytes, for images.
    pub async fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        check(self.request(Method::GET, path).send().await?)?
            .bytes()
            .await
    }

    // --- Authentication ---

    /// Name and picture of everybody with an account, for showing who is who. Servers that don't
    /// tell an ordinary account answer with an error.
    pub async fn people(&self) -> Result<Vec<User>> {
        self.get("/Users", &[]).await
    }

    pub async fn public_users(&self) -> Result<Vec<User>> {
        self.get("/Users/Public", &[]).await
    }

    pub async fn login(&self, name: &str, password: &str) -> Result<AuthResult> {
        self.json(
            self.request(Method::POST, "/Users/AuthenticateByName")
                .json(&json!({ "Username": name, "Pw": password })),
        )
        .await
    }

    pub async fn quick_connect_enabled(&self) -> Result<bool> {
        self.get("/QuickConnect/Enabled", &[]).await
    }

    pub async fn quick_connect_start(&self) -> Result<QuickConnect> {
        self.json(self.request(Method::POST, "/QuickConnect/Initiate"))
            .await
    }

    pub async fn quick_connect_poll(&self, secret: &str) -> Result<QuickConnect> {
        self.get("/QuickConnect/Connect", &[("secret", secret.to_owned())])
            .await
    }

    pub async fn quick_connect_finish(&self, secret: &str) -> Result<AuthResult> {
        self.json(
            self.request(Method::POST, "/Users/AuthenticateWithQuickConnect")
                .json(&json!({ "Secret": secret })),
        )
        .await
    }

    /// Approves a code shown on another device.
    pub async fn quick_connect_authorize(&self, code: &str) -> Result<()> {
        let mut q = self.user_query();
        q.push(("code", code.to_owned()));
        self.send(Method::POST, "/QuickConnect/Authorize", &q, None)
            .await
    }

    pub async fn me(&self) -> Result<User> {
        self.get("/Users/Me", &[]).await
    }

    /// Saves language and subtitle preferences, which apply to all of the user's clients.
    pub async fn set_configuration(&self, c: &serde_json::Map<String, Value>) -> Result<()> {
        let body = Value::Object(c.clone());
        self.send(
            Method::POST,
            "/Users/Configuration",
            &self.user_query(),
            Some(body),
        )
        .await
    }

    pub async fn logout(&self) -> Result<()> {
        self.send(Method::POST, "/Sessions/Logout", &[], None).await
    }
}

pub(crate) fn check(res: Answer) -> Result<Answer> {
    match res.status() {
        s if s.is_success() => Ok(res),
        StatusCode::UNAUTHORIZED => Err(Error::Unauthorized),
        StatusCode::FORBIDDEN => Err(Error::Forbidden),
        StatusCode::NOT_FOUND => Err(Error::NotFound),
        s => Err(Error::Server(s.as_u16())),
    }
}

/// Jellyfin sends explicit nulls for missing values. Dropping them first lets the models use
/// plain defaults instead of nested options.
pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let mut value: Value =
        serde_json::from_slice(bytes).map_err(|_| Error::Decode("not JSON".into()))?;
    strip_nulls(&mut value);
    // serde's message names types and fields, never values of strings we care about.
    serde_json::from_value(value)
        .map_err(|e| Error::Decode(e.to_string().chars().take(80).collect()))
}

pub(crate) fn strip_nulls(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|_, v| !v.is_null());
            map.values_mut().for_each(strip_nulls);
        }
        Value::Array(list) => list.iter_mut().for_each(strip_nulls),
        _ => {}
    }
}

/// Finds the server behind whatever the user typed, trying the usual schemes and ports.
/// Returns the final base URL (after redirects) and the server's public info.
pub async fn probe(input: &str, device: DeviceInfo) -> Result<(String, ServerInfo)> {
    let mut tasks = Vec::new();
    for base in address_candidates(input) {
        let device = device.clone();
        tasks.push(tokio::spawn(async move { probe_one(&base, device).await }));
    }
    let mut best = Error::NotJellyfin;
    // In order of preference, although all run at once.
    for task in tasks {
        match task.await {
            Ok(Ok(found)) => return Ok(found),
            Ok(Err(
                e @ (Error::Unreachable
                | Error::Timeout
                | Error::Blocked
                | Error::Exposed
                | Error::Local),
            )) => {
                best = e;
            }
            _ => {}
        }
    }
    Err(best)
}

async fn probe_one(base: &str, device: DeviceInfo) -> Result<(String, ServerInfo)> {
    const PATH: &str = "/System/Info/Public";
    let client = Client::new(base, device)?;
    let res = check(
        client
            .request(Method::GET, PATH)
            .timeout(Duration::from_secs(match net::route() {
                net::Route::Proxy(_) => 60,
                _ => 10,
            }))
            .send()
            .await?,
    )?;
    let url = res
        .url()
        .as_str()
        .split('?')
        .next()
        .unwrap_or_default()
        .to_owned();
    let final_base = url.strip_suffix(PATH).unwrap_or(base).to_owned();
    let info: ServerInfo = decode(&res.bytes().await?).map_err(|_| Error::NotJellyfin)?;
    if info.id.is_empty() {
        Err(Error::NotJellyfin)
    } else {
        Ok((final_base, info))
    }
}

fn address_candidates(input: &str) -> Vec<String> {
    let s = input.trim().trim_end_matches('/');
    let s = s.split("/web").next().unwrap_or(s).trim_end_matches('/');
    if s.is_empty() {
        return Vec::new();
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        return vec![s.to_owned()];
    }
    let (host, path) = s
        .split_once('/')
        .map_or((s, String::new()), |(h, p)| (h, format!("/{p}")));
    let has_port = host
        .rsplit_once(':')
        .is_some_and(|(h, p)| !h.is_empty() && !h.ends_with(':') && p.parse::<u16>().is_ok());
    if has_port {
        return vec![
            format!("https://{host}{path}"),
            format!("http://{host}{path}"),
        ];
    }
    vec![
        format!("https://{host}{path}"),
        format!("https://{host}:8920{path}"),
        format!("http://{host}:8096{path}"),
        format!("http://{host}{path}"),
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    pub fn device() -> DeviceInfo {
        DeviceInfo {
            name: "Büro, \"PC\"".into(),
            id: "dev".into(),
            version: "0.0.0",
        }
    }

    /// Answers every request with `response` and returns the requests it saw.
    pub async fn serve(
        status: &'static str,
        body: &'static str,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        serve_raw(format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
        .await
    }

    /// The same with a complete answer, headers included.
    pub async fn serve_raw(
        answer: impl Into<String>,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let answer = answer.into();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = vec![0; 16384];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = s.write_all(answer.as_bytes()).await;
            }
        });
        (format!("http://{addr}"), rx)
    }

    #[test]
    fn candidates_cover_common_input() {
        assert_eq!(
            address_candidates(" https://jf.example.com/web/#/home "),
            ["https://jf.example.com"]
        );
        assert_eq!(
            address_candidates("10.0.0.2:8096"),
            ["https://10.0.0.2:8096", "http://10.0.0.2:8096"]
        );
        assert!(address_candidates("nas").contains(&"http://nas:8096".to_owned()));
        assert!(
            address_candidates("example.com/jellyfin")
                .contains(&"https://example.com/jellyfin".to_owned())
        );
        assert!(address_candidates("  ").is_empty());
    }

    #[test]
    fn nulls_become_defaults() {
        let u: User = decode(br#"{"Id":"1","Name":null,"Policy":null}"#).unwrap();
        assert_eq!((u.id.as_str(), u.name.as_str()), ("1", ""));
    }

    #[tokio::test]
    async fn a_thumb_is_sent_as_jellyfin_expects_it() {
        for (likes, line) in [
            (Some(true), "POST /UserItems/i/Rating?userId=u&likes=true "),
            (
                Some(false),
                "POST /UserItems/i/Rating?userId=u&likes=false ",
            ),
            (None, "DELETE /UserItems/i/Rating?userId=u "),
        ] {
            let (base, mut seen) = serve("200 OK", "{}").await;
            let c = Client::new(&base, device()).unwrap().with_session("t", "u");
            c.set_likes("i", likes).await.unwrap();
            let request = seen.recv().await.unwrap();
            assert!(request.starts_with(line), "{request}");
        }
    }

    /// Needs `scripts/test_server.py`. Leaves the film as it found it.
    #[tokio::test]
    #[ignore = "asks a real server"]
    async fn a_thumb_stays_on_a_real_server() {
        let guest = Client::new("http://127.0.0.1:8098", device()).unwrap();
        let auth = guest.login("full", "test").await.unwrap();
        let c = guest.with_session(&auth.access_token, &auth.user.id);
        let films = crate::library::ItemQuery {
            kinds: "Movie",
            recursive: true,
            limit: 1,
            ..Default::default()
        };
        let film = c.items(&films).await.unwrap().items.remove(0);
        let before = c.item(&film.id).await.unwrap().user_data;
        for likes in [Some(true), Some(false), None, before.likes] {
            c.set_likes(&film.id, likes).await.unwrap();
            let now = c.item(&film.id).await.unwrap().user_data;
            assert_eq!(now.likes, likes);
            assert_eq!(
                (now.is_favorite, now.played, now.playback_position_ticks),
                (
                    before.is_favorite,
                    before.played,
                    before.playback_position_ticks
                )
            );
        }
    }

    #[tokio::test]
    async fn sends_token_in_header_only() {
        let (base, mut seen) = serve("200 OK", r#"{"Id":"u"}"#).await;
        let c = Client::new(&base, device())
            .unwrap()
            .with_session("s3cret", "u");
        c.me().await.unwrap();
        let req = seen.recv().await.unwrap();
        assert!(!req.lines().next().unwrap().contains("s3cret"));
        assert!(req.contains(r#"Device="Bro PC", DeviceId="dev""#));
        assert!(req.contains(r#"Token="s3cret""#));
    }

    #[tokio::test]
    async fn maps_status_codes() {
        for (status, err) in [
            ("401 Unauthorized", Error::Unauthorized),
            ("404 Not Found", Error::NotFound),
            ("503 Busy", Error::Server(503)),
        ] {
            let (base, _rx) = serve(status, "").await;
            assert_eq!(
                Client::new(&base, device())
                    .unwrap()
                    .me()
                    .await
                    .unwrap_err(),
                err
            );
        }
        let (base, _rx) = serve("200 OK", "<html>").await;
        assert!(matches!(
            Client::new(&base, device()).unwrap().me().await,
            Err(Error::Decode(_))
        ));
        assert_eq!(
            probe(&base, device()).await.unwrap_err(),
            Error::NotJellyfin
        );
    }
}
