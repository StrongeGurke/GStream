//! Titles that may not be on the server yet: where the lists come from, the session with Seerr,
//! and finding such a title on the server. No drawing, see `ui::discover`.

use chrono::NaiveDate;
use gstream_api::discover::{self, Availability, Release, Seerr, Title};
pub use gstream_api::is_streamed;
use gstream_api::models::{Item, Kind};
use gstream_api::services::Presence;
use gstream_api::taste::{Ident, Index, provider};
use gstream_api::{Client, ItemQuery, Result};
use serde::{Deserialize, Serialize};

use crate::secrets;
use crate::services::{SeerrState, Status};
use crate::task::{Load, Rt};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Requests {
    /// Address of Seerr, empty while it isn't connected.
    pub seerr: String,
    /// The Jellyfin user who signed in there, so that another account doesn't ask in their name.
    /// Empty in a file of 2.0.0, which the next account to sign in takes over.
    pub owner: String,
    /// Popular titles from Stremio's public catalogue while there is no Seerr.
    pub popular: bool,
    /// Accounts that said "not now" to connecting Seerr, or were asked in the setup.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub answered: std::collections::BTreeSet<String>,
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            seerr: String::new(),
            owner: String::new(),
            popular: true,
            answered: Default::default(),
        }
    }
}

fn key(address: &str) -> String {
    format!("seerr:{address}")
}

impl Requests {
    /// Where the Seerr of this account is, empty without one.
    pub fn address(&self, account: &str) -> &str {
        if self.owner.is_empty() || self.owner == account {
            &self.seerr
        } else {
            ""
        }
    }

    /// The signed-in Seerr of this account, if there is one.
    pub fn session(&self, account: &str) -> Option<Seerr> {
        let address = self.address(account);
        if address.is_empty() {
            return None;
        }
        let cookies = secrets::load(&key(address))?;
        Some(Seerr::resume(address, &cookies))
    }

    /// One sign-in is kept: a new one replaces the one before.
    pub fn remember(&mut self, session: &Seerr, account: &str) -> bool {
        let kept = secrets::store(&key(session.base()), session.cookies());
        if kept {
            if self.seerr != session.base() {
                self.forget();
            }
            session.base().clone_into(&mut self.seerr);
            account.clone_into(&mut self.owner);
        }
        kept
    }

    pub fn forget(&mut self) {
        if !self.seerr.is_empty() {
            secrets::delete(&key(&self.seerr));
            self.seerr.clear();
        }
        self.owner.clear();
    }
}

/// The lists of the home page.
#[derive(Clone, Debug, Default)]
pub struct Shelves {
    /// Shown with their rank.
    pub top: Vec<Title>,
    pub movies: Vec<Title>,
    pub series: Vec<Title>,
    /// Not released yet, only Seerr knows.
    pub soon: Vec<Title>,
    /// Asked for lately, in Seerr.
    pub requested: Vec<Title>,
}

/// What the settings and the services allow, for the home page and the discovery page.
pub fn load_shelves(cx: &crate::cx::Cx) -> Load<Shelves> {
    let Some(status) = cx.services.status() else {
        return Load::Idle;
    };
    let session = cx
        .cfg
        .requests
        .session(&cx.me.id)
        .filter(|_| status.seerr == SeerrState::SignedIn);
    cx.rt.fetch(shelves(session, popular(cx.cfg, status)))
}

/// Titles from outside are only of use if they can be streamed or asked for.
pub fn popular(cfg: &crate::config::Config, status: &Status) -> bool {
    cfg.requests.popular && status.gelato != Presence::Absent
}

/// Each of them costs a request.
const REQUESTED: usize = 12;

/// Films and series taking turns.
fn ranked(movies: &[Title], series: &[Title], count: usize) -> Vec<Title> {
    (0..movies.len().max(series.len()))
        .flat_map(|i| [movies.get(i), series.get(i)])
        .flatten()
        .take(count)
        .cloned()
        .collect()
}

