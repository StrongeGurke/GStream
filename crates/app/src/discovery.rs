//! What the user chose about discovery: which rows the home page has and in which order, and what
//! they said about titles, kept apart for every account on every server. Stored in the settings on
//! this PC and never sent anywhere.

use std::collections::BTreeMap;

use gstream_api::taste::{Feedback, Ident, Opinion};
use serde::{Deserialize, Serialize};

use crate::i18n::mark;

/// The rows of the home page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RowKind {
    Continue,
    Reading,
    NextUp,
    /// Filtered views the user kept, see `pins`.
    Pinned,
    ForYou,
    Trending,
    Added,
    Because,
    PopularMovies,
    MyList,
    People,
    PopularSeries,
    Requested,
    Genres,
    Streamed,
    Gems,
    Best,
    Server,
    Soon,
    Again,
}

impl RowKind {
    /// In the order they have at the start, with what is on then.
    pub const ALL: [(Self, bool); 20] = [
        (Self::Continue, true),
        (Self::Reading, true),
        (Self::NextUp, true),
        (Self::Pinned, true),
        (Self::ForYou, true),
        (Self::Trending, true),
        (Self::Added, true),
        (Self::Because, true),
        (Self::PopularMovies, true),
        (Self::MyList, true),
        (Self::People, true),
        (Self::PopularSeries, true),
        (Self::Requested, true),
        (Self::Genres, true),
        (Self::Streamed, false),
        (Self::Gems, true),
        (Self::Best, true),
        // Much the same as `Because`, worked out by the server.
        (Self::Server, false),
        (Self::Soon, true),
        (Self::Again, true),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Continue => mark("Continue watching"),
            Self::Reading => mark("Continue reading and listening"),
            Self::NextUp => mark("Next up"),
            Self::ForYou => mark("Recommended for you"),
            Self::Trending => mark("Trending now"),
            Self::Added => mark("New in your library"),
            Self::Because => mark("Because you watched …"),
            Self::PopularMovies => mark("Popular movies"),
            Self::MyList => mark("My list"),
            Self::People => mark("More with people you like"),
            Self::PopularSeries => mark("Popular series"),
            Self::Requested => mark("Requested"),
            Self::Genres => mark("Genres you like"),
            Self::Streamed => mark("Available through Gelato"),
            Self::Gems => mark("Hidden gems"),
            Self::Best => mark("Top rated you haven't seen"),
            Self::Server => mark("Suggestions of the server"),
            Self::Soon => mark("Coming soon"),
            Self::Again => mark("Watch again"),
            Self::Pinned => mark("Your saved views"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::ForYou => mark("The best of everything that fits what you watch."),
            Self::Trending | Self::PopularMovies | Self::PopularSeries => {
                mark("From Seerr or the public catalogue, also beyond your library.")
            }
            Self::MyList => mark("Your favorites."),
            Self::Gems => mark("Well rated, and waiting in your library for a long time."),
            Self::Requested => mark("What was asked for in Seerr, and how far it is."),
            Self::Streamed => mark("What Gelato added to your server last."),
            Self::Server => mark("Jellyfin's own rows for films."),
            Self::Soon => mark("Needs Seerr."),
            Self::Pinned => mark("Filtered views you kept from your libraries."),
            _ => "",
        }
    }

    /// Worked out from what the user watches.
    pub fn is_personal(self) -> bool {
        matches!(
            self,
            Self::ForYou
                | Self::Because
                | Self::People
                | Self::Genres
                | Self::Gems
                | Self::Server
                | Self::Again
        )
    }
}

/// What the home page shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub spotlight: bool,
    /// Every row once, in the user's order, and whether it is on.
    #[serde(deserialize_with = "crate::config::readable")]
    pub rows: Vec<(RowKind, bool)>,

    // Switches of versions before 3.0. Read once, never written.
    #[serde(skip_serializing)]
    pub reading: Option<bool>,
    #[serde(skip_serializing)]
    pub next_up: Option<bool>,
    #[serde(skip_serializing)]
    pub recommendations: Option<bool>,
    #[serde(skip_serializing)]
    pub discover: Option<bool>,
    #[serde(skip_serializing)]
    pub my_list: Option<bool>,
    #[serde(skip_serializing)]
    pub genres: Option<bool>,
    #[serde(skip_serializing)]
    pub rewatch: Option<bool>,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            spotlight: true,
            rows: RowKind::ALL.to_vec(),
            reading: None,
            next_up: None,
            recommendations: None,
            discover: None,
            my_list: None,
            genres: None,
            rewatch: None,
        }
    }
}

impl Home {
    /// Takes over older switches, and makes sure that every row is there once.
    pub fn repair(&mut self) {
        use RowKind::*;
        let mut seen = Vec::new();
        self.rows.retain(|(r, _)| {
            let new = !seen.contains(r);
            seen.push(*r);
            new
        });
        for (n, (row, on)) in RowKind::ALL.into_iter().enumerate() {
            if !seen.contains(&row) {
                // Rows of later versions go to where they would be.
                self.rows.insert(n.min(self.rows.len()), (row, on));
            }
        }
        for (old, rows) in [
            (self.reading.take(), &[Reading][..]),
            (self.next_up.take(), &[NextUp]),
            (
                self.recommendations.take(),
                &[ForYou, Because, People, Gems, Best],
            ),
            (
                self.discover.take(),
                &[Trending, PopularMovies, PopularSeries, Soon, Requested],
            ),
            (self.my_list.take(), &[MyList]),
            (self.genres.take(), &[Genres]),
            (self.rewatch.take(), &[Again]),
        ] {
            if old == Some(false) {
                for (row, on) in &mut self.rows {
                    *on &= !rows.contains(row);
                }
            }
        }
    }

