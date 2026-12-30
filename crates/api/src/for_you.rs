//! Rows made from what somebody watched and kept, for the home page.
//!
//! With the Gelato plugin the server's "similar" answers also name titles it doesn't hold yet, so
//! these rows lead beyond the library.

use std::collections::{HashMap, HashSet};

use crate::client::Client;
use crate::error::Result;
use crate::library::{ItemQuery, SortBy};
use crate::models::{Item, Kind};

/// How many watched titles the picks are based on.
const SEEDS: usize = 3;
/// A row with less than this is not worth a heading.
const FEW: usize = 4;
const ROW: usize = 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForYou {
    /// Mixed from everything similar to what was watched.
    pub picks: Vec<Item>,
    /// Name of a watched series and what is similar to it. Films have the server's own rows.
    pub because: Vec<(String, Vec<Item>)>,
    /// The genres watched most, with something unwatched of each.
    pub genres: Vec<(String, Vec<Item>)>,
    /// Favourites.
    pub mine: Vec<Item>,
    /// Watched films, the latest first.
    pub again: Vec<Item>,
    /// The best rated films nobody has watched.
    pub best: Vec<Item>,
}

fn query(kinds: &'static str, sort: SortBy, limit: usize) -> ItemQuery {
    ItemQuery {
        kinds,
        sort,
        descending: sort != SortBy::Random,
        limit,
        fields: "Genres,PrimaryImageAspectRatio,ProviderIds",
        count: false,
        ..Default::default()
    }
}

/// The genres that come up most, the more recently watched counting a little more.
fn favourite_genres(watched: &[Item], count: usize) -> Vec<String> {
    let mut score: HashMap<&str, usize> = HashMap::new();
    for (age, item) in watched.iter().enumerate() {
        for genre in item.genres.iter().take(3) {
            *score.entry(genre).or_default() += 100 + watched.len() - age;
        }
    }
    let mut best: Vec<_> = score.into_iter().collect();
    best.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    best.into_iter()
        .take(count)
        .map(|(g, _)| g.to_owned())
        .collect()
}

/// Takes turns between the lists, every title once, without what was watched already.
fn mix(lists: &[&[Item]], known: &HashSet<String>, limit: usize) -> Vec<Item> {
    let mut seen = known.clone();
    let longest = lists.iter().map(|l| l.len()).max().unwrap_or(0);
    (0..longest)
        .flat_map(|i| lists.iter().filter_map(move |l| l.get(i)))
        .filter(|i| !i.user_data.played && seen.insert(i.id.clone()))
        .take(limit)
        .cloned()
        .collect()
}

impl Client {
    async fn list_of(&self, q: ItemQuery) -> Result<Vec<Item>> {
        Ok(self.items(&q).await?.items)
    }

    /// The series somebody watched last, newest first.
    async fn watched_series(&self) -> Result<Vec<Item>> {
        let mut episodes = query("Episode", SortBy::DatePlayed, 40);
        episodes.played = Some(true);
        let mut ids: Vec<String> = Vec::new();
        for e in self.list_of(episodes).await? {
            if !e.series_id.is_empty() && !ids.contains(&e.series_id) {
                ids.push(e.series_id);
            }
        }
        ids.truncate(SEEDS);
        let mut series = self.items_by_id(&ids).await?;
        series.retain(|s| s.kind == Kind::Series);
        Ok(series)
    }

    pub async fn for_you(&self) -> Result<ForYou> {
        let mut played = query("Movie", SortBy::DatePlayed, ROW);
        played.played = Some(true);
        let mut favourites = query("Movie,Series", SortBy::DateAdded, ROW);
        favourites.favorite = true;
        let mut best = query("Movie", SortBy::Rating, ROW);
        best.played = Some(false);
        best.min_rating = Some(7);
        let (again, series, mine, best) = tokio::join!(
            self.list_of(played),
            self.watched_series(),
            self.list_of(favourites),
            self.list_of(best),
        );
        // One failed list leaves the others.
        let again = again.unwrap_or_default();
        let series = series.unwrap_or_default();
        let mine = mine.unwrap_or_default();
        let best = best.unwrap_or_default();

        let mut seeds: Vec<&Item> = series.iter().take(SEEDS).collect();
        seeds.extend(again.iter().take(SEEDS));
        if seeds.is_empty() {
            seeds.extend(mine.iter().take(SEEDS));
        }
        let mut tasks = tokio::task::JoinSet::new();
        for (n, seed) in seeds.iter().enumerate() {
            let (client, id) = (self.clone(), seed.id.clone());
            tasks.spawn(async move { (n, client.similar(&id).await.unwrap_or_default()) });
        }
        let mut similar = vec![Vec::new(); seeds.len()];
        while let Some(done) = tasks.join_next().await {
            if let Ok((n, items)) = done {
                similar[n] = items;
            }
        }

        let known: HashSet<String> = seeds.iter().map(|s| s.id.clone()).collect();
        let lists: Vec<&[Item]> = similar.iter().map(Vec::as_slice).collect();
        let picks = mix(&lists, &known, ROW);
        let because = series
            .iter()
            .take(2)
            .zip(&similar)
            .filter(|(_, s)| s.len() >= FEW)
            .map(|(seed, s)| (seed.name.clone(), s.clone()))
            .collect();

        let watched: Vec<Item> = series.iter().chain(&again).chain(&mine).cloned().collect();
        let mut genres = Vec::new();
        for genre in favourite_genres(&watched, 2) {
            let mut q = query("Movie,Series", SortBy::Random, ROW);
            q.played = Some(false);
            q.genre.clone_from(&genre);
            match self.list_of(q).await {
                Ok(items) if items.len() >= FEW => genres.push((genre, items)),
                _ => {}
            }
        }
        Ok(ForYou {
            picks: if picks.len() >= FEW {
                picks
            } else {
                Vec::new()
            },
            because,
            genres,
            mine,
            again,
            best: if best.len() >= FEW { best } else { Vec::new() },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, genres: &[&str], played: bool) -> Item {
        Item {
            id: id.into(),
            genres: genres.iter().map(|g| (*g).into()).collect(),
            user_data: crate::models::UserData {
                played,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn takes_turns_without_repeating_or_showing_what_was_seen() {
        let a = [item("1", &[], false), item("2", &[], false)];
        let b = [
            item("2", &[], false),
            item("seen", &[], true),
            item("3", &[], false),
        ];
        let known = HashSet::from(["1".to_owned()]);
        let ids: Vec<String> = mix(&[&a, &b], &known, 9)
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(ids, ["2", "3"]);
    }

    #[test]
    fn ranks_genres_by_how_often_and_how_recently() {
        let watched = [
            item("a", &["Drama"], true),
            item("b", &["Horror", "Comedy"], true),
            item("c", &["Comedy"], true),
        ];
        assert_eq!(favourite_genres(&watched, 2), ["Comedy", "Drama"]);
    }
}
