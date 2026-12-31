//! Browsing, user data, playlists and collections.

use reqwest::Method;
use serde_json::{Value, json};

use crate::client::{Client, Query};
use crate::error::{Error, Result};
use crate::models::*;

const LIST_FIELDS: &str = "PrimaryImageAspectRatio,ChildCount,ProviderIds";
const DETAIL_KINDS: &str = "Primary,Backdrop,Thumb,Logo";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SortBy {
    #[default]
    Name,
    DateAdded,
    ReleaseDate,
    Rating,
    CriticRating,
    Runtime,
    DatePlayed,
    PlayCount,
    Random,
    /// Track order within an album.
    Track,
    Album,
    Artist,
    /// Last new episode.
    Updated,
    ParentalRating,
}

impl SortBy {
    pub const MENU: [(Self, &'static str); 13] = [
        (Self::Name, "Name"),
        (Self::DateAdded, "Date added"),
        (Self::ReleaseDate, "Release date"),
        (Self::Rating, "Community rating"),
        (Self::CriticRating, "Critics rating"),
        (Self::Runtime, "Runtime"),
        (Self::DatePlayed, "Date played"),
        (Self::PlayCount, "Play count"),
        (Self::ParentalRating, "Parental rating"),
        (Self::Updated, "New episodes"),
        (Self::Album, "Album"),
        (Self::Artist, "Artist"),
        (Self::Random, "Random"),
    ];

    /// Whether this order means anything for a kind of item.
    pub fn fits(self, kinds: &str) -> bool {
        let music = matches!(kinds, "Audio" | "MusicAlbum");
        match self {
            Self::Updated => kinds == "Series",
            Self::Artist => music,
            Self::Album => kinds == "Audio",
            Self::CriticRating | Self::ParentalRating => {
                matches!(kinds, "Movie" | "Series" | "Movie,Series" | "BoxSet")
            }
            Self::Rating => !matches!(kinds, "Audio" | "Photo" | "Playlist"),
            Self::Runtime => !matches!(kinds, "Photo" | "Book" | "Playlist" | ""),
            Self::DatePlayed | Self::PlayCount => !matches!(kinds, "Photo" | ""),
            _ => true,
        }
    }

    fn api(self) -> &'static str {
        match self {
            Self::Name => "SortName",
            Self::DateAdded => "DateCreated,SortName",
            Self::ReleaseDate => "PremiereDate,ProductionYear,SortName",
            Self::Rating => "CommunityRating,SortName",
            Self::CriticRating => "CriticRating,SortName",
            Self::Runtime => "Runtime,SortName",
            Self::DatePlayed => "DatePlayed,SortName",
            Self::PlayCount => "PlayCount,SortName",
            Self::Random => "Random",
            Self::Album => "Album,ParentIndexNumber,IndexNumber,SortName",
            Self::Artist => "AlbumArtist,Album,ParentIndexNumber,IndexNumber,SortName",
            Self::Updated => "DateLastContentAdded,SortName",
            Self::ParentalRating => "OfficialRating,SortName",
            Self::Track => "ParentIndexNumber,IndexNumber,SortName",
        }
    }
}

/// What can be edited about a collection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollectionInfo {
    pub name: String,
    pub overview: String,
    pub order: CollectionOrder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollectionOrder {
    #[default]
    Release,
    Name,
    /// In the order the titles were added.
    Added,
}

/// Parameters of a library query. Empty values are not sent.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemQuery {
    pub parent: String,
    /// Comma-separated `BaseItemKind`s.
    pub kinds: &'static str,
    pub recursive: bool,
    pub search: String,
    pub sort: SortBy,
    pub descending: bool,
    pub start: usize,
    pub limit: usize,
    pub genre: String,
    pub year: Option<i32>,
    /// Its first year, for ten of them.
    pub decade: Option<i32>,
    pub rating: String,
    pub letter: Option<char>,
    pub favorite: bool,
    pub played: Option<bool>,
    /// Started but not finished.
    pub started: bool,
    pub tag: String,
    /// `Continuing` or `Ended`.
    pub status: &'static str,
    pub min_rating: Option<u8>,
    pub hd: bool,
    pub uhd: bool,
    pub subtitles: bool,
    /// Three-letter language of the sound.
    pub language: String,
    pub person: String,
    pub studio: String,
    pub artist: String,
    pub fields: &'static str,
    /// Counting all matches is extra work for the server.
    pub count: bool,
}