/// Seerr's lists, or the public catalogue without it or while it fails. Empty when neither is
/// wanted.
pub async fn shelves(seerr: Option<Seerr>, popular: bool) -> Result<Shelves> {
    if let Some(s) = seerr {
        match from_seerr(&s).await {
            Ok(shelves) => return Ok(shelves),
            Err(e) if !popular => return Err(e),
            Err(_) => {}
        }
    }
    if !popular {
        return Ok(Shelves::default());
    }
    let (movies, series) = tokio::join!(
        discover::popular(discover::CINEMETA, false),
        discover::popular(discover::CINEMETA, true)
    );
    let (movies, series) = (movies?, series.unwrap_or_default());
    Ok(Shelves {
        top: ranked(&movies, &series, 10),
        movies,
        series,
        ..Default::default()
    })
}

async fn from_seerr(s: &Seerr) -> Result<Shelves> {
    let (top, movies, series, soon, requested) = tokio::join!(
        s.trending(),
        s.popular(false),
        s.popular(true),
        s.upcoming(),
        s.requested(REQUESTED),
    );
    let movies = movies?;
    let mut top = top.unwrap_or_default();
    top.truncate(10);
    Ok(Shelves {
        top,
        movies,
        series: series.unwrap_or_default(),
        soon: soon.unwrap_or_default(),
        requested: requested.unwrap_or_default(),
    })
}

/// The one among search results that certainly is this title, see `Ident::surely`. A file goes
/// before something that is only streamed.
pub fn pick<'a>(results: &'a [Item], title: &Title) -> Option<&'a Item> {
    let wanted = Ident::from_title(title);
    let sure = |i: &&Item| Ident::of(i).is_some_and(|id| id.surely(&wanted));
    let mut fitting: Vec<&Item> = results.iter().filter(sure).collect();
    fitting.sort_by_key(|i| is_streamed(i));
    fitting.first().copied()
}

/// Something of this server that could be it, but nobody can be sure.
fn perhaps<'a>(results: &'a [Item], title: &Title) -> Option<&'a Item> {
    let wanted = Ident::from_title(title);
    results
        .iter()
        .find(|i| !is_streamed(i) && Ident::of(i).is_some_and(|id| id.same(&wanted)))
}

/// The same titles from several sources once each, with everything any of them knows. The first
/// list decides the order.
pub fn merge(lists: impl IntoIterator<Item = Vec<Title>>) -> Vec<Title> {
    let mut out: Vec<(Ident, Title)> = Vec::new();
    for t in lists.into_iter().flatten() {
        let ident = Ident::from_title(&t);
        let Some((known, first)) = out.iter_mut().find(|(i, _)| i.surely(&ident)) else {
            out.push((ident, t));
            continue;
        };
        first.imdb = first.imdb.take().or(t.imdb);
        first.tmdb = first.tmdb.or(t.tmdb);
        first.year = first.year.or(t.year);
        first.rating = first.rating.or(t.rating);
        first.released = first.released.or(t.released);
        first.unfinished |= t.unfinished;
        first.asked |= t.asked;
        first.origin = first.origin.and(t.origin);
        for (mine, other) in [
            (&mut first.poster, t.poster),
            (&mut first.overview, t.overview),
        ] {
            if mine.is_empty() {
                *mine = other;
            }
        }
        if first.genres.is_empty() {
            first.genres = t.genres;
        }
        if first.availability == Availability::Unknown {
            first.availability = t.availability;
        }
        *known = Ident::from_title(first);
    }
    out.into_iter().map(|(_, t)| t).collect()
}

// --- Whether and where something can be watched ---

/// What the server has of a title.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: String,
    /// Through Gelato, not from a file.
    pub streamed: bool,
    pub played: bool,
}

/// How to get to see a title, from best to worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Library,
    Streamed,
    /// Not released yet, with the day if that is known.
    Coming(Option<NaiveDate>),
    /// Seerr says the server has it, although it wasn't found there.
    Available,
    Partial,
    Processing,
    Requested,
    Requestable,
    /// Gelato may find it, which only a search tells.
    Findable,
    Missing,
    /// Not known yet, or no source could tell.
    Unknown,
}

