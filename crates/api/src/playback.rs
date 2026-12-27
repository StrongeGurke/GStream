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

/// What the local engine can really decode, asked from the engine itself. Names as FFmpeg and
/// Jellyfin use them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub video: Vec<String>,
    pub audio: Vec<String>,
    pub containers: Vec<String>,
}

impl Capabilities {
    pub fn video(&self, codec: &str) -> bool {
        self.video.is_empty() || self.video.iter().any(|c| c == codec)
    }

    pub fn audio(&self, codec: &str) -> bool {
        // Jellyfin has called DTS both ways.
        let codec = if codec == "dca" { "dts" } else { codec };
        self.audio.is_empty() || self.audio.iter().any(|c| c == codec)
    }
}

/// Which work the user lets the server do. Without permission on the server neither matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Conversion {
    /// Repackaging, or converting only the sound.
    pub remux: bool,
    /// Encoding the video again.
    pub transcode: bool,
}

impl Default for Conversion {
    fn default() -> Self {
        Self {
            remux: true,
            transcode: false,
        }
    }
}

impl Conversion {
    pub const NONE: Self = Self {
        remux: false,
        transcode: false,
    };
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
    pub allow_hevc: bool,
    pub conversion: Conversion,
    pub capabilities: Capabilities,
    /// Limits the server applies to this user.
    pub policy: UserPolicy,
}

/// Why something can't be played without help from the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAllowed,
    TooManyStreams,
    Nothing,
    /// Above a limit set in GStream.
    LocalBitrate(i64),
    /// Above a limit of the server. `None`: the server doesn't tell which.
    ServerBitrate(Option<i64>),
    /// The administrator demands conversion of remote sources.
    ForcedConversion,
    /// A disc folder or image instead of a file.
    Disc,
    /// A playlist of segments instead of a file.
    Manifest,
    /// The engine has no decoder for this video format.
    Codec(String),
    Other,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mbit = |b: &i64| *b as f64 / 1e6;
        match self {
            Self::NotAllowed => f.write_str("Your account isn't allowed to play this."),
            Self::TooManyStreams => f.write_str("Too many active streams. Try again later."),
            Self::Nothing => f.write_str("The server has no playable file for this."),
            Self::LocalBitrate(b) => write!(
                f,
                "The file is above the limit of {:.1} Mbit/s set in GStream, and the server doesn't convert it.",
                mbit(b)
            ),
            Self::ServerBitrate(Some(b)) => write!(
                f,
                "The server limits your connection to {:.1} Mbit/s, which this file exceeds.",
                mbit(b)
            ),
            Self::ServerBitrate(None) => f.write_str(
                "The server doesn't offer the original file, most likely because of its bitrate limit for connections from outside.",
            ),
            Self::ForcedConversion => f.write_str(
                "The server only plays remote files converted for your account, but conversion isn't available.",
            ),
            Self::Disc => f.write_str(
                "This is a DVD or Blu-ray folder, which only plays after repackaging on the server.",
            ),
            Self::Manifest => f.write_str(
                "This stream consists of segments and only plays after repackaging on the server.",
            ),
            Self::Codec(c) => write!(f, "GStream has no decoder for {}.", c.to_uppercase()),
            Self::Other => f.write_str("The server refused to play this."),
        }
    }
}

/// A negotiated, playable stream.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    /// May contain credentials when transcoding. Never log.
    pub url: String,
    pub method: PlayMethod,
    pub delivery: Delivery,
    pub source: MediaSource,
    pub session: String,
    /// The transcode already contains exactly one audio track and maybe burned-in subtitles.
    pub live: bool,
    /// The server had doubts about direct play, see [`decide`].
    pub unconfirmed: bool,
    /// Why the server converts, in its own terms.
    pub reasons: Vec<String>,
}

/// How the server gets hold of a file. The bytes always reach GStream through the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    /// Read from its own storage.
    #[default]
    File,
    /// Fetched from an address that any player could open, as in most `.strm` files.
    Remote,
    /// Handed through by a plugin such as TorBoxfin or Protonfin. The address only works on the
    /// server itself.
    Relay,
}

impl Delivery {
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File on the server",
            Self::Remote => "Remote file through the server",
            Self::Relay => "Plugin relay through the server",
        }
    }
}

