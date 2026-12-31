//! Turns "play this" into a concrete queue.

use gstream_api::models::{Item, Kind};
use gstream_api::{Client, Error, ItemQuery, SortBy};

#[derive(Clone, Debug, Default)]
pub struct Queue {
    pub items: Vec<Item>,
    pub index: usize,
    /// Resume position in seconds.
    pub start: f64,
}

pub async fn queue(client: Client, item: Item, from_start: bool) -> Result<Queue, Error> {
    let of = |parent: &str, kinds, sort| ItemQuery {
        parent: parent.to_owned(),
        kinds,
        sort,
        limit: 1000,
        ..Default::default()
    };
    let single = |item: Item| Queue {
        items: vec![item],
        index: 0,
        start: 0.0,
    };
    let mut q = match item.kind {
        Kind::Episode if !item.series_id.is_empty() => {
            let episodes = client.episodes(&item.series_id, None).await?;
            match episodes.iter().position(|e| e.id == item.id) {
                Some(index) => {
                    let mut items = episodes;
                    // A version that was picked on its page.
                    items[index].picked = item.picked;
                    Queue {
                        items,
                        index,
                        start: 0.0,
                    }
                }
                None => single(item),
            }
        }
        Kind::Series => {
            let (episodes, next) = (
                client.episodes(&item.id, None).await?,
                client.next_up(Some(&item.id), 1).await?,
            );
            let next = next
                .first()
                .filter(|_| !from_start)
                .and_then(|n| episodes.iter().position(|e| e.id == n.id));
            Queue {
                index: next.unwrap_or_else(|| first_regular(&episodes)),
                items: episodes,
                start: 0.0,
            }
        }
        Kind::Season => {
            let items = client.episodes(&item.series_id, Some(&item.id)).await?;
            Queue {
                index: first_unplayed(&items, from_start),
                items,
                start: 0.0,
            }
        }
        Kind::Program if !item.channel_id.is_empty() => {
            single(client.item(&item.channel_id).await?)
        }
        _ if item.is_playable() => single(item),
        Kind::MusicArtist => {
            let q = ItemQuery {
                artist: item.id.clone(),
                kinds: "Audio",
                sort: SortBy::Name,
                limit: 1000,
                ..Default::default()
            };
            Queue {
                items: client.items(&q).await?.items,
                ..Default::default()
            }
        }
        Kind::Playlist => Queue {
            items: client.playlist_items(&item.id).await?,
            ..Default::default()
        },
        Kind::MusicAlbum => Queue {
            items: client
                .items(&of(&item.id, "Audio", SortBy::Track))
                .await?
                .items,
            ..Default::default()
        },
        Kind::MusicGenre => {
            let q = ItemQuery {
                genre: item.name.clone(),
                kinds: "Audio",
                limit: 500,
                ..Default::default()
            };
            Queue {
                items: client.items(&q).await?.items,
                ..Default::default()
            }
        }
        _ => {
            let kinds = "Movie,Episode,Video,MusicVideo,Audio";
            let items = client
                .items(&of(&item.id, kinds, SortBy::ReleaseDate))
                .await?
                .items;
            Queue {
                index: first_unplayed(&items, from_start),
                items,
                start: 0.0,
            }
        }
    };
    q.items.retain(Item::is_playable);
    q.index = q.index.min(q.items.len().saturating_sub(1));
    let Some(current) = q.items.get(q.index) else {
        return Err(Error::Playback("There is nothing to play here.".into()));
    };
    if !from_start && (!current.is_audio() || current.kind == Kind::AudioBook) {
        q.start = a_little_back(current.resume());
    }
    Ok(q)
}

/// Going on where something was left starts a few seconds earlier, so that nobody has to look for
/// where they were.
fn a_little_back(resume: f64) -> f64 {
    const BACK: f64 = 5.0;
    (resume - BACK).max(0.0)
}

fn first_unplayed(items: &[Item], from_start: bool) -> usize {
    if from_start {
        0
    } else {
        items.iter().position(|i| !i.user_data.played).unwrap_or(0)
    }
}

/// Skips specials, which Jellyfin sorts to season 0.
fn first_regular(items: &[Item]) -> usize {
    items
        .iter()
        .position(|i| i.parent_index_number != Some(0))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_on_starts_a_little_earlier() {
        assert_eq!(a_little_back(600.0), 595.0);
        assert_eq!(a_little_back(3.0), 0.0);
    }
}
