//! Titles that are not necessarily on the server yet: the public catalogue of Stremio (Cinemeta)
//! and Seerr, where the user can also ask for them. Everything goes through `net`.

use chrono::{Datelike, NaiveDate};
use reqwest::{Method, Url, header};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client::{Client, decode};
use crate::error::{Error, Result};
use crate::net::{self, is_local};

/// Lists are a few dozen titles; pictures a few hundred kilobytes.
const MAX_LIST: usize = 4 << 20;
const MAX_PICTURE: usize = 8 << 20;

pub const CINEMETA: &str = "https://v3-cinemeta.strem.io";
const TMDB_IMAGES: &str = "https://image.tmdb.org/t/p/w342";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Availability {
    /// Nobody has asked for it, or the source doesn't know.
    #[default]
    Unknown,
    Requested,
    Processing,
    Partial,
    Available,
}

/// Who knows a title. Says nothing about whether it can be watched, see `Availability`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    pub seerr: bool,
    pub catalogue: bool,
}

impl Origin {
    pub fn and(self, other: Self) -> Self {
        Self {
            seerr: self.seerr || other.seerr,
            catalogue: self.catalogue || other.catalogue,
        }
    }
}

/// Whether something can exist to be watched at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    Out,
    /// Not yet, with the day if that is known.
    Coming(Option<NaiveDate>),
    /// A year alone doesn't tell within that year.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Title {
    pub name: String,
    pub year: Option<i32>,
    pub series: bool,
    pub overview: String,
    /// A public address of the cover, or empty.
    pub poster: String,
    pub rating: Option<f32>,
    pub tmdb: Option<u64>,
    pub imdb: Option<String>,
    pub availability: Availability,
    /// Somebody asked Seerr for it, whatever became of that.
    pub asked: bool,
    /// English names, as far as the source has them.
    pub genres: Vec<String>,
    /// First day it was or will be shown.
    pub released: Option<NaiveDate>,
    /// The database says that it is still being made.
    pub unfinished: bool,
    pub origin: Origin,
}

impl Title {
    pub fn release(&self, today: NaiveDate) -> Release {
        match (self.released, self.year) {
            (Some(day), _) if day > today => Release::Coming(Some(day)),
            (Some(_), _) => Release::Out,
            (None, _) if self.unfinished => Release::Coming(None),
            (None, Some(year)) if year > today.year() => Release::Coming(None),
            (None, Some(year)) if year < today.year() => Release::Out,
            _ => Release::Unknown,
        }
    }
}

/// The day of "2027-05-07" or "2027-05-07T00:00:00.000Z".
pub fn day(text: &str) -> Option<NaiveDate> {
    let day = NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()?;
    (day.year() > 1800).then_some(day)
}

/// The first four digits of "2024", "2024–2026" or "2024-05-01".
fn year(text: &str) -> Option<i32> {
    text.get(..4)?.parse().ok().filter(|y| *y > 1800)
}

pub(crate) async fn read(mut res: net::Answer, limit: usize) -> Result<Vec<u8>> {
    if !res.status().is_success() {
        return Err(match res.status().as_u16() {
            401 | 403 => Error::Unauthorized,
            code => Error::Server(code),
        });
    }
    let mut out = Vec::new();
    while let Some(part) = res.chunk().await? {
        out.extend(part);
        if out.len() > limit {
            return Err(Error::TooLarge);
        }
    }
    Ok(out)
}

/// A cover from a public database. Nothing of the user is sent along.
pub async fn picture(url: &str) -> Result<Vec<u8>> {
    if !url.starts_with("https://") && !is_local(url) {
        return Err(Error::Insecure);
    }
    read(net::request(Method::GET, url).send().await?, MAX_PICTURE).await
}

// --- Cinemeta ---

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    metas: Vec<Value>,
}

/// Addons write numbers as text and the other way round.
fn text(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.is_number().then(|| v.to_string()))
}

fn meta(v: &Value, series: bool) -> Option<Title> {
    let name = text(&v["name"]).filter(|n| !n.is_empty())?;
    Some(Title {
        year: text(&v["releaseInfo"]).as_deref().and_then(year),
        series,
        overview: text(&v["description"]).unwrap_or_default(),
        poster: text(&v["poster"]).unwrap_or_default(),
        rating: text(&v["imdbRating"]).and_then(|r| r.parse().ok()),
        tmdb: text(&v["moviedb_id"]).and_then(|t| t.parse().ok()),
        imdb: text(&v["id"]).filter(|i| i.starts_with("tt")),
        availability: Availability::Unknown,
        asked: false,
        genres: ["genres", "genre"]
            .iter()
            .find_map(|k| v[*k].as_array())
            .into_iter()
            .flatten()
            .filter_map(text)
            .take(8)
            .collect(),
        released: text(&v["released"]).as_deref().and_then(day),
        unfinished: false,
        origin: Origin {
            catalogue: true,
            seerr: false,
        },
        name,
    })
}