impl Reach {
    pub fn asked(self) -> bool {
        matches!(self, Self::Requested | Self::Processing | Self::Partial)
    }
}

pub fn reach(t: &Title, index: Option<&Index<Held>>, status: Option<&Status>) -> Reach {
    let ident = Ident::from_title(t);
    let held = index.and_then(|i| i.get(&ident));
    if let Release::Coming(day) = t.release(today())
        && held.is_none_or(|h| h.streamed)
    {
        // Gelato has an entry for everything there is a page about, and Seerr takes that for a
        // film the server has. Nothing of the kind can be watched before it is out.
        return match t.availability {
            Availability::Processing => Reach::Processing,
            Availability::Requested => Reach::Requested,
            _ if t.asked => Reach::Requested,
            _ => Reach::Coming(day),
        };
    }
    if let Some(held) = held {
        return if held.streamed {
            Reach::Streamed
        } else {
            Reach::Library
        };
    }
    match t.availability {
        Availability::Available => return Reach::Available,
        Availability::Partial => return Reach::Partial,
        Availability::Processing => return Reach::Processing,
        Availability::Requested => return Reach::Requested,
        Availability::Unknown => {}
    }
    match status {
        // Without the library's list it could still be there.
        _ if index.is_none() => Reach::Unknown,
        Some(s) if s.gelato == Presence::Present => Reach::Findable,
        Some(s) if s.seerr == SeerrState::SignedIn => Reach::Requestable,
        Some(s) if s.gelato == Presence::Absent && s.seerr == SeerrState::None => Reach::Missing,
        _ => Reach::Unknown,
    }
}

/// Which films and series the server has, as short as possible. Loaded when a page first shows
/// titles from elsewhere, and again once it is old or the library changed.
#[derive(Default)]
pub struct Catalogue {
    load: Load<Index<Held>>,
    /// The one before stays until the next has arrived.
    shown: Option<Index<Held>>,
    wanted: std::cell::Cell<bool>,
    at: Option<std::time::Instant>,
    epoch: u64,
}

const CATALOGUE_FRESH: std::time::Duration = std::time::Duration::from_secs(20 * 60);
const CATALOGUE_REST: std::time::Duration = std::time::Duration::from_secs(60);

impl Catalogue {
    /// Call where titles from elsewhere are drawn.
    pub fn want(&self) {
        self.wanted.set(true);
    }

    pub fn index(&self) -> Option<&Index<Held>> {
        self.want();
        self.shown.as_ref()
    }

    /// Call once per frame. `epoch` goes up when something about the library changed.
    pub fn tick(&mut self, client: &Client, rt: &Rt, epoch: u64) {
        if let Some(done) = self.load.take() {
            match done {
                Ok(index) => {
                    log::debug!("{} titles in the catalogue", index.len());
                    self.shown = Some(index);
                }
                Err(e) => log::warn!("the server's titles couldn't be listed: {e}"),
            }
        }
        let age = self.at.map(|a| a.elapsed());
        let old = age.is_none_or(|a| {
            // Changes come in bursts, and every one would read the whole list.
            a > CATALOGUE_FRESH || (epoch != self.epoch && a > CATALOGUE_REST)
        });
        if self.wanted.take() && old && !self.load.is_pending() {
            (self.at, self.epoch) = (Some(std::time::Instant::now()), epoch);
            let client = client.clone();
            self.load = rt.fetch(async move {
                let titles = client.titles().await?;
                Ok(Index::new(titles.into_iter().filter_map(|i| {
                    let held = Held {
                        streamed: is_streamed(&i),
                        played: i.user_data.played,
                        id: i.id.clone(),
                    };
                    Some((Ident::of(&i)?, held))
                })))
            });
        }
    }
}

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// Whether Gelato has an entry for something that isn't out yet. Its sources would be something
/// else, so they aren't even looked for.
pub fn not_yet(item: &Item) -> Option<Release> {
    if !is_streamed(item) {
        return None;
    }
    let known = Title {
        released: discover::day(&item.premiere_date),
        year: item.production_year,
        ..Default::default()
    };
    Some(known.release(today())).filter(|r| matches!(r, Release::Coming(_)))
}

