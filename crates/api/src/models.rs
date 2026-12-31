//! The parts of Jellyfin's data model the client uses.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::from_ticks;

macro_rules! dto {
    ($($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $field:ident: $ty:ty),* $(,)? })*) => {
        $($(#[$m])* #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "PascalCase", default)]
        pub struct $name { $($(#[$fm])* pub $field: $ty),* })*
    };
}

fn yes() -> bool {
    true
}

/// Whether two ids mean the same: Jellyfin writes them without dashes, others with them.
pub fn same_id(a: &str, b: &str) -> bool {
    fn plain(id: &str) -> impl Iterator<Item = u8> {
        id.bytes()
            .filter(|&c| c != b'-')
            .map(|c| c.to_ascii_lowercase())
    }
    plain(a).eq(plain(b))
}

/// Some databases put HTML into their descriptions. Only tags that belong into a text go, so that
/// "a < b" stays.
fn prose<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(without_tags(&String::deserialize(d)?))
}

fn without_tags(text: &str) -> String {
    const TAGS: [&str; 9] = ["br", "p", "i", "b", "em", "strong", "u", "span", "a"];
    if !text.contains(['<', '&']) {
        return text.to_owned();
    }
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag = rest.find('>').map(|end| (&rest[1..end], end));
        let known = tag.filter(|(t, _)| {
            let name = t.trim_start_matches('/');
            let name = name.split([' ', '/']).next().unwrap_or_default();
            TAGS.iter().any(|k| k.eq_ignore_ascii_case(name))
        });
        let Some((tag, end)) = known else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let name = tag.trim_matches('/').trim().to_ascii_lowercase();
        if name == "br" || name == "p" {
            out.push('\n');
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    for (entity, is) in [
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ] {
        out = out.replace(entity, is);
    }
    // At most one empty line in a row, none at the ends.
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().to_owned()
}

dto! {
    ServerInfo { id: String, server_name: String, version: String }
    User { id: String, name: String, primary_image_tag: Option<String>, has_password: bool, policy: UserPolicy,
        /// Kept as it came, because saving replaces all of it, also parts we don't know.
        configuration: serde_json::Map<String, serde_json::Value> }
    UserPolicy {
        is_administrator: bool, enable_collection_management: bool, enable_subtitle_management: bool,
        enable_live_tv_access: bool, enable_live_tv_management: bool, sync_play_access: String,
        #[serde(default = "yes")] enable_media_playback: bool, enable_audio_playback_transcoding: bool,
        enable_video_playback_transcoding: bool, enable_playback_remuxing: bool, force_remote_source_transcoding: bool,
        remote_client_bitrate_limit: i64, max_active_sessions: i32, enable_content_downloading: bool, enable_content_deletion: bool,
        enable_all_folders: bool, enabled_folders: Vec<String>, enable_remote_control_of_other_users: bool,
        enable_shared_device_control: bool, enable_lyric_management: bool, enable_user_preference_access: bool,
    }
    AuthResult { access_token: String, user: User }
    QuickConnect { authenticated: bool, secret: String, code: String }

    /// `BaselineItemName` is what the recommendation is based on.
    Recommendation { items: Vec<Item>, recommendation_type: String, baseline_item_name: String }
    ItemList { items: Vec<Item>, total_record_count: usize }
    Item {
        id: String, name: String, original_title: String, #[serde(rename = "Type")] kind: Kind,
        #[serde(deserialize_with = "prose")] overview: String, taglines: Vec<String>, genres: Vec<String>, genre_items: Vec<NamedId>,
        studios: Vec<NamedId>, production_year: Option<i32>, premiere_date: String, end_date: String, status: String,
        official_rating: String, community_rating: Option<f32>, critic_rating: Option<f32>,
        run_time_ticks: i64, index_number: Option<i32>, index_number_end: Option<i32>, parent_index_number: Option<i32>,
        series_id: String, series_name: String, season_id: String, season_name: String, parent_id: String,
        collection_type: String, media_type: String, playlist_item_id: String,
        child_count: Option<i32>, recursive_item_count: Option<i32>, special_feature_count: Option<i32>,
        local_trailer_count: Option<i32>, can_delete: bool, can_download: bool, has_lyrics: bool,
        user_data: UserData, image_tags: HashMap<String, String>, backdrop_image_tags: Vec<String>,
        image_blur_hashes: HashMap<String, HashMap<String, String>>, primary_image_aspect_ratio: Option<f32>,
        parent_backdrop_item_id: String, parent_backdrop_image_tags: Vec<String>,
        parent_logo_item_id: String, parent_logo_image_tag: String,
        parent_thumb_item_id: String, parent_thumb_image_tag: String, series_primary_image_tag: String,
        album: String, album_id: String, album_artist: String, album_primary_image_tag: String,
        artists: Vec<String>, artist_items: Vec<NamedId>, album_artists: Vec<NamedId>,
        people: Vec<Person>, media_sources: Vec<MediaSource>, media_streams: Vec<MediaStream>, chapters: Vec<Chapter>,
        trickplay: HashMap<String, HashMap<String, Trickplay>>, remote_trailers: Vec<Link>, external_urls: Vec<Link>,
        provider_ids: HashMap<String, String>,
        channel_id: String, channel_name: String, channel_number: String, channel_primary_image_tag: String,
        start_date: String, episode_title: String, timer_id: String, series_timer_id: String,
        is_live: bool, is_series: bool, is_folder: bool, current_program: Option<Box<Item>>,
        width: Option<i32>, height: Option<i32>, normalization_gain: Option<f32>, date_created: String,
        /// Id of the file somebody picked by hand. Not from the server.
        #[serde(skip)] picked: Option<String>,
    }
    UserData {
        played: bool, is_favorite: bool, playback_position_ticks: i64, played_percentage: Option<f64>,
        unplayed_item_count: Option<i32>, play_count: i32, item_id: String,
        /// Thumb up or down, or neither.
        likes: Option<bool>,
    }
    NamedId { id: String, name: String }
    Link { name: String, url: String }
    Person { id: String, name: String, role: String, #[serde(rename = "Type")] kind: String, primary_image_tag: Option<String> }
    Chapter { start_position_ticks: i64, name: String, image_tag: Option<String> }
    Trickplay { width: u32, height: u32, tile_width: u32, tile_height: u32, thumbnail_count: u32, interval: u32 }
    MediaSource {
        id: String, name: String, container: String, size: Option<i64>, bitrate: Option<i64>, run_time_ticks: i64,
        #[serde(rename = "ETag")] etag: String, supports_direct_play: bool, supports_direct_stream: bool,
        supports_transcoding: bool, transcoding_url: String, live_stream_id: String, is_infinite_stream: bool,
        is_remote: bool, protocol: String, path: String, video_type: String,
        default_audio_stream_index: Option<i32>, default_subtitle_stream_index: Option<i32>, media_streams: Vec<MediaStream>,
    }
    MediaStream {
        index: i32, #[serde(rename = "Type")] kind: String, codec: String, language: String, title: String, display_title: String,
        is_default: bool, is_forced: bool, is_external: bool, is_text_subtitle_stream: bool, is_hearing_impaired: bool,
        delivery_method: String, delivery_url: String,
        width: Option<i32>, height: Option<i32>, bit_rate: Option<i64>, bit_depth: Option<i32>, channels: Option<i32>,
        channel_layout: String, sample_rate: Option<i32>, video_range_type: String, is_interlaced: bool, real_frame_rate: Option<f32>, profile: String,
    }
    PlaybackInfo { media_sources: Vec<MediaSource>, play_session_id: String, error_code: Option<String> }
    SegmentList { items: Vec<Segment> }
    Segment { #[serde(rename = "Type")] kind: String, start_ticks: i64, end_ticks: i64 }
    PlaylistInfo { open_access: bool }
    Lyrics { lyrics: Vec<LyricLine> }
    LyricLine { text: String, start: Option<i64> }

    Timer {
        id: String, name: String, channel_id: String, channel_name: String, program_id: String, series_timer_id: String,
        start_date: String, end_date: String, status: String, overview: String, episode_title: String,
    }
    TimerList { items: Vec<Timer> }
    Filters { genres: Vec<String>, tags: Vec<String>, official_ratings: Vec<String>, years: Vec<i32>, audio_languages: Vec<NameValue> }
    Languages { audio_languages: Vec<NameValue> }
    NameValue { name: String, value: String }

    Session {
        id: String, user_name: String, client: String, device_name: String, device_id: String,
        supports_remote_control: bool, now_playing_item: Option<Box<Item>>, play_state: PlayState,
    }
    PlayState { position_ticks: i64, is_paused: bool, is_muted: bool, volume_level: Option<i32> }
    SyncGroup { group_id: String, group_name: String, state: String, participants: Vec<String> }
    SyncQueue { playlist: Vec<SyncQueueItem>, playing_item_index: i32, start_position_ticks: i64, is_playing: bool, reason: String }
    SyncQueueItem { item_id: String, playlist_item_id: String }
    UtcTime { request_reception_time: String, response_transmission_time: String }
    RemoteSubtitle { id: String, name: String, provider_name: String, format: String, three_letter_iso_language_name: String, download_count: Option<i64>, is_hash_match: bool }
}

/// Item types the UI treats specially; everything else is `Other`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Movie,
    Series,
    Season,
    Episode,
    BoxSet,
    Playlist,
    MusicAlbum,
    MusicArtist,
    Audio,
    AudioBook,
    MusicVideo,
    Video,
    Trailer,
    Photo,
    PhotoAlbum,
    Book,
    Person,
    Genre,
    MusicGenre,
    Studio,
    Folder,
    CollectionFolder,
    UserView,
    #[serde(alias = "LiveTvChannel")]
    TvChannel,
    #[serde(alias = "LiveTvProgram")]
    Program,
    Recording,
    #[default]
    #[serde(other)]
    Other,
}

/// Where an image lives. `path` is relative to the server address.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRef {
    pub item: String,
    pub kind: &'static str,
    pub tag: String,
    pub blurhash: Option<String>,
}

impl ImageRef {
    pub fn path(&self, max_width: u32) -> String {
        let sep = if self.kind.starts_with("Backdrop") {
            "Backdrop/0"
        } else {
            self.kind
        };
        format!(
            "/Items/{}/Images/{sep}?maxWidth={max_width}&quality=90&tag={}",
            self.item, self.tag
        )
    }
}

impl Item {
    fn image(&self, item: &str, kind: &'static str, tag: &str) -> Option<ImageRef> {
        (!item.is_empty() && !tag.is_empty()).then(|| ImageRef {
            item: item.to_owned(),
            kind,
            tag: tag.to_owned(),
            blurhash: self
                .image_blur_hashes
                .get(kind)
                .and_then(|m| m.get(tag))
                .cloned(),
        })
    }

    fn own(&self, kind: &'static str) -> Option<ImageRef> {
        self.image(&self.id, kind, self.image_tags.get(kind)?)
    }

    /// Portrait or square artwork.
    pub fn poster(&self) -> Option<ImageRef> {
        if self.kind == Kind::Episode
            && let Some(i) = self.image(&self.series_id, "Primary", &self.series_primary_image_tag)
        {
            return Some(i);
        }
        self.own("Primary")
            .or_else(|| self.image(&self.album_id, "Primary", &self.album_primary_image_tag))
            .or_else(|| self.image(&self.series_id, "Primary", &self.series_primary_image_tag))
            .or_else(|| self.image(&self.channel_id, "Primary", &self.channel_primary_image_tag))
    }

    /// 16:9 artwork for cards.
    pub fn wide(&self) -> Option<ImageRef> {
        if matches!(
            self.kind,
            Kind::Episode | Kind::Video | Kind::MusicVideo | Kind::Recording | Kind::Program
        ) && let Some(i) = self.own("Primary")
        {
            return Some(i);
        }
        self.own("Thumb")
            .or_else(|| self.backdrop())
            .or_else(|| {
                self.image(
                    &self.parent_thumb_item_id,
                    "Thumb",
                    &self.parent_thumb_image_tag,
                )
            })
            .or_else(|| self.poster())
    }

    pub fn backdrop(&self) -> Option<ImageRef> {
        self.image(
            &self.id,
            "Backdrop",
            self.backdrop_image_tags.first().map_or("", |s| s),
        )
        .or_else(|| {
            self.image(
                &self.parent_backdrop_item_id,
                "Backdrop",
                self.parent_backdrop_image_tags.first().map_or("", |s| s),
            )
        })
    }

    pub fn logo(&self) -> Option<ImageRef> {
        self.own("Logo").or_else(|| {
            self.image(
                &self.parent_logo_item_id,
                "Logo",
                &self.parent_logo_image_tag,
            )
        })
    }

    pub fn is_audio(&self) -> bool {
        matches!(self.kind, Kind::Audio | Kind::AudioBook) || self.media_type == "Audio"
    }

    /// Starts playing directly, as opposed to being a container of playable things.
    pub fn is_playable(&self) -> bool {
        self.is_audio()
            || matches!(
                self.kind,
                Kind::Movie
                    | Kind::Episode
                    | Kind::Video
                    | Kind::MusicVideo
                    | Kind::Trailer
                    | Kind::Recording
                    | Kind::TvChannel
                    | Kind::Program
            )
    }

    pub fn is_live_channel(&self) -> bool {
        self.kind == Kind::TvChannel
    }

    pub fn runtime(&self) -> f64 {
        from_ticks(self.run_time_ticks)
    }

    pub fn resume(&self) -> f64 {
        from_ticks(self.user_data.playback_position_ticks)
    }

    /// Watched fraction for progress bars, `None` when not started.
    pub fn progress(&self) -> Option<f32> {
        let p = match self.user_data.played_percentage {
            Some(p) => p / 100.0,
            None if self.run_time_ticks > 0 => self.resume() / self.runtime(),
            None => 0.0,
        } as f32;
        (p > 0.005 && !self.user_data.played).then_some(p.min(1.0))
    }

    /// `S1 E4`, `S1 E4-5`, or empty.
    pub fn episode_code(&self) -> String {
        if self.kind != Kind::Episode {
            return String::new();
        }
        let mut out = String::new();
        if let Some(s) = self.parent_index_number {
            out += &format!("S{s}");
        }
        if let Some(e) = self.index_number {
            if !out.is_empty() {
                out.push(' ');
            }
            out += &format!("E{e}");
            if let Some(end) = self.index_number_end.filter(|end| *end > e) {
                out += &format!("-{end}");
            }
        }
        out
    }

    pub fn artist_line(&self) -> String {
        if self.artists.is_empty() {
            self.album_artist.clone()
        } else {
            self.artists.join(", ")
        }
    }
}

impl MediaSource {
    pub fn streams<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a MediaStream> + 'a {
        self.media_streams.iter().filter(move |s| s.kind == kind)
    }
}

impl MediaStream {
    /// `4K`, `1080p`, …
    pub fn resolution(&self) -> Option<&'static str> {
        let (w, h) = (self.width?, self.height?);
        Some(match () {
            () if w > 3500 || h > 2000 => "4K",
            () if w > 2400 || h > 1300 => "1440p",
            () if (w > 1800 || h > 1000) && self.is_interlaced => "1080i",
            () if w > 1800 || h > 1000 => "1080p",
            () if w > 1200 || h > 700 => "720p",
            () => "SD",
        })
    }

    pub fn range(&self) -> Option<&'static str> {
        let r = self.video_range_type.as_str();
        match r {
            _ if r.starts_with("DOVI") => Some("Dolby Vision"),
            "HDR10Plus" => Some("HDR10+"),
            "HDR10" => Some("HDR10"),
            "HLG" => Some("HLG"),
            _ => None,
        }
    }

    pub fn channels_label(&self) -> Option<&'static str> {
        Some(match self.channels? {
            1 => "Mono",
            2 => "Stereo",
            6 => "5.1",
            8 => "7.1",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_lose_their_html_and_nothing_else() {
        let item: Item = serde_json::from_str(
            r#"{"Overview":"A caf\u00e9.<br><br>\n<i>Tom &amp; Jerry</i><BR/>x"}"#,
        )
        .unwrap();
        assert_eq!(item.overview, "A café.\n\nTom & Jerry\nx");
        for same in ["1 < 2 and 3 > 2", "<3", "a <unknown> tag", "plain"] {
            assert_eq!(without_tags(same), same);
        }
        assert_eq!(serde_json::from_str::<Item>("{}").unwrap().overview, "");
    }
    use crate::client::decode;

    fn item(json: &str) -> Item {
        decode(json.as_bytes()).unwrap()
    }

    #[test]
    fn parses_episode_and_picks_artwork() {
        let i = item(
            r#"{"Id":"e1","Name":"Pilot","Type":"Episode","IndexNumber":4,"IndexNumberEnd":5,"ParentIndexNumber":1,
            "SeriesId":"s1","SeriesPrimaryImageTag":"sp","ImageTags":{"Primary":"ep"},"ParentBackdropItemId":"s1",
            "ParentBackdropImageTags":["bd"],"ImageBlurHashes":{"Primary":{"ep":"LKO2"}},"RunTimeTicks":6000000000,
            "UserData":{"PlaybackPositionTicks":3000000000,"Played":false,"PlayedPercentage":null}}"#,
        );
        assert_eq!(i.episode_code(), "S1 E4-5");
        assert_eq!(i.poster().unwrap().item, "s1");
        let wide = i.wide().unwrap();
        assert_eq!(
            (wide.item.as_str(), wide.blurhash.as_deref()),
            ("e1", Some("LKO2"))
        );
        assert!(
            i.backdrop()
                .unwrap()
                .path(1280)
                .starts_with("/Items/s1/Images/Backdrop/0?maxWidth=1280")
        );
        assert_eq!(i.progress(), Some(0.5));
    }

    #[test]
    fn tolerates_unknown_types_and_missing_fields() {
        let i = item(
            r#"{"Id":"x","Type":"SomethingNew","UserData":{"Played":true,"PlayedPercentage":100}}"#,
        );
        assert_eq!(i.kind, Kind::Other);
        assert_eq!(i.progress(), None);
        assert!(i.poster().is_none() && i.backdrop().is_none());
        assert_eq!(item(r#"{"Type":"LiveTvChannel"}"#).kind, Kind::TvChannel);
    }

    #[test]
    fn labels_video_streams() {
        let s = |w, h, r: &str| MediaStream {
            width: Some(w),
            height: Some(h),
            video_range_type: r.into(),
            ..Default::default()
        };
        assert_eq!(s(3840, 1600, "DOVIWithHDR10").resolution(), Some("4K"));
        assert_eq!(s(3840, 1600, "DOVIWithHDR10").range(), Some("Dolby Vision"));
        assert_eq!(s(1920, 800, "SDR").resolution(), Some("1080p"));
        let tv = MediaStream {
            is_interlaced: true,
            ..s(1920, 1080, "SDR")
        };
        assert_eq!(tv.resolution(), Some("1080i"));
        assert_eq!(s(1920, 800, "SDR").range(), None);
    }
}
