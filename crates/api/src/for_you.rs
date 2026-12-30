//! Rows made from what somebody watched and kept, for the home page. `taste` decides what fits.
//!
//! With the Gelato plugin the server's "similar" answers also name titles it doesn't hold yet, so
//! these rows lead beyond the library.

use std::collections::{HashMap, HashSet};

use crate::client::Client;
use crate::error::Result;
use crate::library::{ItemQuery, SortBy};
use crate::models::{Item, Kind};
use crate::taste::{Feedback, Taste, provider, varied};

/// How many watched titles are asked for something similar.
const SEEDS: usize = 5;
/// How far back the taste goes.
const HISTORY: usize = 40;
/// A row with less than this is not worth a heading.
const FEW: usize = 4;
const ROW: usize = 20;
/// Candidates per question.
const POOL: usize = 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForYou {
    /// The best of everything similar to what was watched and of the genres that are liked.
    pub picks: Vec<Item>,
    /// Name of a watched title and what is similar to it.
    pub because: Vec<(String, Vec<Item>)>,
    /// Name of somebody seen often, and what else they are in.
    pub people: Vec<(String, Vec<Item>)>,
    /// The genres liked most, with something unwatched of each.
    pub genres: Vec<(String, Vec<Item>)>,
    /// Favourites.
    pub mine: Vec<Item>,
    /// Watched films, the latest first.
    pub again: Vec<Item>,
    /// The best rated nobody has watched.
    pub best: Vec<Item>,
    /// Good ones that have waited in the library the longest.
    pub gems: Vec<Item>,
    /// The latest additions.
    pub added: Vec<Item>,
    /// The latest of what Gelato streams.
    pub streamed: Vec<Item>,
}

const FIELDS: &str = "Genres,People,PrimaryImageAspectRatio,ProviderIds";

fn query(kinds: &'static str, sort: SortBy, limit: usize) -> ItemQuery {
    ItemQuery {
        kinds,
        sort,
        descending: sort != SortBy::Random,
        limit,
        fields: FIELDS,
        count: false,
        ..Default::default()
    }
}

fn unseen(sort: SortBy, limit: usize) -> ItemQuery {
    ItemQuery {
        played: Some(false),
        ..query("Movie,Series", sort, limit)
    }
}

/// Whether Gelato brought it, so that streams are looked for when it is played.
pub fn is_streamed(item: &Item) -> bool {
    matches!(item.kind, Kind::Movie | Kind::Series | Kind::Episode)
        && (provider(item, "Stremio").is_some() || provider(item, "Gelato").is_some())
}

/// Hands every title out once, so that rows don't repeat each other.
struct Dealer<'a> {
    taste: &'a Taste,
    said: &'a Feedback,
    given: HashSet<String>,
}

impl Dealer<'_> {
    /// The most fitting of `items`, or nothing if that isn't enough for a row. `votes` says how
    /// many other reasons there are for a title.
    fn row(&mut self, items: Vec<Item>, votes: &HashMap<String, f32>) -> Vec<Item> {
        let mut own = HashSet::new();
        let scored: Vec<(f32, Item)> = items
            .into_iter()
            .filter(|i| !i.user_data.played && self.said.allows_item(i))
            .filter(|i| !self.given.contains(&i.id) && own.insert(i.id.clone()))
            .map(|i| {
                let votes = votes.get(&i.id).copied().unwrap_or(0.0);
                (self.taste.score(&i, votes), i)
            })
            .collect();
        let row = varied(scored, ROW);
        if row.len() < FEW {
            return Vec::new();
        }
        self.given.extend(row.iter().map(|i| i.id.clone()));
        row
    }
}

/// What several lists agree on counts more, and so does the front of a list.
fn votes(lists: &[Vec<Item>]) -> HashMap<String, f32> {
    let mut out: HashMap<String, f32> = HashMap::new();
    for list in lists {
        for (n, item) in list.iter().enumerate() {
            let place = 1.0 - 0.6 * n as f32 / list.len() as f32;
            *out.entry(item.id.clone()).or_default() += place;
        }
    }
    out
}

fn enough(items: Vec<Item>) -> Vec<Item> {
    if items.len() >= FEW {
        items
    } else {
        Vec::new()
    }
}