/// What is popular right now.
pub async fn popular(base: &str, series: bool) -> Result<Vec<Title>> {
    let kind = if series { "series" } else { "movie" };
    let url = format!("{base}/catalog/{kind}/top.json");
    let res = net::request(Method::GET, &url).send().await?;
    let catalog: Catalog = decode(&read(res, MAX_LIST).await?)?;
    Ok(catalog
        .metas
        .iter()
        .filter_map(|v| meta(v, series))
        .collect())
}

/// Titles whose name matches, from the public catalogue. The term goes to its operator, so only
/// for people who agreed to that.
pub async fn search(base: &str, term: &str, series: bool) -> Result<Vec<Title>> {
    let kind = if series { "series" } else { "movie" };
    let url = format!("{base}/catalog/{kind}/top/search={}.json", encode(term));
    let res = net::request(Method::GET, &url).send().await?;
    let catalog: Catalog = decode(&read(res, MAX_LIST).await?)?;
    Ok(catalog
        .metas
        .iter()
        .filter_map(|v| meta(v, series))
        .take(20)
        .collect())
}

// --- Seerr ---

/// The address requests go to, or why it can't be used. The password goes there, so it is only
/// sent unencrypted inside of the own network.
pub fn seerr_address(base: &str) -> std::result::Result<String, &'static str> {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seerr {
    base: String,
    /// The `Cookie` header of the session.
    cookies: String,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    results: Vec<Value>,
}

/// TMDB's numbers for genres, which never change. Series have some of their own.
fn genre(id: u64) -> Option<&'static str> {
    Some(match id {
        28 => "Action",
        12 => "Adventure",
        16 => "Animation",
        35 => "Comedy",
        80 => "Crime",
        99 => "Documentary",
        18 => "Drama",
        10751 => "Family",
        14 => "Fantasy",
        36 => "History",
        27 => "Horror",
        10402 => "Music",
        9648 => "Mystery",
        10749 => "Romance",
        878 => "Science Fiction",
        10770 => "TV Movie",
        53 => "Thriller",
        10752 => "War",
        37 => "Western",
        10759 => "Action & Adventure",
        10762 => "Kids",
        10763 => "News",
        10764 => "Reality",
        10765 => "Sci-Fi & Fantasy",
        10766 => "Soap",
        10767 => "Talk",
        10768 => "War & Politics",
        _ => return None,
    })
}

/// One entry of a Seerr list, `None` for people and whatever else isn't watchable.
fn entry(v: &Value, fallback: Option<bool>) -> Option<Title> {
    let series = match v["mediaType"].as_str() {
        Some("movie") => false,
        Some("tv") => true,
        Some(_) => return None,
        None => fallback?,
    };
    let text = |keys: [&str; 2]| {
        keys.iter()
            .find_map(|k| v[*k].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let name = text(["title", "name"]);
    if name.is_empty() {
        return None;
    }
    let availability = availability(&v["mediaInfo"]["status"]);
    let unfinished = matches!(
        v["status"].as_str(),
        Some("Rumored" | "Planned" | "In Production" | "Post Production")
    );
    Some(Title {
        year: year(&text(["releaseDate", "firstAirDate"])),
        series,
        overview: v["overview"].as_str().unwrap_or_default().to_owned(),
        poster: v["posterPath"]
            .as_str()
            .filter(|p| p.starts_with('/'))
            .map(|p| format!("{TMDB_IMAGES}{p}"))
            .unwrap_or_default(),
        rating: v["voteAverage"]
            .as_f64()
            .filter(|r| *r > 0.0)
            .map(|r| r as f32),
        tmdb: v["id"].as_u64(),
        imdb: ["mediaInfo", "externalIds"]
            .iter()
            .find_map(|k| v[*k]["imdbId"].as_str())
            .or_else(|| v["imdbId"].as_str())
            .filter(|i| i.starts_with("tt"))
            .map(str::to_owned),
        availability,
        // Waiting, approved and settled ones. Declined and failed ones can be asked for again.
        asked: (v["mediaInfo"]["requests"].as_array().into_iter().flatten())
            .any(|r| matches!(r["status"].as_u64(), Some(1 | 2 | 5))),
        genres: v["genreIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| genre(id.as_u64()?))
            .chain(
                (v["genres"].as_array().into_iter().flatten()).filter_map(|g| g["name"].as_str()),
            )
            .take(8)
            .map(str::to_owned)
            .collect(),
        released: day(&text(["releaseDate", "firstAirDate"])),
        unfinished,
        origin: Origin {
            seerr: true,
            catalogue: false,
        },
        name,
    })
}

/// Somebody as Seerr knows them. Nothing but what is shown: no address, no number of Seerr.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requester {
    /// Empty if Seerr knows nothing but an e-mail address, which is never shown.
    pub name: String,
    /// The account of the Jellyfin server, empty for an account of Seerr alone.
    pub jellyfin_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Approval {
    Waiting,
    /// The request was approved as it was made, by the right of whoever asked.
    Automatic,
    /// Somebody else who may manage requests said yes.
    By(Requester),
    Declined(Option<Requester>),
    /// Approved, but Seerr doesn't say by whom.
    Unknown,
}

/// How far a request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    Approved,
    Declined,
    Failed,
    Available,
}

/// One request for a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    pub by: Requester,
    pub approval: Approval,
    pub progress: Progress,
    /// The seasons asked for, empty for a film.
    pub seasons: Vec<u32>,
}

/// Rights of Seerr that let somebody approve what others ask for: administrator, manage requests.
const MAY_APPROVE: u64 = 2 | 16;
/// Rights that let somebody see what others ask for: those, or "view requests".
const MAY_VIEW: u64 = MAY_APPROVE | 16384;

/// The requests of a title that the account may see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requests {
    pub list: Vec<Asking>,
    /// False if Seerr only lets this account see its own, so an empty list says nothing.
    pub complete: bool,
}

