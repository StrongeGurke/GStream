//! What somebody likes, worked out on this PC from what the server knows and from what they said
//! themselves. Pure calculation: nothing here uses the network, and nothing leaves the PC.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::discover::Title;
use crate::models::{Item, Kind};

/// Which film or series something is, wherever it was found. Numbers of databases count first;
/// name, year and kind only where they are missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default)]
pub struct Ident {
    pub name: String,
    pub series: bool,
    pub year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imdb: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmdb: Option<u64>,
}

pub fn provider<'a>(item: &'a Item, name: &str) -> Option<&'a str> {
    item.provider_ids
        .iter()
        .find(|(k, v)| k.eq_ignore_ascii_case(name) && !v.is_empty())
        .map(|(_, v)| v.as_str())
}

/// Letters and digits only, in lowercase, so that "Spider-Man: Home" is "spider man home".
pub fn plain(name: &str) -> String {
    let mut out = String::new();
    for word in name.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’') {
        let word: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
        if !word.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.extend(word.chars().flat_map(char::to_lowercase));
        }
    }
    out
}

/// Libraries without metadata call a film "Heat (1995)", like its folder.
fn without_year(name: &str) -> (&str, Option<i32>) {
    let split = || {
        let (rest, year) = name.trim_end().strip_suffix(')')?.rsplit_once(" (")?;
        let digits = year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit());
        (digits && !rest.trim().is_empty()).then_some((rest.trim_end(), year.parse().ok()))
    };
    split().unwrap_or((name, None))
}

impl Ident {
    /// Only films and series, everything else has no counterpart elsewhere.
    pub fn of(item: &Item) -> Option<Self> {
        if !matches!(item.kind, Kind::Movie | Kind::Series) || item.name.is_empty() {
            return None;
        }
        let (name, year) = without_year(&item.name);
        Some(Self {
            name: name.to_owned(),
            series: item.kind == Kind::Series,
            year: item.production_year.or(year),
            imdb: provider(item, "Imdb").map(str::to_owned),
            tmdb: provider(item, "Tmdb").and_then(|t| t.parse().ok()),
        })
    }

    pub fn from_title(t: &Title) -> Self {
        Self {
            name: t.name.clone(),
            series: t.series,
            year: t.year,
            imdb: t.imdb.clone(),
            tmdb: t.tmdb,
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        if self.series != other.series {
            return false;
        }
        // One number in common decides, whatever the names are.
        let imdb = self.imdb.as_ref().zip(other.imdb.as_ref());
        let tmdb = self.tmdb.zip(other.tmdb);
        if let Some((a, b)) = imdb {
            return a == b;
        }
        if let Some((a, b)) = tmdb {
            return a == b;
        }
        let years = match (self.year, other.year) {
            // Release dates differ between countries.
            (Some(a), Some(b)) => (a - b).abs() <= 1,
            _ => true,
        };
        let name = plain(&self.name);
        years && !name.is_empty() && name == plain(&other.name)
    }
}

impl Ident {
    /// Certainly the same, good enough to play it. `same` is for things that may be a little wrong,
    /// like suggestions. A number both know decides; without one, name and year have to be equal.
    pub fn surely(&self, other: &Self) -> bool {
        if self.series != other.series {
            return false;
        }
        let imdb = self.imdb.as_ref().zip(other.imdb.as_ref());
        let tmdb = self.tmdb.zip(other.tmdb);
        let imdb = imdb.map(|(a, b)| a == b);
        let tmdb = tmdb.map(|(a, b)| a == b);
        if imdb.is_some() || tmdb.is_some() {
            return imdb == Some(true) || tmdb == Some(true);
        }
        let name = plain(&self.name);
        let years = self.year.zip(other.year).is_some_and(|(a, b)| a == b);
        years && !name.is_empty() && name == plain(&other.name)
    }
}

/// Finds titles quickly by any of their names.
#[derive(Clone, Debug, Default)]
pub struct Index<T> {
    all: Vec<(Ident, T)>,
    imdb: HashMap<String, usize>,
    tmdb: HashMap<(bool, u64), usize>,
    names: HashMap<(bool, String), Vec<usize>>,
}

impl<T> Index<T> {
    pub fn new(entries: impl IntoIterator<Item = (Ident, T)>) -> Self {
        let mut out = Self {
            all: Vec::new(),
            imdb: HashMap::new(),
            tmdb: HashMap::new(),
            names: HashMap::new(),
        };
        for (ident, value) in entries {
            let n = out.all.len();
            if let Some(id) = &ident.imdb {
                out.imdb.entry(id.clone()).or_insert(n);
            }
            if let Some(id) = ident.tmdb {
                out.tmdb.entry((ident.series, id)).or_insert(n);
            }
            let name = (ident.series, plain(&ident.name));
            out.names.entry(name).or_default().push(n);
            out.all.push((ident, value));
        }
        out
    }