impl Client {
    async fn list_of(&self, q: ItemQuery) -> Result<Vec<Item>> {
        Ok(self.items(&q).await?.items)
    }

    /// The series somebody watched last, newest first.
    async fn watched_series(&self) -> Result<Vec<Item>> {
        let mut episodes = query("Episode", SortBy::DatePlayed, 60);
        episodes.played = Some(true);
        episodes.fields = "";
        let mut ids: Vec<String> = Vec::new();
        for e in self.list_of(episodes).await? {
            if !e.series_id.is_empty() && !ids.contains(&e.series_id) {
                ids.push(e.series_id);
            }
        }
        ids.truncate(HISTORY / 4);
        let mut series = self.items_with(&ids, FIELDS).await?;
        series.retain(|s| s.kind == Kind::Series);
        Ok(series)
    }

    /// The latest films and series, without what Gelato streams.
    pub async fn newest(&self, count: usize) -> Result<Vec<Item>> {
        let mut q = query("Movie,Series", SortBy::DateAdded, count);
        q.fields = "ProviderIds";
        let mut items = self.list_of(q).await?;
        items.retain(|i| !is_streamed(i));
        Ok(items)
    }

    /// A few titles to go on with, played lately, and favourites, in this order.
    pub async fn lately(&self) -> Result<[Vec<Item>; 3]> {
        let mut played = query("Movie,Episode,MusicAlbum", SortBy::DatePlayed, 8);
        (played.played, played.fields) = (Some(true), "");
        let mut favourites = query("Movie,Series,MusicAlbum,Playlist", SortBy::DateAdded, 6);
        (favourites.favorite, favourites.fields) = (true, "");
        let (resume, played, favourites) = tokio::join!(
            self.resume(6),
            self.list_of(played),
            self.list_of(favourites)
        );
        Ok([
            resume?,
            played.unwrap_or_default(),
            favourites.unwrap_or_default(),
        ])
    }

    /// All films and series with little more than their numbers in databases, to recognize them
    /// elsewhere.
    pub async fn titles(&self) -> Result<Vec<Item>> {
        const MOST: usize = 30_000;
        const PAGE: usize = 2_000;
        let mut out = Vec::new();
        while out.len() < MOST {
            let mut q = query("Movie,Series", SortBy::Name, PAGE);
            (q.descending, q.start, q.fields) = (false, out.len(), "ProviderIds");
            let page = self.list_of(q).await?;
            let last = page.len() < PAGE;
            out.extend(page);
            if last {
                break;
            }
        }
        Ok(out)
    }