/// Why there is nothing to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The server has nothing that certainly is this title.
    NotFound,
    /// It isn't out yet, so nobody looked.
    NotYet,
    /// The title is there, but without anything confirmed to play.
    NoSource,
}

/// What came of looking for a title on the server.
#[derive(Clone, Debug)]
pub enum Found {
    Playable(Box<Item>),
    NoSource,
    /// With something similar the server has, for somebody to decide.
    Nothing(Option<Box<Item>>),
}

/// Looks for a title on the server, which with Gelato also finds what it can stream. Never call
/// it for something that isn't out yet.
pub async fn find(client: Client, title: Title) -> Result<Found> {
    let q = ItemQuery {
        search: title.name.clone(),
        kinds: if title.series { "Series" } else { "Movie" },
        limit: 30,
        fields: "ProviderIds,PrimaryImageAspectRatio",
        count: false,
        ..Default::default()
    };
    let results = client.items(&q).await?.items;
    let Some(item) = pick(&results, &title) else {
        let similar = perhaps(&results, &title).cloned().map(Box::new);
        return Ok(Found::Nothing(similar));
    };
    if is_streamed(item) && item.kind == Kind::Movie {
        // Opening it makes Gelato look for sources.
        let full = client.item(&item.id).await?;
        if full.media_sources.is_empty() {
            return Ok(Found::NoSource);
        }
        return Ok(Found::Playable(Box::new(full)));
    }
    Ok(Found::Playable(Box::new(item.clone())))
}