fn requester(v: &Value) -> Requester {
    let name = ["displayName", "username", "jellyfinUsername"]
        .iter()
        .filter_map(|k| v[*k].as_str())
        .map(str::trim)
        // Seerr falls back to the e-mail address if an account has no name.
        .find(|n| !n.is_empty() && !n.contains('@'))
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    let jellyfin_id = v["jellyfinUserId"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_hexdigit)
        .collect();
    Requester { name, jellyfin_id }
}

/// The requests of a title's `mediaInfo`. Declined ones only count while there is no other.
fn askings(media: &Value) -> Vec<Asking> {
    let mut requests: Vec<&Value> = media["requests"].as_array().into_iter().flatten().collect();
    requests.sort_by(|a, b| a["createdAt"].as_str().cmp(&b["createdAt"].as_str()));
    let mut out: Vec<Asking> = Vec::new();
    for r in requests {
        let asker = &r["requestedBy"];
        if asker["id"].is_null() {
            continue;
        }
        let decided = &r["modifiedBy"];
        let manager = decided["permissions"].as_u64().unwrap_or_default() & MAY_APPROVE != 0;
        let other = decided["id"].is_u64() && decided["id"] != asker["id"];
        let status = r["status"].as_u64().unwrap_or_default();
        let (approval, progress) = match status {
            1 => (Approval::Waiting, Progress::Waiting),
            3 => {
                let by = (other && manager).then(|| requester(decided));
                (Approval::Declined(by), Progress::Declined)
            }
            _ => {
                let approval = if decided["id"].is_u64() && !other {
                    Approval::Automatic
                } else if other && manager {
                    Approval::By(requester(decided))
                } else {
                    Approval::Unknown
                };
                let there = media[if r["is4k"] == true {
                    "status4k"
                } else {
                    "status"
                }] == 5;
                let progress = match status {
                    4 => Progress::Failed,
                    5 => Progress::Available,
                    _ if there => Progress::Available,
                    _ => Progress::Approved,
                };
                (approval, progress)
            }
        };
        let seasons: Vec<u32> = (r["seasons"].as_array().into_iter().flatten())
            .filter_map(|s| s["seasonNumber"].as_u64())
            .map(|n| n as u32)
            .collect();
        let by = requester(asker);
        // Season after season of the same person is one line.
        match out
            .iter_mut()
            .find(|a| a.by == by && a.approval == approval && a.progress == progress)
        {
            Some(same) => same.seasons.extend(seasons),
            None => out.push(Asking {
                by,
                approval,
                progress,
                seasons,
            }),
        }
    }
    for a in &mut out {
        a.seasons.sort_unstable();
        a.seasons.dedup();
    }
    if out.iter().any(|a| a.progress != Progress::Declined) {
        out.retain(|a| a.progress != Progress::Declined);
    }
    out
}

/// Seerr's numbers for how far something is.
fn availability(status: &Value) -> Availability {
    match status.as_u64() {
        Some(2) => Availability::Requested,
        Some(3) => Availability::Processing,
        Some(4) => Availability::Partial,
        Some(5) => Availability::Available,
        _ => Availability::Unknown,
    }
}

