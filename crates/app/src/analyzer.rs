//! "Analyze & Optimize Server": what this server lets this user do, and how GStream should play
//! from it. Works for every account and only reads; the result is stored in GStream alone.

use crate::i18n::{tr, tr_with};
use std::collections::BTreeMap;

use gstream_api::models::{Item, MediaSource, User};
use gstream_api::{
    Capabilities, Client, Conversion, Delivery, Error, PlayMethod, PlaybackRequest, Refusal,
    ServerSettings,
};

use crate::config::Config;
use crate::hardware::{self, Codec};

/// Files looked at in the library, and how many of them are negotiated for real.
const SAMPLE: usize = 150;
const PROBES: usize = 5;

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub version: String,
    pub user: User,
    pub libraries: Vec<(String, String)>,
    /// `None`: not visible to this account.
    pub settings: Option<ServerSettings>,
    pub capabilities: Capabilities,
    pub gpu: Vec<Codec>,
    pub sample: Vec<MediaSource>,
    pub titles: usize,
    pub probes: Vec<Probe>,
    pub speed: Option<f64>,
}

/// One title taken through the same negotiation as real playback.
#[derive(Clone, Debug)]
pub struct Probe {
    pub title: String,
    pub outcome: Result<Played, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Played {
    pub method: PlayMethod,
    pub delivery: Delivery,
    /// The server agreed, instead of GStream knowing better.
    pub confirmed: bool,
    /// Whether the source delivers from any position. `None` if that couldn't be found out.
    pub seekable: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Problem,
    Note,
    Good,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

/// What was changed in GStream for this server and user.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    pub conversion: Conversion,
    /// Remove the local limit, because the server can't convert to it.
    pub drop_limit: bool,
    pub changes: Vec<String>,
}

/// Gathers everything. Takes a few seconds and doesn't change anything on the server.
pub async fn collect(client: Client) -> Result<Facts, Error> {
    let (info, user, views, video, music, speed) = tokio::join!(
        client.server_info(),
        client.me(),
        client.views(),
        client.media_sample("Movie,Episode,Video,MusicVideo", SAMPLE),
        client.media_sample("Audio", 20),
        client.measure_speed(3_000_000),
    );
    let (info, user) = (info?, user?);
    let local = tokio::task::spawn_blocking(|| {
        let gpu = hardware::detect()
            .gpus
            .into_iter()
            .max_by_key(|g| g.codecs.len())
            .map(|g| g.codecs)
            .unwrap_or_default();
        (crate::caps::capabilities(), gpu)
    })
    .await
    .unwrap_or_default();
    let (video, music) = (video?, music.unwrap_or_default());
    let settings = if user.policy.is_administrator {
        client.server_settings().await.ok()
    } else {
        None
    };
    let mut probes = Vec::new();
    for item in pick(&video.items, &music.items) {
        probes.push(probe(&client, item, &user, &local.0).await);
    }
    Ok(Facts {
        version: info.version,
        libraries: views
            .unwrap_or_default()
            .into_iter()
            .map(|v| (v.name, v.collection_type))
            .collect(),
        settings,
        capabilities: local.0,
        gpu: local.1,
        titles: video.total_record_count + music.total_record_count,
        sample: video
            .items
            .into_iter()
            .chain(music.items)
            .flat_map(|i| i.media_sources)
            .collect(),
        probes,
        speed: speed.ok(),
        user,
    })
}

/// Different kinds of files say more than several alike.
fn pick<'a>(video: &'a [Item], music: &'a [Item]) -> Vec<&'a Item> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for i in video {
        let Some(s) = i.media_sources.first() else {
            continue;
        };
        // Every kind of storage first, as each plugin has its own way to deliver.
        let kind = origin(&s.path);
        if !seen.contains(&kind) {
            seen.push(kind);
            out.push(i);
        }
    }
    let mut seen = Vec::new();
    for i in video {
        let Some(s) = i.media_sources.first() else {
            continue;
        };
        let codec = s.streams("Video").next().map_or("", |v| &v.codec);
        let kind = (s.container.as_str(), codec);
        if !seen.contains(&kind) && !out.iter().any(|o| o.id == i.id) {
            seen.push(kind);
            out.push(i);
        }
    }
    out.truncate(PROBES);
    out.extend(music.first());
    out
}