/// The title to ask Seerr for in place of an item without anything to play: a film, or the series
/// of an episode.
pub fn title_of(item: &Item) -> Option<Title> {
    let (name, series) = match item.kind {
        Kind::Movie => (&item.name, false),
        Kind::Series => (&item.name, true),
        Kind::Episode => (&item.series_name, true),
        _ => return None,
    };
    if name.is_empty() {
        return None;
    }
    // An episode's numbers are its own, not the series'.
    let own = item.kind != Kind::Episode;
    Some(Title {
        name: name.clone(),
        series,
        year: item.production_year.filter(|_| own),
        overview: item.overview.clone(),
        tmdb: provider(item, "Tmdb")
            .filter(|_| own)
            .and_then(|t| t.parse().ok()),
        imdb: provider(item, "Imdb").filter(|_| own).map(str::to_owned),
        released: discover::day(&item.premiere_date).filter(|_| own),
        genres: item.genres.clone(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, year: i32, tmdb: &str) -> Item {
        Item {
            id: format!("{name}{year}"),
            name: name.into(),
            kind: Kind::Movie,
            production_year: Some(year),
            provider_ids: [("Tmdb".to_owned(), tmdb.to_owned())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn another_account_has_no_seerr() {
        let mine = Requests {
            seerr: "https://seerr.example".into(),
            owner: "me".into(),
            ..Default::default()
        };
        assert_eq!(mine.address("me"), mine.seerr);
        assert_eq!(mine.address("somebody else"), "");
        assert!(mine.session("somebody else").is_none());
    }

    #[test]
    fn picks_by_id_before_name_and_year() {
        let results = [item("Dune", 1984, "841"), item("Dune", 2021, "438631")];
        let mut title = Title {
            name: "Dune".into(),
            year: Some(2021),
            ..Default::default()
        };
        assert_eq!(pick(&results, &title).unwrap().id, "Dune2021");
        title.tmdb = Some(841);
        assert_eq!(pick(&results, &title).unwrap().id, "Dune1984");
        title.series = true;
        assert!(pick(&results, &title).is_none());
        title = Title {
            name: "Dune".into(),
            year: Some(2000),
            ..Default::default()
        };
        assert!(pick(&results, &title).is_none());
    }

    #[test]
    fn only_what_is_certain_counts() {
        let results = [item("Zelda Concert", 2027, "1"), item("Zelda", 2026, "2")];
        let film = |year, tmdb| Title {
            name: "Zelda".into(),
            year,
            tmdb,
            ..Default::default()
        };
        // Another number, another film, whatever its name is.
        assert!(pick(&results, &film(Some(2026), Some(9))).is_none());
        // One year off, or no year at all, is a guess. That is only offered.
        assert!(pick(&results, &film(Some(2027), None)).is_none());
        assert!(pick(&results, &film(None, None)).is_none());
        assert_eq!(
            perhaps(&results, &film(Some(2027), None)).unwrap().id,
            "Zelda2026"
        );
        assert!(pick(&results, &film(Some(2026), None)).is_some());
    }

    #[test]
    fn a_file_goes_before_an_entry_of_gelato() {
        let mut streamed = item("Dune", 2021, "438631");
        streamed.id = "gelato".into();
        streamed.provider_ids.insert("Stremio".into(), "tt1".into());
        let results = [streamed, item("Dune", 2021, "438631")];
        let title = title("Dune", Some(438_631), None);
        assert_eq!(pick(&results, &title).unwrap().id, "Dune2021");
    }

    /// The Zelda film: Gelato has an entry with the right number, and Seerr calls it available.
    #[test]
    fn what_is_not_released_is_neither_there_nor_searched_for() {
        let day = today() + chrono::Days::new(120);
        let zelda = Title {
            released: Some(day),
            availability: Availability::Available,
            ..title("Zelda", Some(1_177_369), None)
        };
        let entry = |streamed| Held {
            id: "x".into(),
            streamed,
            played: false,
        };
        let ident = Ident::from_title(&zelda);
        let gelato = Index::new([(ident.clone(), entry(true))]);
        let status = Status {
            gelato: Presence::Present,
            seerr: SeerrState::SignedIn,
        };
        let see = |t: &Title, i| reach(t, Some(i), Some(&status));
        assert_eq!(see(&zelda, &gelato), Reach::Coming(Some(day)));
        let asked = Title {
            asked: true,
            ..zelda.clone()
        };
        assert_eq!(see(&asked, &gelato), Reach::Requested);
        // A real file is a real file.
        let file = Index::new([(ident, entry(false))]);
        assert_eq!(see(&zelda, &file), Reach::Library);

        let mut item = item("Zelda", 2027, "1177369");
        item.premiere_date = format!("{day}T00:00:00.0000000Z");
        assert_eq!(not_yet(&item), None);
        item.provider_ids
            .insert("Stremio".into(), "tt29873948".into());
        assert_eq!(not_yet(&item), Some(Release::Coming(Some(day))));
        item.premiere_date = "2020-01-01T00:00:00Z".into();
        assert_eq!(not_yet(&item), None);
    }

    #[test]
    fn ranks_films_and_series_in_turn() {
        let t = |n: &str| Title {
            name: n.into(),
            ..Default::default()
        };
        let names: Vec<String> = ranked(&[t("a"), t("b")], &[t("x")], 3)
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["a", "x", "b"]);
    }

    fn title(name: &str, tmdb: Option<u64>, imdb: Option<&str>) -> Title {
        Title {
            name: name.into(),
            tmdb,
            imdb: imdb.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn sources_complete_each_other() {
        let seerr = Title {
            availability: Availability::Requested,
            ..title("Dune", Some(1), None)
        };
        let catalogue = Title {
            year: Some(2021),
            poster: "p".into(),
            genres: vec!["Drama".into()],
            ..title("Dune", Some(1), Some("tt1"))
        };
        // Only the number learned from the second list tells that these are the same.
        let third = title("Der Wüstenplanet", None, Some("tt1"));
        let other = title("Dune", Some(2), None);
        let got = merge([vec![seerr], vec![catalogue, other], vec![third]]);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].availability, Availability::Requested);
        assert_eq!((got[0].year, got[0].poster.as_str()), (Some(2021), "p"));
        assert_eq!(got[0].imdb.as_deref(), Some("tt1"));
        assert_eq!(got[1].tmdb, Some(2));
    }

    #[test]
    fn says_how_a_title_can_be_seen() {
        let held = |id: &str, streamed| Held {
            id: id.into(),
            streamed,
            played: false,
        };
        let index = Index::new([
            (
                Ident::from_title(&title("A", Some(1), None)),
                held("a", false),
            ),
            (
                Ident::from_title(&title("B", Some(2), None)),
                held("b", true),
            ),
        ]);
        let status = |gelato, seerr| Status { gelato, seerr };
        let none = status(Presence::Absent, SeerrState::None);
        let seerr = status(Presence::Absent, SeerrState::SignedIn);
        let gelato = status(Presence::Present, SeerrState::SignedIn);
        let see = |t: &Title, s: &Status| reach(t, Some(&index), Some(s));
        assert_eq!(see(&title("A", Some(1), None), &none), Reach::Library);
        assert_eq!(see(&title("B", Some(2), None), &none), Reach::Streamed);
        let c = title("C", Some(3), None);
        assert_eq!(see(&c, &none), Reach::Missing);
        assert_eq!(see(&c, &seerr), Reach::Requestable);
        assert_eq!(see(&c, &gelato), Reach::Findable);
        assert_eq!(
            see(&c, &status(Presence::Unknown, SeerrState::Unreachable)),
            Reach::Unknown
        );
        // As long as the library's list is missing, nothing is claimed.
        assert_eq!(reach(&c, None, Some(&seerr)), Reach::Unknown);
        let asked = Title {
            availability: Availability::Processing,
            ..c
        };
        assert_eq!(see(&asked, &seerr), Reach::Processing);
        assert_eq!(reach(&asked, None, None), Reach::Processing);
    }
}

#[cfg(test)]
mod probe {
    use super::*;

    /// Prints what the real servers of GSTREAM_PROFILE say about GSTREAM_TITLE.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "asks real servers"]
    async fn probe() {
        let cfg = crate::config::Config::load();
        let a = cfg.account().unwrap().clone();
        let token = secrets::load(&a.key()).unwrap();
        let c = Client::new(&a.server, cfg.device())
            .unwrap()
            .with_session(&token, &a.user_id);
        let name = std::env::var("GSTREAM_TITLE").unwrap();
        let q = ItemQuery {
            search: name.clone(),
            kinds: "Movie,Series",
            limit: 30,
            fields: "ProviderIds",
            count: false,
            ..Default::default()
        };
        for i in c.items(&q).await.unwrap().items {
            println!(
                "JF {:?} {:?} {:?} prem={} streamed={} ids={:?}",
                i.kind,
                i.name,
                i.production_year,
                i.premiere_date,
                is_streamed(&i),
                i.provider_ids
            );
        }
        let Some(cookies) = secrets::load(&key(&std::env::var("GSTREAM_SEERR").unwrap())) else {
            println!("no seerr session");
            return;
        };
        let s = Seerr::resume(&std::env::var("GSTREAM_SEERR").unwrap(), &cookies);
        println!("SEERR {:?}", s.check().await);
        for t in s.search(&name).await.unwrap().iter().take(6) {
            println!(
                "S {:?} {:?} {:?} {:?} {:?} {:?}",
                t.name, t.series, t.year, t.released, t.tmdb, t.availability
            );
        }
        let t = s.search(&name).await.unwrap()[0].clone();
        println!(
            "D {:?}",
            s.title(t.tmdb.unwrap(), t.series).await.unwrap().map(|d| (
                d.name,
                d.released,
                d.unfinished,
                d.imdb,
                d.availability
            ))
        );
        for t in s.upcoming().await.unwrap().iter().take(8) {
            println!("U {:?} {:?} {:?}", t.name, t.released, t.availability);
        }
    }
}