    pub fn get(&self, ident: &Ident) -> Option<&T> {
        let imdb = ident.imdb.as_ref().and_then(|i| self.imdb.get(i)).copied();
        let tmdb = (ident.tmdb).and_then(|t| self.tmdb.get(&(ident.series, t)).copied());
        let n = imdb.or(tmdb).or_else(|| {
            let list = self.names.get(&(ident.series, plain(&ident.name)))?;
            list.iter().copied().find(|n| self.all[*n].0.surely(ident))
        })?;
        Some(&self.all[n].1)
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// What somebody said about a title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Opinion {
    /// More like this.
    More,
    /// Less like this.
    Less,
    /// Not shown again, and a little less of its kind.
    NotInterested,
    /// Not shown again. Says nothing about taste.
    Hidden,
    /// Watched somewhere else.
    Seen,
    /// What was watched here isn't a reason to recommend anything.
    Ignore,
}

impl Opinion {
    /// The title itself doesn't show up in suggestions any more.
    pub fn hides(self) -> bool {
        matches!(self, Self::NotInterested | Self::Hidden | Self::Seen)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remark {
    pub about: Ident,
    pub opinion: Opinion,
    /// What it stands for, as the title may not be on the server.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
}

/// Everything somebody said, for one account on one server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feedback {
    /// The newest last.
    pub remarks: Vec<Remark>,
    pub hidden_genres: BTreeSet<String>,
}

/// More would only make the settings slow; the oldest go first.
const MOST_REMARKS: usize = 1000;

impl Feedback {
    pub fn is_empty(&self) -> bool {
        self.remarks.is_empty() && self.hidden_genres.is_empty()
    }

    /// Replaces what was said about the same title before.
    pub fn say(&mut self, about: Ident, genres: &[String], opinion: Opinion) {
        self.remarks.retain(|r| !r.about.same(&about));
        self.remarks.push(Remark {
            about,
            opinion,
            genres: genres.iter().take(5).cloned().collect(),
        });
        let extra = self.remarks.len().saturating_sub(MOST_REMARKS);
        self.remarks.drain(..extra);
    }

    pub fn about(&self, ident: &Ident) -> Option<Opinion> {
        self.remarks
            .iter()
            .find(|r| r.about.same(ident))
            .map(|r| r.opinion)
    }

    pub fn forget(&mut self, ident: &Ident) {
        self.remarks.retain(|r| !r.about.same(ident));
    }

    fn genre_hidden(&self, genres: &[String]) -> bool {
        genres
            .iter()
            .any(|g| self.hidden_genres.iter().any(|h| h.eq_ignore_ascii_case(g)))
    }

    pub fn allows_genres(&self, item: &Item) -> bool {
        !self.genre_hidden(&item.genres)
    }

    /// Whether a title may be suggested.
    pub fn allows(&self, ident: &Ident, genres: &[String]) -> bool {
        !self.genre_hidden(genres) && !self.about(ident).is_some_and(Opinion::hides)
    }

    pub fn allows_item(&self, item: &Item) -> bool {
        let known = Ident::of(item);
        !self.genre_hidden(&item.genres)
            && !known.is_some_and(|i| self.about(&i).is_some_and(Opinion::hides))
    }