impl Default for ItemQuery {
    fn default() -> Self {
        Self {
            parent: String::new(),
            kinds: "",
            recursive: true,
            search: String::new(),
            sort: SortBy::Name,
            descending: false,
            start: 0,
            limit: 100,
            genre: String::new(),
            year: None,
            decade: None,
            rating: String::new(),
            letter: None,
            favorite: false,
            played: None,
            started: false,
            tag: String::new(),
            status: "",
            min_rating: None,
            hd: false,
            uhd: false,
            subtitles: false,
            language: String::new(),
            person: String::new(),
            studio: String::new(),
            artist: String::new(),
            fields: LIST_FIELDS,
            count: true,
        }
    }
}

impl ItemQuery {
    fn build(&self, mut q: Query<'static>) -> Query<'static> {
        let mut text = |k, v: &str| {
            if !v.is_empty() {
                q.push((k, v.to_owned()));
            }
        };
        text("parentId", &self.parent);
        text("includeItemTypes", self.kinds);
        text("searchTerm", &self.search);
        text("genres", &self.genre);
        text("officialRatings", &self.rating);
        text("tags", &self.tag);
        text("seriesStatus", self.status);
        text("audioLanguages", &self.language);
        text("personIds", &self.person);
        text("studioIds", &self.studio);
        text("artistIds", &self.artist);
        text("fields", self.fields);
        match self.letter {
            Some('#') => text("nameLessThan", "A"),
            Some(c) => text("nameStartsWith", &c.to_string()),
            None => {}
        }
        if let Some(y) = self.year {
            q.push(("years", y.to_string()));
        }
        if let Some(d) = self.decade {
            let years: Vec<String> = (d..d + 10).map(|y| y.to_string()).collect();
            q.push(("years", years.join(",")));
        }
        if !self.count {
            q.push(("enableTotalRecordCount", "false".into()));
        }
        if let Some(r) = self.min_rating {
            q.push(("minCommunityRating", r.to_string()));
        }
        for (key, on) in [
            ("isHd", self.hd),
            ("is4K", self.uhd),
            ("hasSubtitles", self.subtitles),
        ] {
            if on {
                q.push((key, "true".into()));
            }
        }
        if self.started {
            q.push(("filters", "IsResumable".into()));
        }
        if self.favorite {
            q.push(("isFavorite", "true".into()));
        }
        if let Some(p) = self.played {
            q.push(("isPlayed", p.to_string()));
        }
        q.extend([
            ("recursive", self.recursive.to_string()),
            ("sortBy", self.sort.api().into()),
            (
                "sortOrder",
                if self.descending {
                    "Descending"
                } else {
                    "Ascending"
                }
                .into(),
            ),
            ("startIndex", self.start.to_string()),
            ("limit", self.limit.to_string()),
            ("imageTypeLimit", "1".into()),
            ("enableImageTypes", DETAIL_KINDS.into()),
        ]);
        q
    }
}

impl Client {
    fn list_query(&self, limit: usize) -> Query<'static> {
        let mut q = self.user_query();
        q.extend([
            ("limit", limit.to_string()),
            ("fields", LIST_FIELDS.into()),
            ("imageTypeLimit", "1".into()),
            ("enableImageTypes", DETAIL_KINDS.into()),
        ]);
        q
    }

    pub async fn views(&self) -> Result<Vec<Item>> {
        Ok(self
            .get::<ItemList>("/UserViews", &self.user_query())
            .await?
            .items)
    }