impl MediaSource {
    /// Relays turn off `IsRemote` and direct play after Jellyfin has decided, to keep players
    /// from opening the address themselves. What gives them away is the protocol: a file on the
    /// server's storage never has one of the network. For songs Jellyfin keeps naming the
    /// `.strm` file itself.
    pub fn delivery(&self) -> Delivery {
        let network = match self.protocol.as_str() {
            "" => self.path.contains("://"),
            p => p != "File",
        } || self.path.to_ascii_lowercase().ends_with(".strm");
        match (self.is_remote, network) {
            (true, _) => Delivery::Remote,
            (false, true) => Delivery::Relay,
            (false, false) => Delivery::File,
        }
    }
}

/// What a conversion on the server would do, read from the reasons in its URL.
fn conversion_kind(url: &str) -> (PlayMethod, Vec<String>) {
    let query = |key: &str| {
        url.split(['?', '&'])
            .find_map(|p| {
                let (k, v) = p.split_once('=')?;
                k.eq_ignore_ascii_case(key).then_some(v)
            })
            .unwrap_or_default()
    };
    let reasons: Vec<String> = query("TranscodeReasons")
        .replace("%20", "")
        .replace("%2C", ",")
        .replace("%2c", ",")
        .split(',')
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty())
        .collect();
    // Everything but these touches the picture.
    let keeps_video = |r: &String| r.starts_with("Audio") || r == "ContainerNotSupported";
    let burns_in = query("SubtitleMethod").eq_ignore_ascii_case("Encode");
    let copies = !query("allowVideoStreamCopy").eq_ignore_ascii_case("false")
        && !burns_in
        && !reasons.is_empty()
        && reasons.iter().all(keeps_video);
    let method = if copies {
        PlayMethod::DirectStream
    } else {
        PlayMethod::Transcode
    };
    (method, reasons)
}

/// Whether the original file is the way to go. Jellyfin only checks a file against the profile
/// and the metadata it has. When it lacks the metadata, as with many `.strm` files, or stumbles
/// over a subtitle it would have to burn in, it says no although the file plays fine here. So
/// only real obstacles count.
fn decide(r: &PlaybackRequest, s: &MediaSource) -> std::result::Result<(), Refusal> {
    let local = s.delivery() == Delivery::File;
    // Never below a limit nobody set. The server ignores limits for remote sources, too.
    let above = |limit: i64| limit > 0 && local && s.bitrate.unwrap_or(0) > limit;
    if !local && r.policy.force_remote_source_transcoding {
        return Err(Refusal::ForcedConversion);
    }
    if s.supports_direct_play {
        return Ok(());
    }
    if matches!(s.video_type.as_str(), "Dvd" | "BluRay" | "Iso") {
        return Err(Refusal::Disc);
    }
    if s.container
        .split(',')
        .any(|c| matches!(c, "hls" | "m3u8" | "m3u" | "dash" | "mpd" | "applehttp"))
    {
        return Err(Refusal::Manifest);
    }
    if let Some(limit) = r.max_bitrate.filter(|l| above(*l)) {
        return Err(Refusal::LocalBitrate(limit));
    }
    if above(r.policy.remote_client_bitrate_limit) {
        return Err(Refusal::ServerBitrate(Some(
            r.policy.remote_client_bitrate_limit,
        )));
    }
    let video = s.streams("Video").next();
    if let Some(v) = video.filter(|v| !r.capabilities.video(&v.codec)) {
        return Err(Refusal::Codec(v.codec.clone()));
    }
    let known = if r.audio {
        s.streams("Audio").next().is_some()
    } else {
        video.is_some()
    };
    let subtitle = r.subtitle_stream.or(s.default_subtitle_stream_index);
    let burns_in = s
        .streams("Subtitle")
        .any(|x| Some(x.index) == subtitle && x.delivery_method == "Encode");
    let sound = s.streams("Audio").all(|a| r.capabilities.audio(&a.codec));
    let container = r.capabilities.containers.is_empty()
        || s.container
            .split(',')
            .any(|c| r.capabilities.containers.iter().any(|x| x == c));
    if known && sound && container && !burns_in && local && s.live_stream_id.is_empty() {
        // Nothing left on our side: this is the server's global limit, which only
        // administrators can read. It is not ours to get around.
        return Err(Refusal::ServerBitrate(None));
    }
    Ok(())
}

/// Bit depth up to which the software decoders go. Hardware decoding is an optimization on top
/// and never a reason to refuse a file.
const DEPTHS: [(&str, &str); 5] = [
    ("h264", "10"),
    ("hevc", "12"),
    ("av1", "12"),
    ("vp9", "12"),
    ("vvc", "10"),
];