    pub fn allows_title(&self, t: &Title) -> bool {
        self.allows(&Ident::from_title(t), &t.genres)
    }
}

/// Weights of genres, people and decades. Positive is liked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taste {
    genres: HashMap<String, f32>,
    people: HashMap<String, (String, f32)>,
    decades: HashMap<i32, f32>,
}

/// After this many titles, something watched counts half.
const HALF_LIFE: f32 = 12.0;

fn decade(year: i32) -> i32 {
    year.div_euclid(10)
}

impl Taste {
    /// `watched` has the latest first. Favourites count more, rewatched titles too.
    pub fn new(watched: &[Item], favourites: &[Item], said: &Feedback) -> Self {
        let mut out = Self::default();
        let counts = |i: &Item| {
            Ident::of(i).is_none_or(|id| said.about(&id) != Some(Opinion::Ignore))
                && !said.genre_hidden(&i.genres)
        };
        for (age, item) in watched.iter().enumerate().filter(|(_, i)| counts(i)) {
            let recent = 0.5_f32.powf(age as f32 / HALF_LIFE);
            let often = 1.0 + (item.user_data.play_count.max(1) as f32).ln().min(1.5) * 0.4;
            out.learn(item, (0.35 + 0.65 * recent) * often);
        }
        for item in favourites.iter().filter(|i| counts(i)) {
            out.learn(item, 1.4);
        }
        for r in &said.remarks {
            let weight = match r.opinion {
                Opinion::More => 2.5,
                Opinion::Less => -2.5,
                Opinion::NotInterested => -0.8,
                Opinion::Seen => 0.4,
                Opinion::Hidden | Opinion::Ignore => continue,
            };
            out.add_genres(&r.genres, weight);
        }
        // Long and short histories should give numbers of the same size.
        let most = |m: &mut dyn Iterator<Item = f32>| m.fold(0.0_f32, |a, b| a.max(b.abs()));
        let g = most(&mut out.genres.values().copied()).max(0.01);
        out.genres.values_mut().for_each(|v| *v /= g);
        let p = most(&mut out.people.values().map(|p| p.1)).max(0.01);
        out.people.values_mut().for_each(|v| v.1 /= p);
        let d = most(&mut out.decades.values().copied()).max(0.01);
        out.decades.values_mut().for_each(|v| *v /= d);
        out
    }

    fn add_genres(&mut self, genres: &[String], weight: f32) {
        // A film with six genres is no better example of each than one with two.
        let share = weight / (genres.len().clamp(1, 5) as f32).sqrt();
        for g in genres.iter().take(5) {
            *self.genres.entry(g.to_lowercase()).or_default() += share;
        }
    }

    fn learn(&mut self, item: &Item, weight: f32) {
        self.add_genres(&item.genres, weight);
        // Whoever comes first in the credits is why people watch something.
        let known = |p: &&crate::models::Person| matches!(p.kind.as_str(), "Actor" | "Director");
        for p in item.people.iter().filter(known).take(6) {
            let share = if p.kind == "Director" { 1.2 } else { 1.0 };
            let entry = self.people.entry(p.id.clone()).or_default();
            entry.0.clone_from(&p.name);
            entry.1 += weight * share;
        }
        if let Some(y) = item.production_year {
            *self.decades.entry(decade(y)).or_default() += weight;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.genres.is_empty() && self.people.is_empty()
    }

    /// Genres in the order they are liked, by their name on the server.
    pub fn top_genres(&self, names: &[Item], count: usize) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut all: Vec<(&str, f32)> = names
            .iter()
            .flat_map(|i| &i.genres)
            .filter(|g| seen.insert(g.to_lowercase()))
            .filter_map(|g| Some((g.as_str(), *self.genres.get(&g.to_lowercase())?)))
            .filter(|(_, w)| *w > 0.0)
            .collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        all.into_iter()
            .take(count)
            .map(|(g, _)| g.to_owned())
            .collect()
    }