    pub async fn items(&self, query: &ItemQuery) -> Result<ItemList> {
        self.get("/Items", &query.build(self.user_query())).await
    }

    pub async fn item(&self, id: &str) -> Result<Item> {
        self.get(&format!("/Items/{id}"), &self.user_query()).await
    }

    /// Everything an item is in, up to its library.
    pub async fn ancestors(&self, id: &str) -> Result<Vec<Item>> {
        self.get(&format!("/Items/{id}/Ancestors"), &self.user_query())
            .await
    }

    /// Where on the internet the server would get a cover from. These are addresses of databases
    /// such as TMDB, not of the server. Nothing is downloaded.
    pub async fn public_covers(&self, id: &str) -> Result<Vec<String>> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Images {
            #[serde(default)]
            images: Vec<Image>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Image {
            #[serde(default)]
            url: Option<String>,
        }
        let q = [("type", "Primary".into()), ("limit", "3".into())];
        let found: Images = self.get(&format!("/Items/{id}/RemoteImages"), &q).await?;
        Ok(found.images.into_iter().filter_map(|i| i.url).collect())
    }

    /// In the given order; ids that no longer exist are skipped.
    pub async fn items_by_id(&self, ids: &[String]) -> Result<Vec<Item>> {
        self.items_with(ids, LIST_FIELDS).await
    }

