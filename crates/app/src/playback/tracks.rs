//! Tracks of sound and subtitles: Jellyfin's numbers, the engine's numbers, and the second subtitle.

use gstream_api::models::MediaStream;
use gstream_api::{Client, PlayMethod};
use gstream_player::{Track, TrackKind};

use super::{Notice, Playback};
use crate::config::Config;
use crate::i18n::tr;

impl Playback {
    pub fn set_audio(&mut self, client: &Client, cfg: &Config, index: i32) {
        let Some(c) = &mut self.current else { return };
        c.audio = Some(index);
        if c.stream.method == PlayMethod::DirectPlay {
            self.apply_tracks(client);
        } else {
            self.reopen(client, cfg, None);
        }
    }

    pub fn set_subtitle(&mut self, client: &Client, cfg: &Config, index: Option<i32>) {
        let Some(c) = &mut self.current else { return };
        let burned = |i: Option<i32>| {
            c.stream
                .source
                .media_streams
                .iter()
                .any(|s| Some(s.index) == i && s.delivery_method == "Encode")
        };
        let reopen = c.stream.method != PlayMethod::DirectPlay && (burned(index) || burned(c.sub));
        c.sub = index;
        if reopen {
            self.reopen(client, cfg, None);
        } else {
            self.apply_tracks(client);
        }
    }

    /// It couldn't be loaded. Everything else, the main subtitle included, stays as it is.
    pub(super) fn drop_second_subtitle(&mut self) {
        log::warn!("the second subtitle couldn't be loaded");
        if let Some(c) = &mut self.current {
            c.second_sub = None;
        }
        // Or the next episode would try the same language again.
        self.second_language = None;
        self.notices.push(Notice::Error(
            tr("The second subtitle couldn't be loaded and is off.").into(),
        ));
    }

    pub fn set_second_subtitle(&mut self, client: &Client, index: Option<i32>) {
        let (Some(c), Some(p)) = (&mut self.current, &self.player) else {
            return;
        };
        c.second_sub = index;
        self.second_language = None;
        let streams = &c.stream.source.media_streams;
        let Some(sub) = streams
            .iter()
            .find(|s| s.kind == "Subtitle" && Some(s.index) == index)
        else {
            p.select_second(None);
            return;
        };
        if !c.item.series_id.is_empty() && !sub.language.is_empty() {
            self.second_language = Some((c.item.series_id.clone(), sub.language.clone()));
        }
        let direct = c.stream.method == PlayMethod::DirectPlay && !sub.is_external;
        match engine_track(streams, &p.state().tracks, "Subtitle", sub.index).filter(|_| direct) {
            Some(track) => p.select_second(Some(track)),
            // Next to the file, or left out of a converted stream.
            None => {
                let url = client.subtitle_url(&c.item.id, &c.stream.source.id, sub);
                p.add_second_subtitle(&crate::tor::media(&self.rt, client, &url).0);
            }
        }
    }

    pub(super) fn apply_tracks(&mut self, client: &Client) {
        self.pick_tracks(client, true);
    }

    /// `loaded_before` is false right after opening, when the engine has the audio track already.
    pub(super) fn pick_tracks(&mut self, client: &Client, loaded_before: bool) {
        let (Some(c), Some(p)) = (&self.current, &self.player) else {
            return;
        };
        let streams = &c.stream.source.media_streams;
        let tracks = p.state().tracks;
        let direct = c.stream.method == PlayMethod::DirectPlay;
        if direct
            && !c.stream.live
            && let Some(id) = c
                .audio
                .filter(|a| loaded_before || Some(*a) != c.opened_with)
                .and_then(|a| engine_track(streams, &tracks, "Audio", a))
        {
            p.select(TrackKind::Audio, Some(id));
        }
        if c.is_audio() {
            return;
        }
        let Some(sub) = c.sub.and_then(|i| {
            streams
                .iter()
                .find(|s| s.kind == "Subtitle" && s.index == i)
        }) else {
            p.select(TrackKind::Sub, None);
            return;
        };
        if direct && !sub.is_external {
            p.select(
                TrackKind::Sub,
                engine_track(streams, &tracks, "Subtitle", sub.index),
            );
        } else if sub.delivery_method != "Encode" {
            let url = client.subtitle_url(&c.item.id, &c.stream.source.id, sub);
            p.add_subtitle(&crate::tor::media(&self.rt, client, &url).0);
        }
    }
}