/// Where a file comes from: the start of a network address, nothing for files on the server.
/// Only compared, never shown or logged.
fn origin(path: &str) -> &str {
    let Some((_, rest)) = path.split_once("://") else {
        return "";
    };
    let end = rest.match_indices('/').nth(1).map_or(rest.len(), |x| x.0);
    &rest[..end]
}

async fn probe(client: &Client, item: &Item, user: &User, caps: &Capabilities) -> Probe {
    let request = PlaybackRequest {
        item: item.id.clone(),
        audio: item.is_audio(),
        // What this account can really get. Encoding video again is never needed to call it playable.
        conversion: Conversion {
            remux: user.policy.enable_playback_remuxing,
            transcode: false,
        },
        capabilities: caps.clone(),
        policy: user.policy.clone(),
        ..Default::default()
    };
    let check = async {
        let info = client.playback_info(&request, false).await?;
        let stream = client.pick_stream(&request, info).map_err(Error::Refused)?;
        // Asking for a repackaged stream would start the work. The server reads the same source
        // for it, so jumping ahead there needs a source that can do that, too.
        let reached = client
            .reach_original(&item.id, &stream.source.id, request.audio)
            .await;
        let seekable = match (stream.method, reached) {
            (PlayMethod::DirectPlay, r) => Some(r?),
            (_, r) => r.ok(),
        };
        Ok(Played {
            method: stream.method,
            delivery: stream.delivery,
            confirmed: !stream.unconfirmed,
            seekable,
        })
    };
    Probe {
        title: item.name.clone(),
        outcome: check.await.map_err(|e: Error| match e {
            Error::NotFound | Error::Server(_) => {
                tr("The server couldn't deliver the file.").into()
            }
            e => crate::i18n::error(&e),
        }),
    }
}

/// `hevc` as people write it.
fn codec_name(c: &str) -> String {
    match c {
        "h264" => "H.264".into(),
        "mpeg2video" => "MPEG-2".into(),
        "vc1" => "VC-1".into(),
        "mpeg4" => "MPEG-4".into(),
        c => c.to_uppercase(),
    }
}

/// Whether the graphics card decodes this file, judged by what the driver confirmed.
fn on_gpu(gpu: &[Codec], codec: &str, deep: bool, uhd: bool) -> bool {
    let name = match (codec, deep) {
        ("h264", false) => "H.264",
        ("hevc", false) => "HEVC",
        ("hevc", true) => "HEVC 10-bit",
        ("vp9", false) => "VP9",
        ("vp9", true) => "VP9 10-bit",
        ("av1", false) => "AV1",
        ("av1", true) => "AV1 10-bit",
        ("mpeg2video", _) => "MPEG-2",
        _ => return false,
    };
    gpu.iter().any(|c| c.name == name && (c.uhd || !uhd))
}

impl Facts {
    /// How this account may use the server, in words.
    pub fn permissions(&self) -> Vec<(&'static str, String)> {
        let p = &self.user.policy;
        let yes = |b: bool| if b { tr("Allowed") } else { tr("Not allowed") }.to_owned();
        let limit = p.remote_client_bitrate_limit;
        vec![
            (tr("Play media"), yes(p.enable_media_playback)),
            (
                tr("Convert video"),
                yes(p.enable_video_playback_transcoding),
            ),
            (
                tr("Convert audio"),
                yes(p.enable_audio_playback_transcoding),
            ),
            (tr("Repackage files"), yes(p.enable_playback_remuxing)),
            (
                tr("Remote files"),
                if p.force_remote_source_transcoding {
                    tr("Only converted").into()
                } else {
                    tr("Original").into()
                },
            ),
            (
                tr("Bitrate from outside"),
                if limit > 0 {
                    tr_with(
                        "{rate} Mbit/s for your account",
                        &[("rate", &format_args!("{:.1}", limit as f64 / 1e6))],
                    )
                } else {
                    tr("No limit for your account").into()
                },
            ),
            (
                tr("Libraries"),
                if p.enable_all_folders {
                    tr("All").into()
                } else {
                    tr_with("{n} shared with you", &[("n", &p.enabled_folders.len())])
                },
            ),
        ]
    }

