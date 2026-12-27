//! Negotiating streams and reporting playback.

use reqwest::Method;
use serde_json::{Value, json};

use crate::client::Client;
use crate::error::{Error, Result};
use crate::models::*;
use crate::to_ticks;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMethod {
    #[default]
    DirectPlay,
    /// Remuxed or audio-only transcoded; the video is untouched.
    DirectStream,
    Transcode,
}

impl PlayMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::DirectPlay => "Direct play",
            Self::DirectStream => "Direct stream",
            Self::Transcode => "Transcoding",
        }
    }

    fn api(self) -> &'static str {
        match self {
            Self::DirectPlay => "DirectPlay",
            Self::DirectStream => "DirectStream",
            Self::Transcode => "Transcode",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlaybackRequest {
    pub item: String,
    pub audio: bool,
    pub source: Option<String>,
    pub start: f64,
    /// Bits per second; `None` means original quality.
    pub max_bitrate: Option<i64>,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub force_transcode: bool,
    pub allow_hevc: bool,
}

/// A negotiated, playable stream.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    /// May contain credentials when transcoding. Never log.
    pub url: String,
    pub method: PlayMethod,
    pub source: MediaSource,
    pub session: String,
    /// The transcode already contains exactly one audio track and maybe burned-in subtitles.
    pub live: bool,
}

/// mpv plays practically everything, so the profile allows direct play of any format. The
/// transcoding profiles only matter when the user or the server limits the bitrate.
pub fn device_profile(max_bitrate: Option<i64>, allow_hevc: bool) -> Value {
    let bitrate = max_bitrate.unwrap_or(1_000_000_000);
    let codecs = if allow_hevc { "hevc,h264" } else { "h264" };
    let mut subs = Vec::new();
    for f in [
        "ass", "ssa", "subrip", "srt", "vtt", "webvtt", "mov_text", "sub", "smi", "ttml",
    ] {
        subs.push(json!({ "Format": f, "Method": "Embed" }));
        subs.push(json!({ "Format": f, "Method": "External" }));
    }
    for f in [
        "pgssub",
        "pgs",
        "dvdsub",
        "dvbsub",
        "dvb_subtitle",
        "vobsub",
        "xsub",
    ] {
        subs.push(json!({ "Format": f, "Method": "Embed" }));
    }
    json!({
        "Name": "GStream",
        "MaxStreamingBitrate": bitrate,
        "MaxStaticBitrate": bitrate,
        "MusicStreamingTranscodingBitrate": max_bitrate.map_or(320_000, |b| b.min(320_000)),
        "DirectPlayProfiles": [{ "Type": "Video" }, { "Type": "Audio" }],
        "TranscodingProfiles": [
            {
                "Type": "Video", "Container": "mp4", "Protocol": "hls", "Context": "Streaming",
                "VideoCodec": codecs, "AudioCodec": "aac,ac3,eac3,opus,flac", "MaxAudioChannels": "8",
                "MinSegments": 1, "BreakOnNonKeyFrames": false
            },
            {
                "Type": "Video", "Container": "ts", "Protocol": "hls", "Context": "Streaming",
                "VideoCodec": "h264", "AudioCodec": "aac,ac3", "MaxAudioChannels": "6",
                "MinSegments": 1, "BreakOnNonKeyFrames": false
            },
            { "Type": "Audio", "Container": "mp3", "AudioCodec": "mp3", "Protocol": "http", "Context": "Streaming" }
        ],
        "ContainerProfiles": [],
        "CodecProfiles": [],
        "SubtitleProfiles": subs,
    })
}

/// State sent with start, progress and stop reports.
#[derive(Clone, Debug, Default)]
pub struct PlaybackReport {
    pub item: String,
    pub source: String,
    pub session: String,
    pub live_stream: String,
    pub method: PlayMethod,
    pub position: f64,
    pub paused: bool,
    pub muted: bool,
    pub volume: i32,
    pub audio_stream: Option<i32>,
    pub subtitle_stream: Option<i32>,
    pub can_seek: bool,
    pub playlist_item: Option<String>,
}

