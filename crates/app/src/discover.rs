//! Titles that may not be on the server yet: where the lists come from, the session with Seerr,
//! and finding such a title on the server. No drawing, see `ui::discover`.

use gstream_api::discover::{self, Seerr, Title};
use gstream_api::models::{Item, Kind};
use gstream_api::{Client, ItemQuery, Result};
use serde::{Deserialize, Serialize};

use crate::secrets;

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
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            seerr: String::new(),
            owner: String::new(),
            popular: true,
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
}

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
        soon: Vec::new(),
    })
}

async fn from_seerr(s: &Seerr) -> Result<Shelves> {
    let (top, movies, series, soon) = tokio::join!(
        s.trending(),
        s.popular(false),
        s.popular(true),
        s.upcoming()
    );
    let movies = movies?;
    let mut top = top.unwrap_or_default();
    top.truncate(10);
    Ok(Shelves {
        top,
        movies,
        series: series.unwrap_or_default(),
        soon: soon.unwrap_or_default(),
    })
}

fn provider<'a>(item: &'a Item, name: &str) -> Option<&'a str> {
    item.provider_ids
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// The one among search results that is this title.
pub fn pick<'a>(results: &'a [Item], title: &Title) -> Option<&'a Item> {
    let kind = if title.series {
        Kind::Series
    } else {
        Kind::Movie
    };
    let results = || results.iter().filter(|i| i.kind == kind);
    let tmdb = title.tmdb.map(|t| t.to_string());
    results()
        .find(|i| {
            (title.imdb.is_some() && provider(i, "Imdb") == title.imdb.as_deref())
                || (tmdb.is_some() && provider(i, "Tmdb") == tmdb.as_deref())
        })
        .or_else(|| {
            let name = title.name.to_lowercase();
            results().find(|i| {
                i.name.to_lowercase() == name
                    && match (i.production_year, title.year) {
                        (Some(a), Some(b)) => (a - b).abs() <= 1,
                        _ => true,
                    }
            })
        })
}

/// Looks for a title on the server, which with Gelato also finds what it can stream.
pub async fn find(client: Client, title: Title) -> Result<Option<Item>> {
    let q = ItemQuery {
        search: title.name.clone(),
        kinds: if title.series { "Series" } else { "Movie" },
        limit: 30,
        fields: "ProviderIds,PrimaryImageAspectRatio",
        count: false,
        ..Default::default()
    };
    let results = client.items(&q).await?.items;
    Ok(pick(&results, &title).cloned())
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
        ..Default::default()
    })
}

/// Whether the server may have to look for streams first, which takes a while.
pub fn is_streamed(item: &Item) -> bool {
    matches!(item.kind, Kind::Movie | Kind::Series | Kind::Episode)
        && (provider(item, "Stremio").is_some() || provider(item, "Gelato").is_some())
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
            popular: true,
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
}