    pub async fn items_with(&self, ids: &[String], fields: &'static str) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(60) {
            let mut q = self.user_query();
            q.extend([("ids", chunk.join(",")), ("fields", fields.into())]);
            let items = self.get::<ItemList>("/Items", &q).await?.items;
            out.extend(
                chunk
                    .iter()
                    .filter_map(|id| items.iter().find(|i| i.id == *id).cloned()),
            );
        }
        Ok(out)
    }

    pub async fn resume(&self, limit: usize) -> Result<Vec<Item>> {
        let mut q = self.list_query(limit);
        q.push(("mediaTypes", "Video".into()));
        Ok(self.get::<ItemList>("/UserItems/Resume", &q).await?.items)
    }

    /// Books, comics and audiobooks that were started.
    pub async fn resume_reading(&self, limit: usize) -> Result<Vec<Item>> {
        let mut q = self.list_query(limit);
        q.push(("mediaTypes", "Audio,Book".into()));
        Ok(self.get::<ItemList>("/UserItems/Resume", &q).await?.items)
    }

    pub async fn next_up(&self, series: Option<&str>, limit: usize) -> Result<Vec<Item>> {
        let mut q = self.list_query(limit);
        // On the home screen, resumable episodes already show in "Continue watching".
        q.push(("enableResumable", series.is_some().to_string()));
        if let Some(s) = series {
            q.push(("seriesId", s.to_owned()));
        }
        Ok(self.get::<ItemList>("/Shows/NextUp", &q).await?.items)
    }

    pub async fn upcoming(&self) -> Result<Vec<Item>> {
        Ok(self
            .get::<ItemList>("/Shows/Upcoming", &self.list_query(30))
            .await?
            .items)
    }

    pub async fn latest(&self, parent: &str, limit: usize) -> Result<Vec<Item>> {
        let mut q = self.list_query(limit);
        q.push(("parentId", parent.to_owned()));
        self.get("/Items/Latest", &q).await
    }

    /// Random unwatched titles with artwork, for the home screen's hero.
    pub async fn spotlight(&self) -> Result<Vec<Item>> {
        let mut q = ItemQuery {
            kinds: "Movie,Series",
            sort: SortBy::Random,
            limit: 6,
            fields: "Overview,Genres,PrimaryImageAspectRatio",
            ..Default::default()
        }
        .build(self.user_query());
        q.push(("imageTypes", "Backdrop".into()));
        Ok(self.get::<ItemList>("/Items", &q).await?.items)
    }

    /// Movies picked by the server because of what was watched and liked.
    pub async fn recommendations(&self) -> Result<Vec<Recommendation>> {
        let mut q = self.user_query();
        q.extend([
            ("categoryLimit", "4".into()),
            ("itemLimit", "16".into()),
            ("fields", LIST_FIELDS.into()),
        ]);
        self.get("/Movies/Recommendations", &q).await
    }

    pub async fn seasons(&self, series: &str) -> Result<Vec<Item>> {
        Ok(self
            .get::<ItemList>(&format!("/Shows/{series}/Seasons"), &self.list_query(500))
            .await?
            .items)
    }

    /// All episodes of a season, or of the whole series.
    pub async fn episodes(&self, series: &str, season: Option<&str>) -> Result<Vec<Item>> {
        let mut q = self.user_query();
        q.push(("fields", "Overview,PrimaryImageAspectRatio".into()));
        if let Some(s) = season {
            q.push(("seasonId", s.to_owned()));
        }
        Ok(self
            .get::<ItemList>(&format!("/Shows/{series}/Episodes"), &q)
            .await?
            .items)
    }

    pub async fn similar(&self, id: &str) -> Result<Vec<Item>> {
        Ok(self
            .get::<ItemList>(&format!("/Items/{id}/Similar"), &self.list_query(18))
            .await?
            .items)
    }

    pub async fn special_features(&self, id: &str) -> Result<Vec<Item>> {
        self.get(&format!("/Items/{id}/SpecialFeatures"), &self.user_query())
            .await
    }

    pub async fn local_trailers(&self, id: &str) -> Result<Vec<Item>> {
        self.get(&format!("/Items/{id}/LocalTrailers"), &self.user_query())
            .await
    }

    pub async fn album_artists(&self, query: &ItemQuery) -> Result<ItemList> {
        self.get(
            "/Artists/AlbumArtists",
            &ItemQuery {
                kinds: "",
                ..query.clone()
            }
            .build(self.user_query()),
        )
        .await
    }

    async fn named(
        &self,
        path: &str,
        search: &str,
        parent: &str,
        limit: usize,
    ) -> Result<Vec<Item>> {
        let mut q = self.list_query(limit);
        for (k, v) in [("searchTerm", search), ("parentId", parent)] {
            if !v.is_empty() {
                q.push((k, v.to_owned()));
            }
        }
        Ok(self.get::<ItemList>(path, &q).await?.items)
    }

    pub async fn search_people(&self, term: &str) -> Result<Vec<Item>> {
        self.named("/Persons", term, "", 20).await
    }

    pub async fn search_artists(&self, term: &str) -> Result<Vec<Item>> {
        self.named("/Artists", term, "", 20).await
    }

    pub async fn genres(&self, parent: &str) -> Result<Vec<Item>> {
        self.named("/Genres", "", parent, 200).await
    }

    pub async fn instant_mix(&self, id: &str) -> Result<Vec<Item>> {
        Ok(self
            .get::<ItemList>(&format!("/Items/{id}/InstantMix"), &self.list_query(100))
            .await?
            .items)
    }

    pub async fn lyrics(&self, id: &str) -> Result<Lyrics> {
        self.get(&format!("/Audio/{id}/Lyrics"), &[]).await
    }

    pub async fn filters(&self, parent: &str, kinds: &str) -> Result<Filters> {
        let mut q = self.user_query();
        q.extend([
            ("parentId", parent.to_owned()),
            ("includeItemTypes", kinds.to_owned()),
        ]);
        let mut filters: Filters = self.get("/Items/Filters", &q).await?;
        // Newer servers also know the languages, in a query of their own that has other names for
        // the rest. Without it there is just no language to pick.
        if matches!(kinds, "Movie" | "Series" | "Episode")
            && let Ok(more) = self.get::<Languages>("/Items/Filters2", &q).await
        {
            filters.audio_languages = more.audio_languages;
        }
        Ok(filters)
    }

    // --- User data ---

    pub async fn set_favorite(&self, id: &str, on: bool) -> Result<()> {
        let method = if on { Method::POST } else { Method::DELETE };
        self.send(
            method,
            &format!("/UserFavoriteItems/{id}"),
            &self.user_query(),
            None,
        )
        .await
    }

    pub async fn set_played(&self, id: &str, on: bool) -> Result<()> {
        let method = if on { Method::POST } else { Method::DELETE };
        self.send(
            method,
            &format!("/UserPlayedItems/{id}"),
            &self.user_query(),
            None,
        )
        .await
    }

    /// The thumb on a title: up, down, or none.
    pub async fn set_likes(&self, id: &str, likes: Option<bool>) -> Result<()> {
        let mut query = self.user_query();
        let method = match likes {
            Some(up) => {
                query.push(("likes", up.to_string()));
                Method::POST
            }
            None => Method::DELETE,
        };
        self.send(method, &format!("/UserItems/{id}/Rating"), &query, None)
            .await
    }

    // --- Playlists and collections ---

    pub async fn playlist_items(&self, id: &str) -> Result<Vec<Item>> {
        let mut q = self.user_query();
        q.push(("fields", LIST_FIELDS.into()));
        Ok(self
            .get::<ItemList>(&format!("/Playlists/{id}/Items"), &q)
            .await?
            .items)
    }

    pub async fn create_playlist(&self, name: &str, ids: &[String]) -> Result<()> {
        let body = json!({ "Name": name, "Ids": ids, "UserId": self.user_id(), "IsPublic": false });
        self.send(Method::POST, "/Playlists", &[], Some(body)).await
    }

    pub async fn add_to_playlist(&self, playlist: &str, ids: &[String]) -> Result<()> {
        let mut q = self.user_query();
        q.push(("ids", ids.join(",")));
        self.send(
            Method::POST,
            &format!("/Playlists/{playlist}/Items"),
            &q,
            None,
        )
        .await
    }

    /// `entry` is the item's `playlist_item_id`.
    pub async fn remove_from_playlist(&self, playlist: &str, entry: &str) -> Result<()> {
        self.send(
            Method::DELETE,
            &format!("/Playlists/{playlist}/Items"),
            &[("entryIds", entry.to_owned())],
            None,
        )
        .await
    }

    /// Whether everybody on the server sees the playlist.
    pub async fn playlist_public(&self, id: &str) -> Result<bool> {
        let info: PlaylistInfo = self.get(&format!("/Playlists/{id}"), &[]).await?;
        Ok(info.open_access)
    }

    pub async fn update_playlist(&self, id: &str, name: &str, public: bool) -> Result<()> {
        let body = json!({ "Name": name, "IsPublic": public });
        self.send(Method::POST, &format!("/Playlists/{id}"), &[], Some(body))
            .await
    }

    /// Only for playlists and collections. Deleting anything else would delete media files.
    pub async fn delete_list(&self, item: &Item) -> Result<()> {
        if !matches!(item.kind, Kind::Playlist | Kind::BoxSet) {
            return Err(Error::Forbidden);
        }
        self.send(Method::DELETE, &format!("/Items/{}", item.id), &[], None)
            .await
    }

    pub async fn move_in_playlist(&self, playlist: &str, entry: &str, index: usize) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/Playlists/{playlist}/Items/{entry}/Move/{index}"),
            &[],
            None,
        )
        .await
    }

    pub async fn create_collection(&self, name: &str, ids: &[String]) -> Result<()> {
        self.send(
            Method::POST,
            "/Collections",
            &[("name", name.to_owned()), ("ids", ids.join(","))],
            None,
        )
        .await
    }

    pub async fn add_to_collection(&self, id: &str, ids: &[String]) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/Collections/{id}/Items"),
            &[("ids", ids.join(","))],
            None,
        )
        .await
    }

    pub async fn remove_from_collection(&self, id: &str, item: &str) -> Result<()> {
        self.send(
            Method::DELETE,
            &format!("/Collections/{id}/Items"),
            &[("ids", item.to_owned())],
            None,
        )
        .await
    }

    /// Titles in the order the collection asks for.
    pub async fn collection_items(&self, id: &str) -> Result<Vec<Item>> {
        let mut q = self.user_query();
        q.extend([("parentId", id.to_owned()), ("fields", LIST_FIELDS.into())]);
        Ok(self.get::<ItemList>("/Items", &q).await?.items)
    }

    pub async fn collection(&self, id: &str) -> Result<CollectionInfo> {
        let all: Value = self
            .get(&format!("/Items/{id}"), &self.user_query())
            .await?;
        let text = |key: &str| all[key].as_str().unwrap_or_default().to_owned();
        Ok(CollectionInfo {
            name: text("Name"),
            overview: text("Overview"),
            order: match all["DisplayOrder"].as_str() {
                Some("SortName") => CollectionOrder::Name,
                Some("Default") => CollectionOrder::Added,
                _ => CollectionOrder::Release,
            },
        })
    }

    /// Only administrators may do this.
    pub async fn update_collection(&self, id: &str, info: &CollectionInfo) -> Result<()> {
        let path = format!("/Items/{id}");
        // The server replaces everything, so what we don't know has to go back as it came.
        let mut all: Value = self.get(&path, &self.user_query()).await?;
        if all["Type"] != "BoxSet" || info.name.trim().is_empty() {
            return Err(Error::Forbidden);
        }
        all["Name"] = info.name.trim().into();
        all["Overview"] = info.overview.trim().into();
        all["DisplayOrder"] = match info.order {
            CollectionOrder::Release => "PremiereDate",
            CollectionOrder::Name => "SortName",
            CollectionOrder::Added => "Default",
        }
        .into();
        self.send(Method::POST, &path, &[], Some(all)).await
    }

    pub async fn set_item_picture(&self, id: &str, bytes: &[u8], kind: &str) -> Result<()> {
        self.upload(&format!("/Items/{id}/Images/Primary"), &[], bytes, kind)
            .await
    }

    pub async fn remove_item_picture(&self, id: &str) -> Result<()> {
        self.send(
            Method::DELETE,
            &format!("/Items/{id}/Images/Primary"),
            &[],
            None,
        )
        .await
    }

    // --- Subtitles ---

    pub async fn search_subtitles(&self, id: &str, language: &str) -> Result<Vec<RemoteSubtitle>> {
        self.get(
            &format!("/Items/{id}/RemoteSearch/Subtitles/{language}"),
            &[],
        )
        .await
    }

    pub async fn download_subtitle(&self, id: &str, subtitle: &str) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/Items/{id}/RemoteSearch/Subtitles/{subtitle}"),
            &[],
            None,
        )
        .await
    }

    pub(crate) async fn post(&self, path: &str, body: Value) -> Result<()> {
        self.send(Method::POST, path, &[], Some(body)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_skips_empty_values() {
        let q = ItemQuery {
            letter: Some('#'),
            genre: "Sci-Fi & Fantasy".into(),
            ..Default::default()
        }
        .build(vec![]);
        let get = |k| q.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("genres"), Some("Sci-Fi & Fantasy"));
        assert_eq!(get("nameLessThan"), Some("A"));
        assert_eq!(get("parentId"), None);
        assert_eq!(get("isPlayed"), None);
    }

    #[tokio::test]
    async fn keeps_requested_order() {
        let (base, _rx) = crate::client::tests::serve(
            "200 OK",
            r#"{"Items":[{"Id":"b"},{"Id":"a"}],"TotalRecordCount":2}"#,
        )
        .await;
        let c = Client::new(&base, crate::client::tests::device()).unwrap();
        let got = c
            .items_by_id(&["a".into(), "gone".into(), "b".into()])
            .await
            .unwrap();
        assert_eq!(
            got.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
    }
}