    /// Settings of the whole server, clearly marked when this account can't see them.
    pub fn global(&self) -> Vec<(&'static str, String)> {
        let hidden = || tr("Only visible to administrators").to_owned();
        let s = self.settings.as_ref();
        vec![
            (
                tr("Bitrate limit"),
                s.map_or_else(hidden, |s| match s.remote_bitrate_limit {
                    0 => tr("None").into(),
                    b => tr_with(
                        "{rate} Mbit/s from outside",
                        &[("rate", &format_args!("{:.1}", b as f64 / 1e6))],
                    ),
                }),
            ),
            (
                tr("Hardware encoder"),
                s.map_or_else(hidden, |s| match s.hardware_acceleration.as_str() {
                    "none" | "" => tr("None, conversion runs on the CPU").into(),
                    h => h.to_uppercase(),
                }),
            ),
        ]
    }

    pub fn findings(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        let mut add = |level, title: &str, detail: String| {
            out.push(Finding {
                level,
                title: title.into(),
                detail,
            });
        };
        let p = &self.user.policy;
        if !p.enable_media_playback {
            add(
                Level::Problem,
                tr("Playback is turned off for your account"),
                tr("Only the server's owner can change that.").into(),
            );
        }
        let failed: Vec<&Probe> = self.probes.iter().filter(|x| x.outcome.is_err()).collect();
        let worked: Vec<Played> = self
            .probes
            .iter()
            .filter_map(|x| x.outcome.as_ref().ok().copied())
            .collect();
        let direct = worked
            .iter()
            .filter(|w| w.method == PlayMethod::DirectPlay)
            .count();
        if direct > 0 {
            add(
                Level::Good,
                tr("Direct play works"),
                tr_with(
                    "{direct} of {probes} test files arrived in their original form, without conversion on the server.",
                    &[("direct", &direct), ("probes", &self.probes.len())],
                ),
            );
        }
        if worked.iter().any(|w| w.delivery == Delivery::Relay) {
            add(
                Level::Good,
                tr("Files from a plugin play in original quality"),
                tr("A plugin such as TorBoxfin or Protonfin hands these files through the server unchanged. This PC decodes them.").into(),
            );
        }
        if direct < worked.len() {
            add(
                Level::Good,
                tr("Some files are repackaged"),
                tr_with(
                    "{direct} of {probes} test files need a new container from the server. The picture stays untouched.",
                    &[
                        ("direct", &(worked.len() - direct)),
                        ("probes", &self.probes.len()),
                    ],
                ),
            );
        }
        for f in failed {
            add(
                Level::Problem,
                &tr_with("“{title}” can't be played", &[("title", &f.title)]),
                f.outcome.clone().unwrap_err(),
            );
        }
        if worked.iter().any(|w| !w.confirmed) {
            add(
                Level::Note,
                tr("The server has doubts, GStream doesn't"),
                tr("For some files Jellyfin lacks media information and would refuse direct play. GStream plays the original anyway.").into(),
            );
        }
        if worked.iter().any(|w| w.seekable == Some(false)) {
            add(
                Level::Note,
                tr("Seeking is limited for some files"),
                tr("Their storage delivers them only from start to end, so jumping far ahead takes a while.").into(),
            );
        }
        if worked.iter().any(|w| w.seekable.is_none()) {
            add(
                Level::Note,
                tr("Seeking couldn't be checked for some files"),
                tr("The server repackages them, but didn't hand out the source for a test. Jumping ahead may not work.").into(),
            );
        }
        // --- The library against this PC ---
        let mut missing: BTreeMap<String, usize> = BTreeMap::new();
        let (mut gpu, mut cpu, mut unknown, mut top) = (0, 0, 0, 0);
        for s in &self.sample {
            top = top.max(s.bitrate.unwrap_or(0));
            let Some(v) = s.streams("Video").next() else {
                if s.streams("Audio").next().is_none() {
                    unknown += 1;
                }
                continue;
            };
            if !self.capabilities.video(&v.codec) {
                let name = match v.codec.as_str() {
                    "" => tr("unrecognized video").into(),
                    c => codec_name(c),
                };
                *missing.entry(name).or_default() += 1;
            } else if on_gpu(
                &self.gpu,
                &v.codec,
                v.bit_depth.unwrap_or(8) > 8,
                v.width.unwrap_or(0) > 1920,
            ) {
                gpu += 1;
            } else {
                cpu += 1;
            }
            for a in s.streams("Audio") {
                if !self.capabilities.audio(&a.codec) {
                    let name = match a.codec.as_str() {
                        "" => tr("unrecognized sound").into(),
                        c => tr_with("{codec_name} sound", &[("codec_name", &(codec_name(c)))]),
                    };
                    *missing.entry(name).or_default() += 1;
                }
            }
        }
        if gpu + cpu > 0 {
            let detail = match (gpu, cpu) {
                (_, 0) => tr_with(
                    "The graphics card decodes all {gpu} videos looked at.",
                    &[("gpu", &gpu)],
                ),
                (0, _) => tr_with(
                    "The processor decodes all {cpu} videos looked at, because the graphics card lacks the formats.",
                    &[("cpu", &cpu)],
                ),
                _ => tr_with(
                    "The graphics card decodes {gpu} of {cpu} videos looked at, the processor takes the rest.",
                    &[("gpu", &gpu), ("cpu", &(gpu + cpu))],
                ),
            };
            add(Level::Good, tr("This PC can play your library"), detail);
        }
        for (codec, n) in missing {
            add(
                Level::Problem,
                &tr_with("No decoder for {codec}", &[("codec", &codec)]),
                tr_with(
                    "Affects {n} of the files looked at. They need another version or audio track.",
                    &[("n", &n)],
                ),
            );
        }
        if unknown > 0 {
            add(
                Level::Note,
                tr("Files without media information"),
                tr_with(
                    "{unknown} of {sample} files haven't been analyzed by the server, which is common for linked files. They play, but details like audio tracks appear only then.",
                    &[("unknown", &unknown), ("sample", &self.sample.len())],
                ),
            );
        }
        if let Some(speed) = self.speed {
            let need = top as f64 / 1e6;
            let detail = tr_with(
                "Measured {speed} Mbit/s, the most demanding file needs {need} Mbit/s.",
                &[
                    ("speed", &format_args!("{:.0}", speed)),
                    ("need", &format_args!("{:.0}", need)),
                ],
            );
            if need > 0.0 && speed < need * 1.2 {
                add(
                    Level::Note,
                    tr("The connection may be too slow at times"),
                    detail,
                );
            } else {
                add(Level::Good, tr("The connection is fast enough"), detail);
            }
        }
        if !p.enable_video_playback_transcoding && !p.enable_playback_remuxing {
            add(
                Level::Note,
                tr("This server doesn't convert for you"),
                tr("That's fine: GStream plays originals. Only disc folders, segmented streams and lower qualities would need conversion.").into(),
            );
        }
        if p.force_remote_source_transcoding {
            add(
                Level::Problem,
                tr("Remote files are only available converted"),
                Refusal::ForcedConversion.to_string(),
            );
        }
        out.sort_by_key(|f| f.level);
        out
    }