    /// `said` is what the user told GStream. `None` leaves out everything that is worked out from
    /// what they watch.
    pub async fn for_you(&self, said: Option<Feedback>) -> Result<ForYou> {
        let mut favourites = query("Movie,Series", SortBy::DateAdded, HISTORY);
        favourites.favorite = true;
        let mut best = unseen(SortBy::Rating, POOL);
        best.min_rating = Some(7);
        let mut played = query("Movie", SortBy::DatePlayed, HISTORY);
        played.played = Some(true);
        // Nobody is compared with these, so their cast isn't needed.
        let mut latest = query("Movie,Series", SortBy::DateAdded, 100);
        latest.fields = "Genres,PrimaryImageAspectRatio,ProviderIds";
        let (mine, best, added, again) = tokio::join!(
            self.list_of(favourites),
            self.list_of(best),
            self.list_of(latest),
            self.list_of(played),
        );
        // One failed list leaves the others.
        let mine = mine.unwrap_or_default();
        let best = best.unwrap_or_default();
        let added = added.unwrap_or_default();
        let again = again.unwrap_or_default();
        let streamed: Vec<Item> = added.iter().filter(|i| is_streamed(i)).cloned().collect();
        let mut added: Vec<Item> = added.into_iter().filter(|i| !is_streamed(i)).collect();
        let personal = said.is_some();
        let said = said.unwrap_or_default();
        let cut = |mut items: Vec<Item>| {
            items.retain(|i| said.allows_item(i));
            items.truncate(ROW);
            items
        };
        added.retain(|i| !i.user_data.played);
        let mut out = ForYou {
            added: enough(cut(added)),
            streamed: cut(streamed),
            ..Default::default()
        };
        if !personal {
            out.best = enough(cut(best));
            out.mine = mine;
            return Ok(out);
        }

        let series = self.watched_series().await.unwrap_or_default();
        // Films and series take turns, as both lists have their latest first.
        let watched: Vec<Item> = (0..again.len().max(series.len()))
            .flat_map(|n| [again.get(n), series.get(n)])
            .flatten()
            .cloned()
            .collect();
        let taste = Taste::new(&watched, &mine, &said);
        let reason = |i: &&Item| {
            let about = crate::taste::Ident::of(i).and_then(|id| said.about(&id));
            use crate::taste::Opinion::{Ignore, Less, NotInterested};
            !matches!(about, Some(Ignore | Less | NotInterested)) && said.allows_genres(i)
        };
        let mut seeds: Vec<Item> = watched.iter().filter(reason).take(SEEDS).cloned().collect();
        if seeds.is_empty() {
            seeds = mine.iter().filter(reason).take(SEEDS).cloned().collect();
        }
        let all: Vec<Item> = watched.iter().chain(&mine).cloned().collect();
        let liked = taste.top_genres(&all, 3);
        let known = taste.top_people(&all, 2);

        let similar = self.each(&seeds, |c, seed| async move {
            c.similar(&seed.id).await.unwrap_or_default()
        });
        let of_genres = self.each(&liked, |c, genre| async move {
            let mut q = unseen(SortBy::Random, POOL);
            q.genre = genre;
            c.list_of(q).await.unwrap_or_default()
        });
        let of_people = self.each(&known, |c, (id, _)| async move {
            let mut q = unseen(SortBy::Rating, POOL);
            q.person = id;
            c.list_of(q).await.unwrap_or_default()
        });
        let mut waiting = unseen(SortBy::DateAdded, POOL);
        waiting.min_rating = Some(7);
        waiting.descending = false;
        let (similar, of_genres, of_people, waiting) =
            tokio::join!(similar, of_genres, of_people, self.list_of(waiting));

        let votes = votes(&similar);
        let none = HashMap::new();
        let mut deal = Dealer {
            taste: &taste,
            said: &said,
            given: seeds.iter().map(|s| s.id.clone()).collect(),
        };
        let pool = similar.iter().chain(&of_genres).flatten().cloned();
        out.picks = if seeds.is_empty() && liked.is_empty() {
            Vec::new()
        } else {
            deal.row(pool.collect(), &votes)
        };
        for (seed, items) in seeds.iter().zip(similar).take(3) {
            let row = deal.row(items, &votes);
            if !row.is_empty() && out.because.len() < 2 {
                out.because.push((seed.name.clone(), row));
            }
        }
        for ((_, name), items) in known.into_iter().zip(of_people) {
            let row = deal.row(items, &none);
            if !row.is_empty() {
                out.people.push((name, row));
            }
        }
        for (genre, items) in liked.into_iter().zip(of_genres).take(2) {
            let row = deal.row(items, &none);
            if !row.is_empty() {
                out.genres.push((genre, row));
            }
        }
        out.gems = deal.row(waiting.unwrap_or_default(), &none);
        out.best = deal.row(best, &none);
        out.mine = mine;
        out.again = cut(again);
        Ok(out)
    }