    pub fn shows(&self, row: RowKind) -> bool {
        self.rows.iter().any(|(r, on)| *r == row && *on)
    }

    /// Any row with titles from outside of the library.
    pub fn outside(&self) -> bool {
        use RowKind::*;
        [Trending, PopularMovies, PopularSeries, Soon, Requested]
            .into_iter()
            .any(|r| self.shows(r))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Discovery {
    /// Suggestions are worked out from what was watched.
    pub personal: bool,
    /// Search terms may go to the public catalogue.
    pub search_outside: bool,
    /// By account, see `Account::key`.
    feedback: BTreeMap<String, Feedback>,
    /// Goes up with every change of the feedback, so that pages notice without comparing it.
    #[serde(skip)]
    pub version: u32,
    #[serde(skip)]
    undo: Option<(String, Feedback)>,
}

impl Default for Discovery {
    fn default() -> Self {
        Self {
            personal: true,
            search_outside: false,
            feedback: BTreeMap::new(),
            version: 0,
            undo: None,
        }
    }
}

impl Discovery {
    pub fn of(&self, account: &str) -> Feedback {
        self.feedback.get(account).cloned().unwrap_or_default()
    }

    pub fn about(&self, account: &str, ident: &Ident) -> Option<Opinion> {
        self.feedback.get(account)?.about(ident)
    }

    pub fn change(&mut self, account: &str, edit: impl FnOnce(&mut Feedback)) {
        let entry = self.feedback.entry(account.to_owned()).or_default();
        self.undo = Some((account.to_owned(), entry.clone()));
        edit(entry);
        if entry.is_empty() {
            self.feedback.remove(account);
        }
        self.version += 1;
    }

    /// Notes again what stood before a thumb the server refused.
    pub fn restore(
        &mut self,
        account: &str,
        about: Ident,
        genres: &[String],
        said: Option<Opinion>,
    ) {
        self.change(account, |f| match said {
            Some(o) => f.say(about, genres, o),
            None => f.forget(&about),
        });
        self.undo = None;
    }

    /// Takes the last change back. Only that one, and only for the account it belongs to.
    pub fn undo(&mut self, account: &str) -> bool {
        let Some((_, before)) = self.undo.take_if(|(who, _)| who == account) else {
            return false;
        };
        if before.is_empty() {
            self.feedback.remove(account);
        } else {
            self.feedback.insert(account.to_owned(), before);
        }
        self.version += 1;
        true
    }

    /// An account that was signed out of leaves nothing behind.
    pub fn forget(&mut self, account: &str) {
        self.feedback.remove(account);
        self.undo = None;
        self.version += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(name: &str) -> Ident {
        Ident {
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn accounts_dont_see_each_others_opinions_and_changes_can_be_undone() {
        let mut d = Discovery::default();
        d.change("a@s", |f| f.say(film("X"), &[], Opinion::Hidden));
        assert_eq!(d.about("a@s", &film("X")), Some(Opinion::Hidden));
        assert_eq!(d.about("b@s", &film("X")), None);
        assert_eq!(d.about("a@t", &film("X")), None);
        d.change("a@s", |f| f.say(film("Y"), &[], Opinion::Less));
        // Somebody else signed in meanwhile.
        assert!(!d.undo("b@s"));
        assert!(d.undo("a@s"));
        assert_eq!(d.about("a@s", &film("Y")), None);
        assert_eq!(d.about("a@s", &film("X")), Some(Opinion::Hidden));
        assert!(!d.undo("a@s"));
        let text = serde_json::to_string(&d).unwrap();
        let read: Discovery = serde_json::from_str(&text).unwrap();
        assert_eq!(read.about("a@s", &film("X")), Some(Opinion::Hidden));
        d.forget("a@s");
        assert!(d.of("a@s").is_empty());
    }

    #[test]
    fn older_switches_turn_rows_off() {
        let mut h: Home = serde_json::from_str(
            r#"{"spotlight":false,"reading":true,"recommendations":false,"discover":false}"#,
        )
        .unwrap();
        h.repair();
        assert!(!h.spotlight && h.shows(RowKind::Reading) && h.shows(RowKind::MyList));
        for off in [RowKind::ForYou, RowKind::Because, RowKind::Trending] {
            assert!(!h.shows(off), "{off:?}");
        }
        assert!(!h.outside());
        let text = serde_json::to_string(&h).unwrap();
        assert!(!text.contains("recommendations"), "{text}");
        // Reading its own file changes nothing.
        let mut again: Home = serde_json::from_str(&text).unwrap();
        again.repair();
        assert_eq!(again, h);
    }

    #[test]
    fn odd_lists_of_rows_are_repaired() {
        let text =
            r#"{"rows":[["Soon",true],["Soon",false],["FromTheFuture",true],7,["Added",false]]}"#;
        let mut h: Home = serde_json::from_str(text).unwrap();
        h.repair();
        assert_eq!(h.rows.len(), RowKind::ALL.len());
        assert!(h.shows(RowKind::Soon) && !h.shows(RowKind::Added));
        let mut kinds: Vec<_> = h.rows.iter().map(|r| r.0).collect();
        kinds.dedup();
        assert_eq!(kinds.len(), RowKind::ALL.len());
    }
}
