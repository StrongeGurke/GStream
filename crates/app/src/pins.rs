//! Filtered views of a library that the user kept on the home page, such as unwatched anime.
//! No I/O: a pin is what to ask the server, under which name, and for which account.

use gstream_api::{ItemQuery, SortBy};
use serde::{Deserialize, Serialize};

/// Every row is a question to the server each time the home page loads.
pub const MOST: usize = 12;
/// Cards in one row.
pub const CARDS: usize = 24;

const KINDS: [&str; 12] = [
    "",
    "Movie",
    "Series",
    "Episode",
    "Movie,Series",
    "BoxSet",
    "MusicAlbum",
    "Audio",
    "MusicVideo",
    "Book,AudioBook",
    "Photo,Video",
    "Movie,Episode,Video",
];
/// Kinds that have one tab of their own.
const MORE: [&str; 6] = [
    "Book",
    "AudioBook",
    "Photo",
    "Video",
    "Playlist",
    "MusicArtist",
];
const STATUS: [&str; 3] = ["", "Continuing", "Ended"];

fn known(value: &str, list: &[&'static str]) -> Option<&'static str> {
    list.iter().copied().find(|k| *k == value)
}

/// What was asked of a library, without what only belongs to one visit (page, letter).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub parent: String,
    pub kinds: String,
    pub recursive: bool,
    pub sort: SortBy,
    pub descending: bool,
    pub genre: String,
    pub year: Option<i32>,
    pub decade: Option<i32>,
    pub rating: String,
    pub favorite: bool,
    pub played: Option<bool>,
    pub started: bool,
    pub tag: String,
    pub status: String,
    pub min_rating: Option<u8>,
    pub hd: bool,
    pub uhd: bool,
    pub subtitles: bool,
    pub language: String,
    pub person: String,
    pub studio: String,
    pub artist: String,
}

impl Filter {
    /// `None` for a query that names kinds this can't keep.
    pub fn of(q: &ItemQuery) -> Option<Self> {
        known(q.kinds, &KINDS).or_else(|| known(q.kinds, &MORE))?;
        Some(Self {
            parent: q.parent.clone(),
            kinds: q.kinds.into(),
            recursive: q.recursive,
            sort: q.sort,
            descending: q.descending,
            genre: q.genre.clone(),
            year: q.year,
            decade: q.decade,
            rating: q.rating.clone(),
            favorite: q.favorite,
            played: q.played,
            started: q.started,
            tag: q.tag.clone(),
            status: q.status.into(),
            min_rating: q.min_rating,
            hd: q.hd,
            uhd: q.uhd,
            subtitles: q.subtitles,
            language: q.language.clone(),
            person: q.person.clone(),
            studio: q.studio.clone(),
            artist: q.artist.clone(),
        })
    }

    pub fn query(&self) -> ItemQuery {
        ItemQuery {
            parent: self.parent.clone(),
            kinds: known(&self.kinds, &KINDS)
                .or_else(|| known(&self.kinds, &MORE))
                .unwrap_or(""),
            recursive: self.recursive,
            sort: self.sort,
            descending: self.descending,
            genre: self.genre.clone(),
            year: self.year,
            decade: self.decade,
            rating: self.rating.clone(),
            favorite: self.favorite,
            played: self.played,
            started: self.started,
            tag: self.tag.clone(),
            status: known(&self.status, &STATUS).unwrap_or(""),
            min_rating: self.min_rating,
            hd: self.hd,
            uhd: self.uhd,
            subtitles: self.subtitles,
            language: self.language.clone(),
            person: self.person.clone(),
            studio: self.studio.clone(),
            artist: self.artist.clone(),
            limit: CARDS,
            // A row shows cards, not how many there would be.
            count: false,
            ..ItemQuery::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    /// Which account, see `Account::key`. Libraries have ids of their own on every server.
    pub account: String,
    pub name: String,
    pub filter: Filter,
}

/// Whether this view is on the home page of the account.
pub fn position(pins: &[Pin], account: &str, filter: &Filter) -> Option<usize> {
    pins.iter()
        .position(|p| p.account == account && &p.filter == filter)
}

/// Keeps a view, unless the account has as many as fit. Returns whether it is kept now.
pub fn add(pins: &mut Vec<Pin>, pin: Pin) -> bool {
    if position(pins, &pin.account, &pin.filter).is_some() {
        return true;
    }
    let full = pins.iter().filter(|p| p.account == pin.account).count() >= MOST;
    if !full {
        let mut pin = pin;
        // Two rows of one name couldn't be told apart, and would scroll together.
        let taken = |name: &str| (pins.iter()).any(|p| p.account == pin.account && p.name == name);
        let base = pin.name.clone();
        let mut n = 2;
        while taken(&pin.name) {
            pin.name = format!("{base} ({n})");
            n += 1;
        }
        pins.push(pin);
    }
    !full
}

/// Leaves out what can't be read, instead of refusing all settings because of it.
pub fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Pin>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anime() -> ItemQuery {
        ItemQuery {
            parent: "lib".into(),
            kinds: "Series",
            genre: "Anime".into(),
            played: Some(false),
            sort: SortBy::DateAdded,
            descending: true,
            letter: Some('a'),
            start: 200,
            ..Default::default()
        }
    }

    #[test]
    fn a_pin_asks_what_the_library_showed() {
        let back = Filter::of(&anime()).unwrap().query();
        let mut expected = anime();
        (expected.letter, expected.start, expected.limit) = (None, 0, CARDS);
        expected.count = false;
        assert_eq!(format!("{back:?}"), format!("{expected:?}"));
    }

    #[test]
    fn every_account_has_its_own_rows_and_not_endlessly_many() {
        let filter = Filter::of(&anime()).unwrap();
        let pin = |account: &str, genre: String| Pin {
            account: account.into(),
            name: genre.clone(),
            filter: Filter {
                genre,
                ..filter.clone()
            },
        };
        let mut pins = Vec::new();
        for n in 0..MOST {
            assert!(add(&mut pins, pin("a", n.to_string())));
        }
        assert!(add(&mut pins, pin("a", "0".into())), "already there");
        assert!(!add(&mut pins, pin("a", "more".into())));
        assert!(add(&mut pins, pin("b", "more".into())));
        assert_eq!(pins.len(), MOST + 1);
        assert_eq!(position(&pins, "b", &pins[MOST].filter.clone()), Some(MOST));
        assert_eq!(position(&pins, "a", &pins[MOST].filter.clone()), None);
    }

    #[test]
    fn no_two_rows_share_a_name() {
        let filter = Filter::of(&anime()).unwrap();
        let mut pins = Vec::new();
        for descending in [true, false] {
            let pin = Pin {
                account: "a".into(),
                name: "Shows".into(),
                filter: Filter {
                    descending,
                    ..filter.clone()
                },
            };
            assert!(add(&mut pins, pin));
        }
        assert_eq!(pins[1].name, "Shows (2)");
    }

    #[test]
    fn a_broken_row_does_not_take_the_others_with_it() {
        #[derive(Deserialize)]
        struct File {
            #[serde(deserialize_with = "read")]
            pins: Vec<Pin>,
        }
        let text = r#"{"pins":[{"name":"good","filter":{"sort":"DateAdded"}},{"filter":{"sort":"Unknown"}}]}"#;
        let file: File = serde_json::from_str(text).unwrap();
        assert_eq!(file.pins.len(), 1);
        assert_eq!(file.pins[0].name, "good");
    }
}