    /// Asks the same about several things at once and keeps their order.
    async fn each<T, F>(&self, things: &[T], ask: impl Fn(Client, T) -> F) -> Vec<Vec<Item>>
    where
        T: Clone,
        F: Future<Output = Vec<Item>> + Send + 'static,
    {
        let mut tasks = tokio::task::JoinSet::new();
        for (n, thing) in things.iter().enumerate() {
            let answer = ask(self.clone(), thing.clone());
            tasks.spawn(async move { (n, answer.await) });
        }
        let mut out = vec![Vec::new(); things.len()];
        while let Some(done) = tasks.join_next().await {
            if let Ok((n, items)) = done {
                out[n] = items;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taste::{Ident, Opinion};

    fn item(id: &str, genres: &[&str], played: bool) -> Item {
        Item {
            id: id.into(),
            name: id.into(),
            kind: Kind::Movie,
            genres: genres.iter().map(|g| (*g).into()).collect(),
            user_data: crate::models::UserData {
                played,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn ids(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.id.as_str()).collect()
    }

    #[test]
    fn rows_dont_repeat_and_leave_out_what_was_seen_or_refused() {
        let mut said = Feedback::default();
        let refused = item("no", &[], false);
        said.say(Ident::of(&refused).unwrap(), &[], Opinion::NotInterested);
        let taste = Taste::default();
        let mut deal = Dealer {
            taste: &taste,
            said: &said,
            given: HashSet::from(["seed".to_owned()]),
        };
        let mut pool: Vec<Item> = ["a", "b", "c", "d", "a", "seed"]
            .map(|n| item(n, &[], false))
            .into();
        pool.extend([refused, item("seen", &[], true)]);
        let first = deal.row(pool.clone(), &HashMap::new());
        assert_eq!(ids(&first), ["a", "b", "c", "d"]);
        // Nothing is left for a second one, and three titles are no row.
        assert!(deal.row(pool, &HashMap::new()).is_empty());
        let three = ["x", "y", "z"].map(|n| item(n, &[], false));
        assert!(deal.row(three.to_vec(), &HashMap::new()).is_empty());
    }

    #[test]
    fn what_more_lists_agree_on_comes_first() {
        let list = |names: &[&str]| names.iter().map(|n| item(n, &[], false)).collect();
        let lists: [Vec<Item>; 2] = [list(&["a", "b", "c", "d"]), list(&["d", "x"])];
        let votes = votes(&lists);
        let (taste, said) = (Taste::default(), Feedback::default());
        let mut deal = Dealer {
            taste: &taste,
            said: &said,
            given: HashSet::new(),
        };
        let row = deal.row(lists.concat(), &votes);
        assert_eq!(ids(&row)[0], "d");
        assert_eq!(row.len(), 5);
    }

    #[tokio::test]
    async fn what_is_hidden_isnt_offered_to_watch_again() {
        let (base, _seen) = crate::client::tests::serve(
            "200 OK",
            r#"{"Items":[{"Id":"1","Name":"One","Type":"Movie","UserData":{"Played":true}},
                {"Id":"2","Name":"Two","Type":"Movie","UserData":{"Played":true}}]}"#,
        )
        .await;
        let device = crate::DeviceInfo {
            name: "t".into(),
            id: "t".into(),
            version: "0",
        };
        let client = Client::new(&base, device).unwrap().with_session("t", "u");
        let again = async |said: &Feedback| {
            let rows = client.for_you(Some(said.clone())).await.unwrap();
            ids(&rows.again).join(" ")
        };
        let one = Ident {
            name: "One".into(),
            ..Default::default()
        };
        let mut said = Feedback::default();
        for (opinion, left) in [
            (Opinion::Hidden, "2"),
            (Opinion::NotInterested, "2"),
            (Opinion::Seen, "2"),
            (Opinion::More, "1 2"),
            (Opinion::Less, "1 2"),
            (Opinion::Ignore, "1 2"),
        ] {
            said.say(one.clone(), &[], opinion);
            assert_eq!(again(&said).await, left, "{opinion:?}");
        }
        // Taken back, it is there again.
        said.say(one.clone(), &[], Opinion::Hidden);
        said.forget(&one);
        assert_eq!(again(&said).await, "1 2");
    }

    #[tokio::test]
    async fn without_personal_picks_nothing_about_habits_is_asked() {
        let (base, mut seen) = crate::client::tests::serve("200 OK", r#"{"Items":[]}"#).await;
        let device = crate::DeviceInfo {
            name: "t".into(),
            id: "t".into(),
            version: "0",
        };
        let client = Client::new(&base, device).unwrap().with_session("t", "u");
        let out = client.for_you(None).await.unwrap();
        assert!(out.picks.is_empty() && out.because.is_empty());
        let mut asked = Vec::new();
        while let Ok(line) = seen.try_recv() {
            asked.push(line);
        }
        assert!(
            asked
                .iter()
                .all(|l| !l.contains("/Similar") && !l.contains("Episode"))
        );
    }
}