    /// Id and name of the people seen most, if they were in more than one title.
    pub fn top_people(&self, watched: &[Item], count: usize) -> Vec<(String, String)> {
        let titles = |id: &str| {
            let with = |i: &&Item| i.people.iter().any(|p| p.id == id);
            watched.iter().filter(with).count()
        };
        let mut all: Vec<(&String, &(String, f32))> = self
            .people
            .iter()
            .filter(|(id, p)| p.1 > 0.0 && titles(id) >= 2)
            .collect();
        all.sort_by(|a, b| b.1.1.total_cmp(&a.1.1).then(a.1.0.cmp(&b.1.0)));
        all.into_iter()
            .take(count)
            .map(|(id, p)| (id.clone(), p.0.clone()))
            .collect()
    }

    fn genre_score(&self, genres: &[String]) -> f32 {
        if genres.is_empty() {
            return 0.0;
        }
        let known = genres.iter().take(5);
        let sum: f32 = known
            .map(|g| self.genres.get(&g.to_lowercase()).copied().unwrap_or(0.0))
            .sum();
        sum / (genres.len().min(5) as f32).sqrt()
    }

    /// How well something fits. `votes` is how many watched titles it is similar to.
    pub fn score(&self, item: &Item, votes: f32) -> f32 {
        let people: f32 = item
            .people
            .iter()
            .filter_map(|p| self.people.get(&p.id))
            .map(|p| p.1)
            .sum::<f32>()
            .clamp(-1.0, 1.0);
        let era = item
            .production_year
            .and_then(|y| self.decades.get(&decade(y)))
            .copied()
            .unwrap_or(0.0);
        votes * 0.8
            + self.genre_score(&item.genres)
            + people * 0.6
            + era * 0.25
            + quality(item.community_rating)
    }