    /// The best settings for this server and user. `limit` is the current local bitrate limit.
    pub fn tuning(&self, limit: Option<i64>) -> Tuning {
        let p = &self.user.policy;
        let mut changes =
            vec![tr("Originals are always tried first and decoded on this PC.").into()];
        let conversion = Conversion {
            remux: p.enable_playback_remuxing,
            // Never on its own: that costs the server a lot and is up to the user.
            transcode: false,
        };
        changes.push(if conversion.remux {
            tr("Files may be repackaged by the server when they can't be read directly.").into()
        } else {
            tr("No conversion is requested from the server at all.").into()
        });
        let drop_limit = limit.is_some() && !p.enable_video_playback_transcoding;
        if drop_limit {
            changes.push(
                tr("Your bitrate limit was removed, because this server can't convert to it.")
                    .into(),
            );
        }
        Tuning {
            conversion,
            drop_limit,
            changes,
        }
    }
}

impl Tuning {
    pub fn apply(&self, cfg: &mut Config) {
        if self.drop_limit {
            cfg.max_bitrate = None;
        }
        if let Some(a) = cfg.account_mut() {
            a.conversion = self.conversion;
            a.checked = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::{MediaStream, UserPolicy};

    fn facts(policy: UserPolicy) -> Facts {
        let video = |codec: &str, bits| MediaSource {
            bitrate: Some(20_000_000),
            media_streams: vec![MediaStream {
                kind: "Video".into(),
                codec: codec.into(),
                bit_depth: Some(bits),
                ..Default::default()
            }],
            ..Default::default()
        };
        Facts {
            user: User {
                policy: UserPolicy {
                    enable_media_playback: true,
                    ..policy
                },
                ..Default::default()
            },
            capabilities: Capabilities {
                video: vec!["h264".into(), "hevc".into()],
                ..Default::default()
            },
            gpu: vec![Codec {
                name: "H.264",
                uhd: true,
            }],
            sample: vec![
                video("h264", 8),
                video("hevc", 10),
                video("vvc", 10),
                MediaSource::default(),
            ],
            probes: vec![Probe {
                title: "A".into(),
                outcome: Ok(Played {
                    method: PlayMethod::DirectPlay,
                    delivery: Delivery::File,
                    confirmed: false,
                    seekable: Some(true),
                }),
            }],
            speed: Some(10.0),
            ..Default::default()
        }
    }

    #[test]
    fn restricted_accounts_get_direct_play_without_conversion() {
        let f = facts(UserPolicy::default());
        let t = f.tuning(Some(4_000_000));
        assert_eq!(t.conversion, Conversion::NONE);
        assert!(t.drop_limit);
        let titles: Vec<String> = f.findings().into_iter().map(|x| x.title).collect();
        for t in [
            "No decoder for VVC",
            "Direct play works",
            "The server has doubts, GStream doesn't",
            "Files without media information",
            "The connection may be too slow at times",
            "This server doesn't convert for you",
        ] {
            assert!(titles.iter().any(|x| x == t), "{t} missing in {titles:?}");
        }
        // Problems first.
        assert_eq!(f.findings()[0].level, Level::Problem);
    }

    #[test]
    fn transcoding_is_never_turned_on_by_itself() {
        let f = facts(UserPolicy {
            enable_video_playback_transcoding: true,
            enable_playback_remuxing: true,
            ..Default::default()
        });
        let t = f.tuning(Some(4_000_000));
        assert!(t.conversion.remux && !t.conversion.transcode && !t.drop_limit);
    }

    /// Remuxing allowed, video transcoding not: the usual setup with relaying plugins.
    #[test]
    fn relays_and_repackaging_are_no_problems() {
        let mut f = facts(UserPolicy {
            enable_audio_playback_transcoding: true,
            enable_playback_remuxing: true,
            ..Default::default()
        });
        f.sample.clear();
        let probe = |method, delivery| Probe {
            title: "B".into(),
            outcome: Ok(Played {
                method,
                delivery,
                confirmed: true,
                seekable: Some(true),
            }),
        };
        f.probes = vec![
            probe(PlayMethod::DirectPlay, Delivery::Relay),
            probe(PlayMethod::DirectStream, Delivery::File),
        ];
        let all = f.findings();
        assert!(all.iter().all(|x| x.level == Level::Good), "{all:?}");
        assert!(all.iter().any(|x| x.title.contains("plugin")));
        assert!(all.iter().any(|x| x.title.contains("repackaged")));
    }

    /// Answers playback info with one source that needs repackaging, and `stream` for its file.
    async fn remux_server(stream: &'static str) -> Client {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let info = r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","Container":"mkv","SupportsDirectPlay":false,"SupportsDirectStream":true,"SupportsTranscoding":true,"TranscodingUrl":"/videos/i/master.m3u8?VideoCodec=copy&TranscodeReasons=ContainerNotSupported","TranscodingSubProtocol":"hls","TranscodingContainer":"ts","MediaStreams":[{"Type":"Video","Codec":"vvc","Index":0}]}]}"#;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = vec![0; 65536];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let answer = if request.contains("/PlaybackInfo") {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{info}",
                        info.len()
                    )
                } else {
                    assert!(
                        request.contains("/Videos/i/stream?static=true"),
                        "{request}"
                    );
                    format!("HTTP/1.1 {stream}Connection: close\r\n\r\nx")
                };
                let _ = s.write_all(answer.as_bytes()).await;
            }
        });
        let device = gstream_api::DeviceInfo {
            name: "Test".into(),
            id: "t".into(),
            version: "0",
        };
        Client::new(&base, device).unwrap().with_session("t", "u")
    }

    #[tokio::test]
    async fn repackaged_streams_are_only_seekable_if_their_source_is() {
        let user = User {
            policy: UserPolicy {
                enable_playback_remuxing: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let item = Item {
            id: "i".into(),
            ..Default::default()
        };
        for (stream, expected) in [
            (
                "206 Partial Content\r\nContent-Range: bytes 1-1/9\r\nContent-Length: 1\r\n",
                Some(true),
            ),
            ("200 OK\r\nContent-Length: 1\r\n", Some(false)),
            ("502 Bad Gateway\r\nContent-Length: 1\r\n", None),
        ] {
            let client = remux_server(stream).await;
            let p = probe(&client, &item, &user, &Capabilities::default()).await;
            let played = p.outcome.expect(stream);
            assert_ne!(played.method, PlayMethod::DirectPlay);
            assert_eq!(played.seekable, expected, "{stream}");

            let mut f = facts(user.policy.clone());
            f.probes = vec![Probe {
                title: "B".into(),
                outcome: Ok(played),
            }];
            let warned = f.findings().iter().any(|x| x.title.starts_with("Seeking"));
            assert_eq!(warned, expected != Some(true), "{stream}");
        }
    }

    #[test]
    fn every_storage_is_probed() {
        let item = |id: &str, path: &str| Item {
            id: id.into(),
            media_sources: vec![MediaSource {
                path: path.into(),
                container: "mkv".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let video = [
            item("1", "/films/a.mkv"),
            item("2", "/films/b.mkv"),
            item("3", "http://127.0.0.1:8096/TorBoxfin/Stream/x"),
            item("4", "http://127.0.0.1:8096/TorBoxfin/Stream/y"),
            item("5", "http://127.0.0.1:8765/s/z"),
        ];
        let ids: Vec<&str> = pick(&video, &[]).iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["1", "3", "5", "2"]);
    }

    #[test]
    fn hidden_settings_are_not_presented_as_known() {
        let mut f = facts(UserPolicy::default());
        assert!(f.global().iter().all(|(_, v)| v.contains("administrators")));
        f.settings = Some(ServerSettings::default());
        assert!(f.global()[1].1.contains("CPU"));
    }
}