impl PlaybackReport {
    fn body(&self) -> Value {
        let live = (!self.live_stream.is_empty()).then_some(&self.live_stream);
        json!({
            "ItemId": self.item, "MediaSourceId": self.source, "PlaySessionId": self.session, "LiveStreamId": live,
            "PlayMethod": self.method.api(), "PositionTicks": to_ticks(self.position), "IsPaused": self.paused,
            "IsMuted": self.muted, "VolumeLevel": self.volume.clamp(0, 100), "CanSeek": self.can_seek,
            "AudioStreamIndex": self.audio_stream, "SubtitleStreamIndex": self.subtitle_stream,
            "PlaylistItemId": self.playlist_item,
        })
    }
}

impl Client {
    pub async fn open_stream(&self, r: &PlaybackRequest) -> Result<Stream> {
        let body = json!({
            "UserId": self.user_id(),
            "MaxStreamingBitrate": r.max_bitrate.unwrap_or(1_000_000_000),
            "StartTimeTicks": to_ticks(r.start),
            "MediaSourceId": r.source,
            "AudioStreamIndex": r.audio_stream,
            "SubtitleStreamIndex": r.subtitle_stream,
            "EnableDirectPlay": !r.force_transcode,
            "EnableDirectStream": !r.force_transcode,
            "EnableTranscoding": true,
            "AllowVideoStreamCopy": !r.force_transcode,
            "AllowAudioStreamCopy": true,
            "AutoOpenLiveStream": true,
            "DeviceProfile": device_profile(r.max_bitrate, r.allow_hevc),
        });
        let req = self
            .request(Method::POST, &format!("/Items/{}/PlaybackInfo", r.item))
            .json(&body);
        let info: PlaybackInfo = self.json(req).await?;
        self.pick_stream(r, info)
    }

    fn pick_stream(&self, r: &PlaybackRequest, info: PlaybackInfo) -> Result<Stream> {
        if let Some(code) = info.error_code {
            return Err(Error::Playback(match code.as_str() {
                "NotAllowed" => "Your account isn't allowed to play this.".into(),
                "NoCompatibleStream" => "The server can't provide a compatible stream.".into(),
                "RateLimitExceeded" => "Too many active streams. Try again later.".into(),
                _ => "The server refused to play this.".into(),
            }));
        }
        let mut sources = info.media_sources;
        let index = r
            .source
            .as_ref()
            .and_then(|id| sources.iter().position(|s| s.id == *id))
            .unwrap_or(0);
        if index >= sources.len() {
            return Err(Error::Playback("There is nothing to play here.".into()));
        }
        let source = sources.swap_remove(index);
        let session = info.play_session_id;
        let live = source.is_infinite_stream;
        if source.supports_direct_play && !r.force_transcode {
            let kind = if r.audio { "Audio" } else { "Videos" };
            // Always through the server, also for remote sources: it owns the upstream access.
            let mut url = format!(
                "{}/{kind}/{}/stream?static=true&mediaSourceId={}&playSessionId={session}&deviceId={}",
                self.base(),
                r.item,
                source.id,
                self.device_id()
            );
            if !source.etag.is_empty() {
                url += &format!("&tag={}", source.etag);
            }
            if !source.live_stream_id.is_empty() {
                url += &format!("&liveStreamId={}", source.live_stream_id);
            }
            return Ok(Stream {
                url,
                method: PlayMethod::DirectPlay,
                source,
                session,
                live,
            });
        }
        if source.transcoding_url.is_empty() {
            return Err(Error::Playback(
                "The server can't provide a compatible stream.".into(),
            ));
        }
        let url = format!("{}{}", self.base(), source.transcoding_url);
        let copies_video = source.supports_direct_stream && !r.force_transcode;
        let method = if copies_video {
            PlayMethod::DirectStream
        } else {
            PlayMethod::Transcode
        };
        Ok(Stream {
            url,
            method,
            source,
            session,
            live,
        })
    }