/// Describes what the engine plays. Transcoding profiles are only sent when the user wants
/// conversion, so by default a server has nothing it could convert to.
pub fn device_profile(r: &PlaybackRequest) -> Value {
    let bitrate = r.max_bitrate.unwrap_or(1_000_000_000);
    let codecs = if r.allow_hevc { "hevc,h264" } else { "h264" };
    let mut subs = Vec::new();
    // Text and pictures alike are drawn here, whether inside the file or next to it.
    for f in [
        "ass", "ssa", "subrip", "srt", "vtt", "webvtt", "mov_text", "tx3g", "sub", "microdvd",
        "smi", "sami", "ttml", "pgssub", "pgs", "sup", "dvdsub", "vobsub", "dvbsub", "xsub",
    ] {
        subs.push(json!({ "Format": f, "Method": "Embed" }));
        subs.push(json!({ "Format": f, "Method": "External" }));
    }
    for f in ["eia_608", "cc_dec"] {
        subs.push(json!({ "Format": f, "Method": "Embed" }));
    }
    let c = &r.capabilities;
    let mut video = json!({ "Type": "Video" });
    let mut audio = json!({ "Type": "Audio" });
    if !c.video.is_empty() {
        video["VideoCodec"] = c.video.join(",").into();
    }
    if !c.audio.is_empty() {
        video["AudioCodec"] = c.audio.join(",").into();
        audio["AudioCodec"] = c.audio.join(",").into();
    }
    if !c.containers.is_empty() {
        video["Container"] = c.containers.join(",").into();
        audio["Container"] = c.containers.join(",").into();
    }
    let depths: Vec<Value> = DEPTHS
        .iter()
        .filter(|(codec, _)| c.video(codec))
        .map(|(codec, bits)| {
            json!({ "Type": "Video", "Codec": codec, "Conditions": [
                { "Condition": "LessThanEqual", "Property": "VideoBitDepth", "Value": bits, "IsRequired": false }
            ] })
        })
        .collect();
    let transcoding = if r.conversion.transcode || r.conversion.remux {
        json!([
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
        ])
    } else {
        json!([])
    };
    json!({
        "Name": "GStream",
        "MaxStreamingBitrate": bitrate,
        "MaxStaticBitrate": bitrate,
        "MusicStreamingTranscodingBitrate": r.max_bitrate.map_or(320_000, |b| b.min(320_000)),
        "DirectPlayProfiles": [video, audio],
        "TranscodingProfiles": transcoding,
        "ContainerProfiles": [],
        "CodecProfiles": depths,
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
    /// The server's view on playing an item, without opening anything.
    pub async fn playback_info(&self, r: &PlaybackRequest, open: bool) -> Result<PlaybackInfo> {
        let converts = r.conversion.remux || r.conversion.transcode;
        let body = json!({
            "UserId": self.user_id(),
            "MaxStreamingBitrate": r.max_bitrate.unwrap_or(1_000_000_000),
            "StartTimeTicks": to_ticks(r.start),
            "MediaSourceId": r.source,
            "AudioStreamIndex": r.audio_stream,
            "SubtitleStreamIndex": r.subtitle_stream,
            "EnableDirectPlay": true,
            "EnableDirectStream": converts,
            "EnableTranscoding": converts,
            "AllowVideoStreamCopy": true,
            "AllowAudioStreamCopy": true,
            "AutoOpenLiveStream": open,
            "DeviceProfile": device_profile(r),
        });
        let req = self
            .request(Method::POST, &format!("/Items/{}/PlaybackInfo", r.item))
            .json(&body);
        self.json(req).await
    }

    pub async fn open_stream(&self, r: &PlaybackRequest) -> Result<Stream> {
        let info = self.playback_info(r, true).await?;
        self.pick_stream(r, info).map_err(Error::Refused)
    }

    pub fn pick_stream(
        &self,
        r: &PlaybackRequest,
        info: PlaybackInfo,
    ) -> std::result::Result<Stream, Refusal> {
        if let Some(code) = info.error_code {
            return Err(match code.as_str() {
                "NotAllowed" => Refusal::NotAllowed,
                // Despite its name this only means that there are no sources at all.
                "NoCompatibleStream" => Refusal::Nothing,
                "RateLimitExceeded" => Refusal::TooManyStreams,
                _ => Refusal::Other,
            });
        }
        let mut sources = info.media_sources;
        let index = match &r.source {
            Some(id) => sources.iter().position(|s| s.id == *id),
            // The server sorts, but among its first choices only some may be playable.
            None => sources.iter().position(|s| s.supports_direct_play),
        }
        .or_else(|| sources.iter().position(|s| decide(r, s).is_ok()))
        .unwrap_or(0);
        if index >= sources.len() {
            return Err(Refusal::Nothing);
        }
        let source = sources.swap_remove(index);
        let session = info.play_session_id;
        let live = source.is_infinite_stream;
        let delivery = source.delivery();
        let Err(why) = decide(r, &source) else {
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
                // A relay says no on purpose, which is no doubt about the file.
                unconfirmed: !source.supports_direct_play && delivery != Delivery::Relay,
                delivery,
                source,
                session,
                live,
                reasons: Vec::new(),
            });
        };
        let (method, reasons) = conversion_kind(&source.transcoding_url);
        let wanted = match method {
            PlayMethod::Transcode => r.conversion.transcode,
            _ => r.conversion.remux || r.conversion.transcode,
        };
        if source.transcoding_url.is_empty() || !wanted {
            return Err(why);
        }
        Ok(Stream {
            url: format!("{}{}", self.base(), source.transcoding_url),
            method,
            delivery,
            source,
            session,
            live,
            unconfirmed: false,
            reasons,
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
        let ext = match s.codec.to_lowercase().as_str() {
            "ass" | "ssa" => "ass",
            "vtt" | "webvtt" => "vtt",
            "pgssub" | "pgs" | "sup" => "sup",
            "dvdsub" | "vobsub" => "mks",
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

    fn request() -> PlaybackRequest {
        let list = |l: &str| l.split(',').map(str::to_owned).collect();
        PlaybackRequest {
            item: "i1".into(),
            conversion: Conversion::NONE,
            capabilities: Capabilities {
                video: list("h264,hevc,av1"),
                audio: list("aac,dts"),
                containers: list("mkv,mov,mp4"),
            },
            ..Default::default()
        }
    }

    fn source(json: &str) -> MediaSource {
        crate::client::decode(json.as_bytes()).unwrap()
    }

    const FILM: &str = r#""Id":"m1","Protocol":"File","Container":"mkv","Bitrate":20000000,
        "MediaStreams":[{"Type":"Video","Index":0,"Codec":"hevc"},{"Type":"Audio","Index":1,"Codec":"aac"}]"#;

    #[tokio::test]
    async fn direct_play_goes_through_the_server_without_token() {
        // A .strm source: remote protocol and an external path that must not be used.
        let body = r#"{"PlaySessionId":"ps","MediaSources":[{"Id":"m1","ETag":"et","Protocol":"Http","IsRemote":true,
            "Path":"https://elsewhere.example/x.mkv","SupportsDirectPlay":true}]}"#;
        let s = open(body, request()).await.unwrap();
        assert_eq!((s.method, s.unconfirmed), (PlayMethod::DirectPlay, false));
        assert!(
            s.url
                .contains("/Videos/i1/stream?static=true&mediaSourceId=m1&playSessionId=ps")
        );
        assert!(!s.url.contains("tok") && !s.url.contains("elsewhere"));
    }

    /// Answers of a real Jellyfin 12.4 for a user without transcoding and remuxing.
    #[tokio::test]
    async fn plays_originals_the_server_has_doubts_about() {
        for body in [
            // Not analyzed yet: no streams, and the container is that of the link.
            r#"{"MediaSources":[{"Id":"m1","Protocol":"Http","IsRemote":true,"Container":"strm","MediaStreams":[],
                "SupportsDirectPlay":false,"SupportsTranscoding":false}]}"#,
            // A subtitle the server would have to burn in.
            r#"{"MediaSources":[{"Id":"m1","Protocol":"File","Container":"mov","DefaultSubtitleStreamIndex":0,"MediaStreams":[
                {"Type":"Subtitle","Index":0,"Codec":"DVBTXT","DeliveryMethod":"Encode"},{"Type":"Video","Index":1,"Codec":"h264"}],
                "SupportsDirectPlay":false,"SupportsTranscoding":false}]}"#,
        ] {
            let s = open(body, request()).await.unwrap();
            assert_eq!((s.method, s.unconfirmed), (PlayMethod::DirectPlay, true));
        }
    }

    /// Answers of a real Jellyfin 12.4 with both plugins, shortened. They turn off the flags after
    /// Jellyfin's decision, so that players ask the server instead of opening an internal address.
    const RELAYS: [&str; 2] = [
        // TorBoxfin
        r#""Id":"m1","Protocol":"Http","IsRemote":false,"Path":"http://127.0.0.1:8096/TorBoxfin/Stream/torrent/1/0/ab/video.mkv",
            "VideoType":"VideoFile","Container":"mkv","Bitrate":20000000,"SupportsDirectPlay":false,"SupportsDirectStream":true,
            "MediaStreams":[{"Type":"Video","Index":0,"Codec":"hevc"},{"Type":"Audio","Index":1,"Codec":"aac"}]"#,
        // Protonfin
        r#""Id":"m1","Protocol":"Http","IsRemote":false,"Path":"http://127.0.0.1:8765/s/ab/cd/Film.mp4",
            "VideoType":"VideoFile","Container":"mov","Bitrate":20000000,"SupportsDirectPlay":false,"SupportsDirectStream":false,
            "MediaStreams":[{"Type":"Video","Index":0,"Codec":"h264"},{"Type":"Audio","Index":1,"Codec":"dts"}]"#,
    ];

    #[test]
    fn relays_play_the_original_through_the_server() {
        for json in RELAYS {
            // Whatever the account may convert, and whatever limits apply to local files.
            for (remux, limit, remote) in [
                (false, None, 0),
                (true, None, 0),
                (true, Some(4_000_000), 8_000_000),
            ] {
                let mut r = request();
                r.conversion.remux = remux;
                r.max_bitrate = limit;
                r.policy.remote_client_bitrate_limit = remote;
                let info = crate::client::decode(
                    format!(r#"{{"PlaySessionId":"ps","MediaSources":[{{{json}}}]}}"#).as_bytes(),
                );
                let s = Client::new("http://jf", device())
                    .unwrap()
                    .pick_stream(&r, info.unwrap())
                    .unwrap();
                assert_eq!(
                    (s.method, s.delivery, s.unconfirmed),
                    (PlayMethod::DirectPlay, Delivery::Relay, false)
                );
                // Never the internal address.
                assert!(
                    s.url
                        .starts_with("http://jf/Videos/i1/stream?static=true&mediaSourceId=m1")
                );
            }
        }
    }

    #[test]
    fn relays_are_no_excuse_for_real_obstacles() {
        let mut r = request();
        let vvc = source(&format!("{{{}}}", RELAYS[0].replace("hevc", "vvc")));
        assert_eq!(decide(&r, &vvc), Err(Refusal::Codec("vvc".into())));
        r.policy.force_remote_source_transcoding = true;
        let relay = source(&format!("{{{}}}", RELAYS[0]));
        assert_eq!(decide(&r, &relay), Err(Refusal::ForcedConversion));
    }

    /// The same flags on a real file still mean what they say.
    #[test]
    fn local_files_are_not_taken_for_relays() {
        let film = source(&format!("{{{FILM}}}"));
        assert_eq!(film.delivery(), Delivery::File);
        assert_eq!(decide(&request(), &film), Err(Refusal::ServerBitrate(None)));
        let ok = source(&format!(r#"{{{FILM},"SupportsDirectPlay":true}}"#));
        assert_eq!(decide(&request(), &ok), Ok(()));
        let song = source(r#"{"Protocol":"File","Path":"E:\\Music\\Song.strm","Container":"mp3"}"#);
        assert_eq!(song.delivery(), Delivery::Relay);
        let remote = source(r#"{"Protocol":"Http","IsRemote":true}"#);
        assert_eq!(remote.delivery(), Delivery::Remote);
    }

    #[tokio::test]
    async fn converts_only_when_wanted() {
        let body = r#"{"PlaySessionId":"ps","MediaSources":[{"Id":"m1","Container":"mkv","Bitrate":20000000,"SupportsTranscoding":true,
            "TranscodingUrl":"/videos/i1/master.m3u8?x=1&TranscodeReasons=ContainerBitrateExceedsLimit"}]}"#;
        let mut r = PlaybackRequest {
            max_bitrate: Some(4_000_000),
            ..request()
        };
        let refused = Error::Refused(Refusal::LocalBitrate(4_000_000));
        assert_eq!(open(body, r.clone()).await.unwrap_err(), refused);
        // Repackaging alone doesn't include encoding the picture again.
        r.conversion.remux = true;
        assert_eq!(open(body, r.clone()).await.unwrap_err(), refused);
        r.conversion.transcode = true;
        let s = open(body, r).await.unwrap();
        assert_eq!(s.method, PlayMethod::Transcode);
        assert!(s.url.contains("/videos/i1/master.m3u8?x=1"));
    }

    #[test]
    fn real_obstacles_are_named() {
        let check = |json: String, change: &dyn Fn(&mut PlaybackRequest)| {
            let mut r = request();
            change(&mut r);
            decide(&r, &source(&json))
        };
        let no = |_: &mut PlaybackRequest| {};
        assert_eq!(
            check(format!("{{{FILM}}}"), &|r| r
                .policy
                .remote_client_bitrate_limit =
                8_000_000),
            Err(Refusal::ServerBitrate(Some(8_000_000)))
        );
        // Nothing wrong on our side, so the server has a limit we can't see.
        assert_eq!(
            check(format!("{{{FILM}}}"), &no),
            Err(Refusal::ServerBitrate(None))
        );
        assert_eq!(
            check(format!(r#"{{{FILM},"VideoType":"BluRay"}}"#), &no),
            Err(Refusal::Disc)
        );
        assert_eq!(
            check(r#"{"Container":"hls","IsRemote":true}"#.into(), &no),
            Err(Refusal::Manifest)
        );
        assert_eq!(
            check(
                format!(r#"{{{FILM},"IsRemote":true,"SupportsDirectPlay":true}}"#),
                &|r| r.policy.force_remote_source_transcoding = true
            ),
            Err(Refusal::ForcedConversion)
        );
        assert_eq!(
            check(
                r#"{"Container":"mkv","MediaStreams":[{"Type":"Video","Codec":"lcevc"}]}"#.into(),
                &no
            ),
            Err(Refusal::Codec("lcevc".into()))
        );
    }

    #[tokio::test]
    async fn explains_refusals() {
        for (body, why) in [
            (r#"{"ErrorCode":"NotAllowed"}"#, Refusal::NotAllowed),
            (r#"{"ErrorCode":"NoCompatibleStream"}"#, Refusal::Nothing),
            (
                r#"{"ErrorCode":"RateLimitExceeded"}"#,
                Refusal::TooManyStreams,
            ),
            (r#"{"MediaSources":[]}"#, Refusal::Nothing),
        ] {
            assert_eq!(
                open(body, request()).await.unwrap_err(),
                Error::Refused(why)
            );
        }
    }

    #[tokio::test]
    async fn prefers_the_version_that_plays() {
        let body = r#"{"MediaSources":[{"Id":"disc","VideoType":"BluRay","Container":"ts"},
            {"Id":"file","Container":"mkv","SupportsDirectPlay":true}]}"#;
        assert_eq!(open(body, request()).await.unwrap().source.id, "file");
        // Unless the user picked one.
        let r = PlaybackRequest {
            source: Some("disc".into()),
            ..request()
        };
        assert!(open(body, r).await.is_err());
    }

    #[test]
    fn tells_kinds_of_conversion_apart() {
        let kind = |q: &str| conversion_kind(&format!("/videos/x/master.m3u8?a=b&{q}")).0;
        assert_eq!(
            kind("TranscodeReasons=ContainerNotSupported,%20AudioCodecNotSupported"),
            PlayMethod::DirectStream
        );
        assert_eq!(
            kind("TranscodeReasons=VideoCodecNotSupported"),
            PlayMethod::Transcode
        );
        assert_eq!(
            kind("TranscodeReasons=AudioCodecNotSupported&SubtitleMethod=Encode"),
            PlayMethod::Transcode
        );
        // Unknown: assume the expensive case.
        assert_eq!(kind("x=y"), PlayMethod::Transcode);
    }

    #[test]
    fn profile_states_real_abilities() {
        let mut r = request();
        let p = device_profile(&r);
        assert_eq!(p["MaxStreamingBitrate"], 1_000_000_000);
        assert_eq!(p["DirectPlayProfiles"][0]["VideoCodec"], "h264,hevc,av1");
        assert_eq!(p["DirectPlayProfiles"][0]["Container"], "mkv,mov,mp4");
        // Nothing to convert to unless asked for; no claims about codecs we can't decode.
        assert_eq!(p["TranscodingProfiles"], json!([]));
        assert!(!p["CodecProfiles"].to_string().contains("vp9"));
        r.conversion.transcode = true;
        r.max_bitrate = Some(3_000_000);
        let p = device_profile(&r);
        assert_eq!(p["MaxStreamingBitrate"], 3_000_000);
        assert_eq!(p["TranscodingProfiles"][0]["VideoCodec"], "h264");
    }
}