/// Seerr wants spaces as `%20`, not as `+`.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Keeps name and value of every `Set-Cookie`, newer ones replacing older ones.
fn merge(cookies: &str, set: &[String]) -> String {
    let mut jar: Vec<(String, String)> = Vec::new();
    for pair in cookies
        .split("; ")
        .chain(set.iter().filter_map(|c| c.split(';').next()))
    {
        let Some((name, value)) = pair.trim().split_once('=') else {
            continue;
        };
        jar.retain(|(n, _)| n != name);
        jar.push((name.to_owned(), value.to_owned()));
    }
    jar.iter()
        .map(|(n, v)| format!("{n}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

impl Seerr {
    /// A session that was signed in before.
    pub fn resume(base: &str, cookies: &str) -> Self {
        Self {
            base: base.to_owned(),
            cookies: cookies.to_owned(),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn cookies(&self) -> &str {
        &self.cookies
    }

    /// Nobody is signed in yet.
    async fn meet(base: &str) -> Result<Self> {
        let base = seerr_address(base).map_err(|e| Error::Playback(e.into()))?;
        let mut seerr = Self {
            base,
            cookies: String::new(),
        };
        // Gives the CSRF cookie where that protection is on; failing only means it is off.
        let url = format!("{}/api/v1/status", seerr.base);
        if let Ok(res) = net::request_here(&url).send().await {
            seerr.cookies = merge("", &res.headers_all(header::SET_COOKIE));
        }
        Ok(seerr)
    }

    /// As the user of `jellyfin`, without a password: Seerr asks Jellyfin for a Quick Connect code
    /// and this session allows it. Seerr then has a sign-in of its own there, as after typing the
    /// password, so only for an address the user agreed to.
    pub async fn sign_in_with(base: &str, jellyfin: &Client) -> Result<Self> {
        #[derive(Deserialize)]
        struct Code {
            code: String,
            secret: String,
        }
        const PATH: &str = "/auth/jellyfin/quickconnect";
        let mut seerr = Self::meet(base).await?;
        let begin = seerr.request(Method::POST, &format!("{PATH}/initiate"));
        let res = begin.send().await?;
        seerr.cookies = merge(&seerr.cookies, &res.headers_all(header::SET_COOKIE));
        let Code { code, secret } = decode(&read(res, MAX_LIST).await?)?;
        // Quick Connect codes are six digits. Nothing else is worth asking the server for.
        if !(4..=12).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::Unauthorized);
        }
        jellyfin.quick_connect_authorize(&code).await?;
        let finish = seerr.request(Method::POST, &format!("{PATH}/authenticate"));
        let res = finish.json(&json!({ "secret": secret })).send().await?;
        let cookies = merge(&seerr.cookies, &res.headers_all(header::SET_COOKIE));
        read(res, MAX_LIST).await?;
        if !cookies.contains("connect.sid=") {
            return Err(Error::Unauthorized);
        }
        seerr.cookies = cookies;
        Ok(seerr)
    }

    /// With the Jellyfin account, or with a local account of Seerr for an e-mail address. The
    /// password is used once and not kept.
    pub async fn sign_in(base: &str, user: &str, password: &str) -> Result<Self> {
        let mut seerr = Self::meet(base).await?;
        let jellyfin = (
            "jellyfin",
            json!({ "username": user, "password": password }),
        );
        // A Jellyfin name can look like an e-mail address too, so both are tried then.
        let mut ways = vec![jellyfin];
        if user.contains('@') {
            ways.insert(0, ("local", json!({ "email": user, "password": password })));
        }
        let mut refused = Error::Unauthorized;
        for (path, body) in ways {
            let res = seerr
                .request(Method::POST, &format!("/auth/{path}"))
                .json(&body)
                .send()
                .await?;
            let cookies = merge(&seerr.cookies, &res.headers_all(header::SET_COOKIE));
            match read(res, MAX_LIST).await {
                Ok(_) if cookies.contains("connect.sid=") => {
                    seerr.cookies = cookies;
                    return Ok(seerr);
                }
                Ok(_) => refused = Error::Unauthorized,
                Err(e) => refused = e,
            }
        }
        Err(refused)
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> net::Request {
        let mut request = net::request(method.clone(), &format!("{}/api/v1{path}", self.base));
        if !self.cookies.is_empty() {
            request = request.header(header::COOKIE, &self.cookies);
        }
        if method != Method::GET
            && let Some(token) = self
                .cookies
                .split("; ")
                .find_map(|c| c.strip_prefix("XSRF-TOKEN="))
        {
            request = request.header(header::HeaderName::from_static("x-xsrf-token"), token);
        }
        request
    }

    async fn list(&self, path: &str, fallback: Option<bool>) -> Result<Vec<Title>> {
        let res = self.request(Method::GET, path).send().await?;
        let page: Page = decode(&read(res, MAX_LIST).await?)?;
        Ok(page
            .results
            .iter()
            .filter_map(|v| entry(v, fallback))
            .collect())
    }

    pub async fn trending(&self) -> Result<Vec<Title>> {
        self.list("/discover/trending", None).await
    }

    pub async fn popular(&self, series: bool) -> Result<Vec<Title>> {
        let path = if series {
            "/discover/tv"
        } else {
            "/discover/movies"
        };
        self.list(path, Some(series)).await
    }

    pub async fn upcoming(&self) -> Result<Vec<Title>> {
        self.list("/discover/movies/upcoming", Some(false)).await
    }

    pub async fn search(&self, term: &str) -> Result<Vec<Title>> {
        self.list(&format!("/search?query={}", encode(term)), None)
            .await
    }

    /// What was asked for lately, the newest first. Seerr's list only has numbers, so every title
    /// takes one more request; `count` keeps that small.
    pub async fn requested(&self, count: usize) -> Result<Vec<Title>> {
        let path = format!("/request?take={count}&skip=0&sort=added&filter=all");
        let res = self.request(Method::GET, &path).send().await?;
        let page: Page = decode(&read(res, MAX_LIST).await?)?;
        let mut tasks = tokio::task::JoinSet::new();
        let mut seen = std::collections::HashSet::new();
        for (n, r) in page.results.iter().enumerate() {
            let series = r["type"].as_str() == Some("tv") || r["media"]["mediaType"] == "tv";
            let Some(id) = r["media"]["tmdbId"].as_u64() else {
                continue;
            };
            // Declined ones aren't coming.
            if r["status"].as_u64() == Some(3) || !seen.insert((series, id)) {
                continue;
            }
            let seerr = self.clone();
            tasks.spawn(async move { (n, seerr.title(id, series).await) });
        }
        let mut out = Vec::new();
        while let Some(done) = tasks.join_next().await {
            if let Ok((n, Ok(Some(t)))) = done {
                out.push((n, t));
            }
        }
        out.sort_by_key(|(n, _)| *n);
        Ok(out.into_iter().map(|(_, t)| t).collect())
    }

    /// Everything about one title, its state included.
    pub async fn title(&self, tmdb: u64, series: bool) -> Result<Option<Title>> {
        let kind = if series { "tv" } else { "movie" };
        let request = self.request(Method::GET, &format!("/{kind}/{tmdb}"));
        let res = request.send().await?;
        let v: Value = decode(&read(res, MAX_LIST).await?)?;
        Ok(entry(&v, Some(series)))
    }

    /// Seerr's own entry for a title from somewhere else, with everything it knows.
    pub async fn lookup(&self, t: &Title) -> Result<Option<Title>> {
        let number = match t.tmdb {
            Some(n) => Some(n),
            None => {
                let wanted = crate::taste::Ident::from_title(t);
                let mut found = None;
                if let Some(id) = &t.imdb {
                    // Seerr finds these numbers, whatever the title is called there.
                    let list = self.search(&format!("imdb:{id}")).await?;
                    found = (list.iter().find(|f| f.series == t.series)).and_then(|f| f.tmdb);
                }
                if found.is_none() {
                    let list = self.search(&t.name).await?;
                    let same = |f: &&Title| crate::taste::Ident::from_title(f).surely(&wanted);
                    found = list.iter().find(same).and_then(|f| f.tmdb);
                }
                found
            }
        };
        let Some(number) = number else {
            return Ok(None);
        };
        match self.title(number, t.series).await {
            // Not in the database it uses.
            Err(Error::Server(404) | Error::NotFound) => Ok(None),
            other => other,
        }
    }

    /// Who asked for a title and who approved it, the first first.
    ///
    /// Seerr shows the requests of others only to accounts that may view or manage them. Its
    /// answer for a title holds all of them nevertheless, so the same rule is applied here.
    pub async fn asked_by(&self, tmdb: u64, series: bool) -> Result<Requests> {
        let me = self.request(Method::GET, "/auth/me").send().await?;
        let me: Value = decode(&read(me, MAX_LIST).await?)?;
        let may_see_all = me["permissions"].as_u64().unwrap_or_default() & MAY_VIEW != 0;
        let kind = if series { "tv" } else { "movie" };
        let request = self.request(Method::GET, &format!("/{kind}/{tmdb}"));
        let res = request.send().await?;
        let mut v: Value = decode(&read(res, MAX_LIST).await?)?;
        if !may_see_all && let Some(list) = v["mediaInfo"]["requests"].as_array_mut() {
            list.retain(|r| me["id"].is_u64() && r["requestedBy"]["id"] == me["id"]);
        }
        Ok(Requests {
            list: askings(&v["mediaInfo"]),
            complete: may_see_all,
        })
    }

    /// Asks for a movie, or all seasons of a series that nobody asked for yet. Returns how far it
    /// is then: some people's requests are approved at once.
    pub async fn ask_for(&self, tmdb: u64, series: bool) -> Result<Availability> {
        let body = if series {
            json!({ "mediaType": "tv", "mediaId": tmdb, "seasons": "all" })
        } else {
            json!({ "mediaType": "movie", "mediaId": tmdb })
        };
        let res = self
            .request(Method::POST, "/request")
            .json(&body)
            .send()
            .await?;
        match res.status().as_u16() {
            // Somebody was faster, or nothing is left to ask for. That is what was wanted.
            409 | 202 => return Ok(Availability::Requested),
            // Signed in, but not allowed to or over the limit.
            403 => return Err(Error::Forbidden),
            _ => {}
        }
        let answer: Value = serde_json::from_slice(&read(res, MAX_LIST).await?).unwrap_or_default();
        Ok(match availability(&answer["media"]["status"]) {
            Availability::Unknown => Availability::Requested,
            known => known,
        })
    }

    pub async fn sign_out(&self) -> Result<()> {
        let res = self.request(Method::POST, "/auth/logout").send().await?;
        read(res, MAX_LIST).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::{serve, serve_raw};

    #[tokio::test]
    async fn reads_the_popular_catalogue() {
        let (base, mut seen) = serve(
            "200 OK",
            r#"{"metas":[{"id":"tt1","name":"A","genres":["Drama",7],"releaseInfo":"2025–","imdbRating":"8.1","moviedb_id":7,"poster":"https://x/p"},{"id":"tt2","name":""}]}"#,
        )
        .await;
        let got = popular(&base, true).await.unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].year, got[0].tmdb, got[0].rating, got[0].series),
            (Some(2025), Some(7), Some(8.1), true)
        );
        assert_eq!(got[0].genres, ["Drama", "7"]);
        assert!(
            seen.recv()
                .await
                .unwrap()
                .contains("GET /catalog/series/top.json")
        );
        assert_eq!(search(&base, "a & b/c", false).await.unwrap().len(), 1);
        let request = seen.recv().await.unwrap();
        assert!(
            request.contains("GET /catalog/movie/top/search=a%20%26%20b%2Fc.json"),
            "{request}"
        );
    }

    #[test]
    fn survives_entries_that_are_not_what_they_should_be() {
        // Deterministic noise in every field, in the catalogue and in Seerr's lists.
        let odd = [
            json!(null),
            json!(true),
            json!(-1),
            json!(1.5e300),
            json!(""),
            json!("2"),
            json!("é…\u{0}"),
            json!([]),
            json!({}),
            json!("x".repeat(10_000)),
        ];
        let keys = [
            "id",
            "name",
            "title",
            "mediaType",
            "releaseInfo",
            "releaseDate",
            "description",
            "overview",
            "poster",
            "posterPath",
            "imdbRating",
            "voteAverage",
            "moviedb_id",
            "mediaInfo",
            "genres",
            "genreIds",
        ];
        let mut seed = 7usize;
        for _ in 0..5_000 {
            let mut entry_ = serde_json::Map::new();
            for k in keys {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345) % 2_147_483_648;
                entry_.insert(k.into(), odd[(seed >> 8) % odd.len()].clone());
            }
            let v = Value::Object(entry_);
            drop((meta(&v, false), entry(&v, Some(true)), entry(&v, None)));
        }
        let good = json!({ "name": 1984, "imdbRating": 8, "moviedb_id": "841" });
        let title = meta(&good, false).unwrap();
        assert_eq!(
            (title.name.as_str(), title.rating, title.tmdb),
            ("1984", Some(8.0), Some(841))
        );
    }

    #[tokio::test]
    async fn reads_seerr_lists_and_searches_with_percent_spaces() {
        let (base, mut seen) = serve(
            "200 OK",
            r#"{"results":[
                {"id":1,"mediaType":"movie","title":"Film","releaseDate":"2024-02-01","posterPath":"/p.jpg","mediaInfo":{"status":5},"genreIds":[18,1,53]},
                {"id":2,"mediaType":"tv","name":"Show","firstAirDate":"2023-01-01"},
                {"id":3,"mediaType":"person","name":"Someone"}]}"#,
        )
        .await;
        let seerr = Seerr::resume(&base, "connect.sid=abc");
        let got = seerr.search("two words").await.unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].availability, Availability::Available);
        assert_eq!(got[0].genres, ["Drama", "Thriller"]);
        assert!(got[0].poster.ends_with("/w342/p.jpg"));
        assert!(got[1].series);
        let request = seen.recv().await.unwrap();
        assert!(
            request.contains("/api/v1/search?query=two%20words"),
            "{request}"
        );
        assert!(request.to_lowercase().contains("cookie: connect.sid=abc"));
    }

    #[tokio::test]
    async fn requests_send_the_csrf_token_back() {
        let (base, mut seen) = serve("201 Created", "{}").await;
        let seerr = Seerr::resume(&base, "connect.sid=abc; XSRF-TOKEN=t0");
        seerr.ask_for(42, true).await.unwrap();
        let request = seen.recv().await.unwrap();
        assert!(request.starts_with("POST /api/v1/request"), "{request}");
        assert!(request.to_lowercase().contains("x-xsrf-token: t0"));
    }

    #[test]
    fn keeps_cookies_and_addresses_in_order() {
        let set = [
            "connect.sid=1; Path=/; HttpOnly".to_owned(),
            "XSRF-TOKEN=2; Path=/".to_owned(),
        ];
        let jar = merge("XSRF-TOKEN=0", &set);
        assert_eq!(jar, "connect.sid=1; XSRF-TOKEN=2");
        assert_eq!(
            seerr_address("http://127.0.0.1:5055/").as_deref(),
            Ok("http://127.0.0.1:5055")
        );
        assert!(seerr_address("http://seerr.example.com").is_err());
        assert!(seerr_address("https://user:pw@example.com").is_err());
    }

    #[tokio::test]
    async fn signs_in_through_jellyfin_without_handing_out_its_token() {
        let answer = |cookie: &str, body: &str| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{cookie}Connection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let cookie = "Set-Cookie: connect.sid=mine; Path=/\r\n";
        let code = r#"{"code":"123456","secret":"s3cret"}"#;
        let (seerr, mut asked) = serve_raw(answer(cookie, code)).await;
        let (jellyfin, mut allowed) = serve_raw(answer("", "")).await;
        let device = crate::DeviceInfo {
            name: "t".into(),
            id: "t".into(),
            version: "0",
        };
        let client = Client::new(&jellyfin, device.clone()).unwrap();
        let client = client.with_session("jellyfin-token", "u1");
        let session = Seerr::sign_in_with(&seerr, &client).await.unwrap();
        assert_eq!(session.cookies(), "connect.sid=mine");
        let allowed = allowed.recv().await.unwrap();
        assert!(allowed.starts_with("POST /QuickConnect/Authorize?"));
        assert!(allowed.contains("code=123456") && allowed.contains("jellyfin-token"));
        for expected in ["status", "initiate", "authenticate"] {
            let request = asked.recv().await.unwrap();
            assert!(request.lines().next().unwrap().contains(expected));
            assert!(!request.contains("jellyfin-token"));
        }

        // Something else than a code is never passed on.
        let (odd, _o) = serve_raw(answer(cookie, r#"{"code":"1&userId=x","secret":"s"}"#)).await;
        let (jellyfin, mut allowed) = serve_raw(answer("", "")).await;
        let client = Client::new(&jellyfin, device).unwrap();
        assert!(Seerr::sign_in_with(&odd, &client).await.is_err());
        assert!(allowed.try_recv().is_err());
    }

    #[test]
    fn a_release_is_told_by_its_day_and_not_by_the_year_alone() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let film = |released: &str, year, unfinished| Title {
            released: day(released),
            year,
            unfinished,
            ..Default::default()
        };
        let see = |t: Title| t.release(today);
        assert_eq!(see(film("2026-12-30", Some(2026), false)), Release::Out);
        let soon = day("2026-12-31");
        assert_eq!(
            see(film("2026-12-31", Some(2026), false)),
            Release::Coming(soon)
        );
        // This year without a day can be both.
        assert_eq!(see(film("", Some(2026), false)), Release::Unknown);
        assert_eq!(see(film("", None, false)), Release::Unknown);
        assert_eq!(see(film("", Some(2027), false)), Release::Coming(None));
        assert_eq!(see(film("", Some(2025), false)), Release::Out);
        assert_eq!(see(film("", Some(2026), true)), Release::Coming(None));
        assert_eq!(day("2027-05-07T00:00:00.000Z"), day("2027-05-07"));
        for odd in ["", "2027", "0001-01-01T00:00:00", "é2027-01-01"] {
            assert_eq!(day(odd), None);
        }
    }

    #[tokio::test]
    async fn looks_a_title_up_by_its_number_and_knows_what_was_asked_for() {
        let (base, mut seen) = serve(
            "200 OK",
            r#"{"id":9,"title":"Zelda","releaseDate":"2027-04-28","status":"Post Production","externalIds":{"imdbId":"tt9"},
                "mediaInfo":{"status":5,"requests":[{"status":3},{"status":5}]}}"#,
        )
        .await;
        let seerr = Seerr::resume(&base, "x=y");
        let title = Title {
            tmdb: Some(9),
            ..Default::default()
        };
        let got = seerr.lookup(&title).await.unwrap().unwrap();
        assert!(
            seen.recv()
                .await
                .unwrap()
                .starts_with("GET /api/v1/movie/9 ")
        );
        assert_eq!((got.released, got.unfinished), (day("2027-04-28"), true));
        assert_eq!((got.imdb.as_deref(), got.asked), (Some("tt9"), true));
        assert!(got.origin.seerr && !got.origin.catalogue);

        // Without a number a similar name isn't enough.
        let (base, _s) = serve(
            "200 OK",
            r#"{"results":[{"id":1,"mediaType":"movie","title":"Zelda Concert","releaseDate":"2027-01-01"},
                {"id":2,"mediaType":"movie","title":"Zelda","releaseDate":"2008-01-01"}]}"#,
        )
        .await;
        let title = Title {
            name: "Zelda".into(),
            year: Some(2027),
            ..Default::default()
        };
        let seerr = Seerr::resume(&base, "x=y");
        assert_eq!(seerr.lookup(&title).await.unwrap(), None);
    }

    #[test]
    fn who_asked_and_who_said_yes() {
        let user = |id: u64, name: &str, rights: u64| {
            json!({ "id": id, "displayName": name, "permissions": rights,
                    "email": "someone@example.org", "jellyfinUserId": format!("{id:032x}") })
        };
        let request = |by: &Value, decided: &Value, status: u64, day: u32, season: u64| {
            json!({ "status": status, "createdAt": format!("2026-01-0{day}"), "requestedBy": by,
                    "modifiedBy": decided, "seasons": [{ "seasonNumber": season }] })
        };
        let (max, admin) = (user(5, "Max", 32), user(1, "Admin", 2));
        let none = Value::Null;
        let read =
            |list: Vec<Value>, status: u64| askings(&json!({ "status": status, "requests": list }));

        // Approved by an administrator, then the file arrived.
        let got = read(vec![request(&max, &admin, 2, 1, 1)], 5);
        assert_eq!(got[0].by.name, "Max");
        assert_eq!(got[0].progress, Progress::Available);
        assert_eq!(got[0].approval, Approval::By(requester(&admin)));
        assert_eq!(got[0].by.jellyfin_id, format!("{:032x}", 5));

        // Approved as it was made: nobody else was involved.
        let got = read(
            vec![request(&max, &max, 2, 1, 1), request(&max, &max, 2, 2, 2)],
            3,
        );
        assert_eq!(got.len(), 1);
        assert_eq!(
            (got[0].seasons.as_slice(), &got[0].approval),
            ([1, 2].as_slice(), &Approval::Automatic)
        );

        // Waiting, and nobody named: no approver is made up.
        let got = read(vec![request(&max, &none, 1, 1, 1)], 2);
        assert_eq!(got[0].approval, Approval::Waiting);
        let got = read(vec![request(&max, &none, 2, 1, 1)], 3);
        assert_eq!(got[0].approval, Approval::Unknown);
        // Somebody without the right to approve doesn't count as approver.
        let got = read(vec![request(&max, &user(7, "Eve", 32), 2, 1, 1)], 3);
        assert_eq!(got[0].approval, Approval::Unknown);

        // A declined one only while there is nothing else.
        let got = read(vec![request(&max, &admin, 3, 1, 1)], 1);
        assert_eq!(got[0].progress, Progress::Declined);
        let got = read(
            vec![
                request(&max, &admin, 3, 1, 1),
                request(&admin, &admin, 2, 2, 1),
            ],
            3,
        );
        assert_eq!((got.len(), got[0].by.name.as_str()), (1, "Admin"));

        // An address instead of a name stays away, and nothing asks to be shown for no request.
        let nameless = json!({ "id": 9, "displayName": "who@example.org", "username": null });
        let got = read(vec![request(&nameless, &none, 1, 1, 1)], 2);
        assert_eq!(got[0].by.name, "");
        assert!(!format!("{got:?}").contains('@'));
        assert!(askings(&none).is_empty());
    }

    #[tokio::test]
    async fn others_requests_need_the_right_to_see_them() {
        for (rights, expected, complete) in [
            (32_u64, vec!["Me"], false),
            (32 | 16384, vec!["Other", "Me"], true),
            (16, vec!["Other", "Me"], true),
            (2, vec!["Other", "Me"], true),
        ] {
            // Both questions get the same answer, which holds the fields of both.
            let body = format!(
                r#"{{"id":5,"permissions":{rights},"mediaInfo":{{"status":3,"requests":[
                    {{"status":1,"createdAt":"1","requestedBy":{{"id":6,"displayName":"Other"}}}},
                    {{"status":1,"createdAt":"2","requestedBy":{{"id":5,"displayName":"Me"}}}}]}}}}"#
            );
            let (base, _s) = serve("200 OK", Box::leak(body.into_boxed_str())).await;
            let got = Seerr::resume(&base, "x=y")
                .asked_by(1, false)
                .await
                .unwrap();
            let names: Vec<&str> = got.list.iter().map(|a| a.by.name.as_str()).collect();
            assert_eq!((names, got.complete), (expected, complete), "{rights}");
        }
    }

    #[tokio::test]
    async fn answers_to_a_request_are_told_apart() {
        for (status, body, expected) in [
            (
                "201 Created",
                r#"{"media":{"status":3}}"#,
                Ok(Availability::Processing),
            ),
            (
                "201 Created",
                r#"{"media":{"status":2}}"#,
                Ok(Availability::Requested),
            ),
            // Asked for by somebody else, or no season is left.
            ("409 Conflict", "{}", Ok(Availability::Requested)),
            ("202 Accepted", "{}", Ok(Availability::Requested)),
            ("403 Forbidden", "{}", Err(Error::Forbidden)),
            ("401 Unauthorized", "{}", Err(Error::Unauthorized)),
            ("500 Internal Server Error", "{}", Err(Error::Server(500))),
        ] {
            let (base, _s) = serve(status, body).await;
            let got = Seerr::resume(&base, "x=y").ask_for(1, false).await;
            assert_eq!(format!("{got:?}"), format!("{expected:?}"), "{status}");
        }
    }
}