/// Position of a stream among those of its kind inside the file.
pub(super) fn nth_embedded(streams: &[MediaStream], kind: &str, index: i32) -> Option<usize> {
    let mut embedded: Vec<i32> = streams
        .iter()
        .filter(|s| s.kind == kind && !s.is_external)
        .map(|s| s.index)
        .collect();
    embedded.sort_unstable();
    embedded.iter().position(|i| *i == index)
}

/// Jellyfin numbers all streams of a file, including external subtitles; mpv numbers each kind
/// on its own. Both keep the file's order, so the n-th embedded stream of a kind is the same.
fn engine_track(streams: &[MediaStream], tracks: &[Track], kind: &str, index: i32) -> Option<i64> {
    let nth = nth_embedded(streams, kind, index)?;
    let kind = if kind == "Audio" {
        TrackKind::Audio
    } else {
        TrackKind::Sub
    };
    tracks
        .iter()
        .filter(|t| t.kind == kind && !t.external)
        .nth(nth)
        .map(|t| t.id)
}

/// What a subtitle is, for menus: its language, and what sets it apart from others of the same.
pub fn subtitle_name(s: &MediaStream) -> String {
    let language = crate::ui::settings::language_name(&s.language);
    let mut out = match (language, s.title.trim()) {
        (Some(l), "") => l.to_owned(),
        (Some(l), title) if title.to_lowercase().contains(&l.to_lowercase()) => title.to_owned(),
        (Some(l), title) => format!("{l} · {title}"),
        // Codes nobody has a name for are still better than nothing.
        (None, "") if !matches!(s.language.as_str(), "" | "und") => s.language.to_uppercase(),
        (None, "") => tr("Unknown language").to_owned(),
        (None, title) => title.to_owned(),
    };
    let marks = [
        (s.is_forced, tr("forced")),
        (s.is_hearing_impaired, tr("for the hard of hearing")),
        (s.is_external, tr("own file")),
        (!s.is_text_subtitle_stream, tr("pictures")),
    ];
    for (_, mark) in marks.into_iter().filter(|(on, _)| *on) {
        out += &format!(" · {mark}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(index: i32, kind: &str, external: bool) -> MediaStream {
        MediaStream {
            index,
            kind: kind.into(),
            is_external: external,
            ..Default::default()
        }
    }
    fn track(id: i64, kind: TrackKind, external: bool) -> Track {
        Track {
            id,
            kind,
            external,
            selected: false,
        }
    }

    #[test]
    fn maps_stream_indices_past_external_subtitles() {
        // Jellyfin lists external subtitles first, which shifts all other indices.
        let streams = [
            stream(0, "Subtitle", true),
            stream(1, "Video", false),
            stream(2, "Audio", false),
            stream(3, "Audio", false),
            stream(4, "Subtitle", false),
        ];
        let tracks = [
            track(1, TrackKind::Video, false),
            track(1, TrackKind::Audio, false),
            track(2, TrackKind::Audio, false),
            track(1, TrackKind::Sub, false),
            track(2, TrackKind::Sub, true),
        ];
        assert_eq!(engine_track(&streams, &tracks, "Audio", 3), Some(2));
        assert_eq!(engine_track(&streams, &tracks, "Subtitle", 4), Some(1));
        assert_eq!(engine_track(&streams, &tracks, "Subtitle", 0), None);
        assert_eq!(engine_track(&streams, &[], "Audio", 2), None);
    }

    #[test]
    fn subtitles_say_what_they_are() {
        let sub = |language: &str, title: &str| MediaStream {
            language: language.into(),
            title: title.into(),
            is_text_subtitle_stream: true,
            ..stream(1, "Subtitle", false)
        };
        assert_eq!(subtitle_name(&sub("ger", "")), "German");
        assert_eq!(subtitle_name(&sub("deu", "")), "German");
        assert_eq!(subtitle_name(&sub("eng", "English SDH")), "English SDH");
        assert_eq!(subtitle_name(&sub("eng", "Signs")), "English · Signs");
        assert_eq!(subtitle_name(&sub("tlh", "")), "TLH");
        assert_eq!(subtitle_name(&sub("und", "")), "Unknown language");
        let pgs = MediaStream {
            is_text_subtitle_stream: false,
            is_forced: true,
            ..sub("fre", "")
        };
        assert_eq!(subtitle_name(&pgs), "French · forced · pictures");
    }
}