    /// URL of a subtitle that isn't part of the video file.
    pub fn subtitle_url(&self, item: &str, source: &str, s: &MediaStream) -> String {
        if !s.delivery_url.is_empty() {
            return if s.delivery_url.starts_with("http") {
                s.delivery_url.clone()
            } else {
                format!("{}{}", self.base(), s.delivery_url)
            };
        }
        let ext = match s.codec.as_str() {
            "ass" | "ssa" => "ass",
            "vtt" | "webvtt" => "vtt",
            _ => "srt",
        };
        format!(
            "{}/Videos/{item}/{source}/Subtitles/{}/0/Stream.{ext}",
            self.base(),
            s.index
        )
    }

    pub async fn segments(&self, item: &str) -> Result<Vec<Segment>> {
        Ok(self
            .get::<SegmentList>(&format!("/MediaSegments/{item}"), &[])
            .await?
            .items)
    }

    pub async fn report_start(&self, r: &PlaybackReport) -> Result<()> {
        self.post("/Sessions/Playing", r.body()).await
    }

    pub async fn report_progress(&self, r: &PlaybackReport) -> Result<()> {
        self.post("/Sessions/Playing/Progress", r.body()).await
    }

    pub async fn report_stop(&self, r: &PlaybackReport) -> Result<()> {
        let res = self.post("/Sessions/Playing/Stopped", r.body()).await;
        if !r.live_stream.is_empty() {
            self.send(
                Method::POST,
                "/LiveStreams/Close",
                &[("liveStreamId", r.live_stream.clone())],
                None,
            )
            .await?;
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::{device, serve};

    async fn open(body: &'static str, r: PlaybackRequest) -> Result<Stream> {
        let (base, _rx) = serve("200 OK", body).await;
        Client::new(&base, device())
            .unwrap()
            .with_session("tok", "u")
            .open_stream(&r)
            .await
    }

    #[tokio::test]
    async fn direct_play_goes_through_the_server_without_token() {
        // A .strm source: remote protocol and an external path that must not be used.
        let body = r#"{"PlaySessionId":"ps","MediaSources":[{"Id":"m1","ETag":"et","Protocol":"Http","IsRemote":true,
            "Path":"https://elsewhere.example/x.mkv","SupportsDirectPlay":true}]}"#;
        let s = open(
            body,
            PlaybackRequest {
                item: "i1".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(s.method, PlayMethod::DirectPlay);
        assert!(
            s.url
                .contains("/Videos/i1/stream?static=true&mediaSourceId=m1&playSessionId=ps")
        );
        assert!(!s.url.contains("tok") && !s.url.contains("elsewhere"));
    }

    #[tokio::test]
    async fn falls_back_to_transcoding() {
        let body = r#"{"PlaySessionId":"ps","MediaSources":[{"Id":"m1","SupportsTranscoding":true,
            "TranscodingUrl":"/videos/i1/master.m3u8?x=1"}]}"#;
        let s = open(
            body,
            PlaybackRequest {
                item: "i1".into(),
                max_bitrate: Some(4_000_000),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(s.method, PlayMethod::Transcode);
        assert!(s.url.ends_with("/videos/i1/master.m3u8?x=1"));
    }

    #[tokio::test]
    async fn explains_refusals() {
        let r = PlaybackRequest {
            item: "i".into(),
            ..Default::default()
        };
        assert!(
            matches!(open(r#"{"ErrorCode":"NotAllowed"}"#, r.clone()).await, Err(Error::Playback(m)) if m.contains("allowed"))
        );
        assert!(matches!(
            open(r#"{"MediaSources":[]}"#, r).await,
            Err(Error::Playback(_))
        ));
    }

    #[test]
    fn profile_limits_bitrate_only_on_request() {
        assert_eq!(
            device_profile(None, true)["MaxStreamingBitrate"],
            1_000_000_000
        );
        let p = device_profile(Some(3_000_000), false);
        assert_eq!(p["MaxStreamingBitrate"], 3_000_000);
        assert_eq!(p["TranscodingProfiles"][0]["VideoCodec"], "h264");
        assert!(p["DirectPlayProfiles"][0].get("Container").is_none());
    }
}