    /// The same for a title from outside, of which less is known.
    pub fn score_title(&self, t: &Title) -> f32 {
        let era = t.year.and_then(|y| self.decades.get(&decade(y))).copied();
        self.genre_score(&t.genres) + era.unwrap_or(0.0) * 0.25 + quality(t.rating)
    }
}

/// A good rating helps a little, no rating doesn't hurt.
fn quality(rating: Option<f32>) -> f32 {
    rating
        .filter(|r| *r > 0.0)
        .map_or(0.0, |r| ((r - 6.5) / 3.5).clamp(-0.6, 0.6))
}

/// Puts the best first without ten of a kind in a row: every genre that was just shown makes the
/// next title with it a little less attractive.
pub fn varied(mut scored: Vec<(f32, Item)>, count: usize) -> Vec<Item> {
    const TIRED: f32 = 0.22;
    let mut shown: HashMap<String, f32> = HashMap::new();
    let mut out = Vec::new();
    while out.len() < count && !scored.is_empty() {
        let worth = |(s, i): &(f32, Item)| {
            let first = i.genres.iter().take(2);
            let tired: f32 = first
                .filter_map(|g| shown.get(&g.to_lowercase()))
                .sum::<f32>();
            s - tired * TIRED
        };
        let best = (0..scored.len())
            .max_by(|a, b| {
                worth(&scored[*a])
                    .total_cmp(&worth(&scored[*b]))
                    // The earlier one on a tie.
                    .then(b.cmp(a))
            })
            .unwrap_or(0);
        let (_, item) = scored.remove(best);
        shown.values_mut().for_each(|v| *v *= 0.75);
        for g in item.genres.iter().take(2) {
            *shown.entry(g.to_lowercase()).or_default() += 1.0;
        }
        out.push(item);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Person, UserData};

    fn item(id: &str, genres: &[&str], year: i32) -> Item {
        Item {
            id: id.into(),
            name: format!("Film {id}"),
            kind: Kind::Movie,
            genres: genres.iter().map(|g| (*g).into()).collect(),
            production_year: Some(year),
            ..Default::default()
        }
    }

    fn ident(name: &str, year: i32, imdb: Option<&str>, tmdb: Option<u64>) -> Ident {
        Ident {
            name: name.into(),
            series: false,
            year: Some(year),
            imdb: imdb.map(Into::into),
            tmdb,
        }
    }

    #[test]
    fn numbers_decide_before_names() {
        let a = ident("Dune", 2021, Some("tt1160419"), Some(438631));
        assert!(a.same(&ident("Dune: Part One", 2021, None, Some(438631))));
        assert!(a.same(&ident("Düne", 1999, Some("tt1160419"), None)));
        // The same name and year, but known to be another film.
        assert!(!a.same(&ident("Dune", 2021, Some("tt0000001"), None)));
        assert!(!a.same(&ident("Dune", 2021, None, Some(1))));
        // Without numbers in common, names have to do.
        assert!(a.same(&ident("DUNE", 2020, None, None)));
        assert!(!a.same(&ident("Dune", 1984, None, None)));
        assert!(!a.same(&ident("Dune 2", 2021, None, None)));
        let show = Ident {
            series: true,
            ..a.clone()
        };
        assert!(!a.same(&show));
        // Nothing but punctuation is no name.
        assert!(!ident("???", 2000, None, None).same(&ident("!!!", 2000, None, None)));
        assert_eq!(
            plain("Spider-Man: Far  from Home"),
            "spider man far from home"
        );
        assert_eq!(plain("Ocean’s Eleven"), plain("Ocean's Eleven"));
    }

    #[test]
    fn a_year_in_the_name_is_a_year() {
        for (name, plain, year) in [
            ("Heat (1995)", "Heat", Some(1995)),
            ("Heat (Uncut)", "Heat (Uncut)", None),
            ("(1995)", "(1995)", None),
            ("1917", "1917", None),
            ("Blade Runner 2049", "Blade Runner 2049", None),
        ] {
            let film = Item {
                name: name.into(),
                kind: Kind::Movie,
                ..Default::default()
            };
            let ident = Ident::of(&film).unwrap();
            assert_eq!((ident.name.as_str(), ident.year), (plain, year));
        }
    }

    #[test]
    fn an_index_finds_by_every_way() {
        let index = Index::new([
            (ident("Dune", 2021, Some("tt1"), Some(1)), "new"),
            (ident("Dune", 1984, None, Some(2)), "old"),
            (ident("Heat", 1995, None, None), "heat"),
        ]);
        assert_eq!(index.get(&ident("x", 0, Some("tt1"), None)), Some(&"new"));
        assert_eq!(index.get(&ident("x", 0, None, Some(2))), Some(&"old"));
        assert_eq!(index.get(&ident("dune", 1984, None, None)), Some(&"old"));
        assert_eq!(index.get(&ident("dune", 1985, None, None)), None);
        assert_eq!(
            index.get(&ident("HEAT", 1995, None, Some(9))),
            Some(&"heat")
        );
        // Another film with that name, by its number.
        assert_eq!(index.get(&ident("Dune", 2021, None, Some(77))), None);
        assert_eq!(index.get(&ident("Alien", 1979, None, None)), None);
    }

    #[test]
    fn what_was_watched_lately_and_liked_counts_more() {
        let mut watched = vec![item("1", &["Drama"], 2020)];
        watched.extend((0..20).map(|n| item(&format!("h{n}"), &["Horror"], 1980)));
        let none = Feedback::default();
        let taste = Taste::new(&watched, &[], &none);
        // Often still beats once, however recent.
        assert_eq!(taste.top_genres(&watched, 2), ["Horror", "Drama"]);
        let favourites = vec![item("f", &["Drama"], 2021); 12];
        let taste = Taste::new(&watched, &favourites, &none);
        assert_eq!(taste.top_genres(&watched, 1), ["Drama"]);
        assert!(
            taste.score(&item("a", &["Drama"], 2022), 0.0)
                > taste.score(&item("b", &["Western"], 1950), 0.0)
        );
    }

    #[test]
    fn opinions_change_the_order() {
        let watched = [item("1", &["Drama"], 2020), item("2", &["Comedy"], 2020)];
        let (drama, comedy) = (item("d", &["Drama"], 2020), item("c", &["Comedy"], 2020));
        let mut said = Feedback::default();
        said.say(
            ident("X", 2000, None, None),
            &["Comedy".into()],
            Opinion::More,
        );
        let taste = Taste::new(&watched, &[], &said);
        assert!(taste.score(&comedy, 0.0) > taste.score(&drama, 0.0));
        // Changing one's mind replaces the old opinion.
        said.say(
            ident("X", 2000, None, None),
            &["Comedy".into()],
            Opinion::Less,
        );
        assert_eq!(said.remarks.len(), 1);
        let taste = Taste::new(&watched, &[], &said);
        assert!(taste.score(&comedy, 0.0) < 0.0 && taste.score(&drama, 0.0) > 0.0);
        // Hiding says nothing about taste, and what is ignored teaches nothing.
        let mut quiet = Feedback::default();
        quiet.say(
            ident("X", 2000, None, None),
            &["Comedy".into()],
            Opinion::Hidden,
        );
        let plain = Taste::new(&watched, &[], &Feedback::default());
        assert_eq!(Taste::new(&watched, &[], &quiet), plain);
        for w in &watched {
            quiet.say(Ident::of(w).unwrap(), &w.genres, Opinion::Ignore);
        }
        assert!(Taste::new(&watched, &[], &quiet).is_empty());
    }

    #[test]
    fn hidden_titles_and_genres_stay_away() {
        let film = item("1", &["Horror", "Drama"], 2020);
        let about = Ident::of(&film).unwrap();
        let mut said = Feedback::default();
        assert!(said.allows_item(&film));
        for (opinion, allowed) in [
            (Opinion::More, true),
            (Opinion::Less, true),
            (Opinion::NotInterested, false),
            (Opinion::Hidden, false),
            (Opinion::Seen, false),
            (Opinion::Ignore, true),
        ] {
            said.say(about.clone(), &film.genres, opinion);
            assert_eq!(said.allows_item(&film), allowed, "{opinion:?}");
        }
        said.forget(&about);
        assert!(said.is_empty());
        said.hidden_genres.insert("horror".into());
        assert!(!said.allows_item(&film));
        let read: Feedback = serde_json::from_str(&serde_json::to_string(&said).unwrap()).unwrap();
        assert_eq!(read, said);
    }

    #[test]
    fn remarks_dont_grow_without_end() {
        let mut said = Feedback::default();
        for n in 0..MOST_REMARKS + 5 {
            said.say(
                ident(&format!("n{n}"), 2000, None, None),
                &[],
                Opinion::Hidden,
            );
        }
        assert_eq!(said.remarks.len(), MOST_REMARKS);
        assert_eq!(said.remarks[0].about.name, "n5");
    }

    #[test]
    fn rows_are_mixed() {
        let mut scored: Vec<(f32, Item)> = (0..6)
            .map(|n| {
                (
                    1.0 - n as f32 * 0.01,
                    item(&format!("h{n}"), &["Horror"], 2000),
                )
            })
            .collect();
        scored.extend((0..3).map(|n| (0.8, item(&format!("c{n}"), &["Comedy"], 2000))));
        let row = varied(scored, 5);
        assert_eq!(row[0].id, "h0");
        assert!(row.iter().filter(|i| i.genres[0] == "Comedy").count() >= 2);
        assert_eq!(row.len(), 5);
    }

    #[test]
    fn favourite_people_were_seen_more_than_once() {
        let with = |id: &str, people: &[(&str, &str)]| Item {
            people: people
                .iter()
                .map(|(id, kind)| Person {
                    id: (*id).into(),
                    name: id.to_uppercase(),
                    kind: (*kind).into(),
                    ..Default::default()
                })
                .collect(),
            user_data: UserData {
                played: true,
                ..Default::default()
            },
            ..item(id, &[], 2000)
        };
        let watched = [
            with("1", &[("a", "Actor"), ("w", "Writer")]),
            with("2", &[("a", "Actor"), ("w", "Writer"), ("b", "Actor")]),
        ];
        let taste = Taste::new(&watched, &[], &Feedback::default());
        let top = taste.top_people(&watched, 5);
        assert_eq!(top, [("a".to_owned(), "A".to_owned())]);
        assert!(
            taste.score(&with("3", &[("a", "Actor")]), 0.0)
                > taste.score(&with("4", &[("z", "Actor")]), 0.0)
        );
    }
}
