//! Picks the file to play when a title has several, and says why. Only compares what the server
//! reports with what this PC was measured to do. What isn't known counts neither for nor against a
//! file, and nothing here ever asks the server to convert.

use gstream_api::models::{MediaSource, MediaStream, UserPolicy};
use gstream_api::{Capabilities, Delivery};
use serde::{Deserialize, Serialize};

use crate::hardware::Hardware;
use crate::i18n::{tr, tr_with};

/// The most lines a picture should have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sharpest {
    /// As many as the screen has.
    #[default]
    Screen,
    /// Whatever the file has.
    Any,
    Uhd,
    FullHd,
    Hd,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choosing {
    /// Off leaves the order of the server.
    pub automatic: bool,
    pub sharpest: Sharpest,
    /// Prefers the smaller of files that are equally good otherwise.
    pub small: bool,
}

impl Default for Choosing {
    fn default() -> Self {
        Self {
            automatic: true,
            sharpest: Sharpest::Screen,
            small: false,
        }
    }
}

/// Everything a file is measured by.
#[derive(Clone, Debug, Default)]
pub struct Situation {
    pub choosing: Choosing,
    /// Empty where the engine wasn't asked yet.
    pub able: Capabilities,
    /// `None` before the PC was looked at.
    pub hardware: Option<Hardware>,
    /// The adapter for playback, empty for the one with the screen.
    pub adapter: String,
    /// HDR goes to the display when it can show it.
    pub hdr: bool,
    /// Everything is mixed down anyway.
    pub stereo: bool,
    /// Three-letter codes the user prefers, empty for any.
    pub sound: String,
    pub subtitles: String,
    pub policy: UserPolicy,
    /// Limit set in GStream, in bits per second.
    pub limit: Option<i64>,
    /// What the connection managed lately, in bits per second.
    pub measured: Option<f64>,
}

/// Something that speaks for or against a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    pub points: i32,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Judged {
    pub id: String,
    pub name: String,
    pub points: i32,
    /// The weightiest first.
    pub reasons: Vec<Reason>,
    /// It can't be played as it is.
    pub refused: bool,
}

/// All files in the order they are worth playing, and how the first one was found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Verdict {
    pub ranked: Vec<Judged>,
}

impl Verdict {
    pub fn of(&self, id: &str) -> Option<&Judged> {
        self.ranked.iter().find(|j| j.id == id)
    }
}

/// `ger` and `deu` are the same, and so are the two-letter codes.
pub fn same_language(a: &str, b: &str) -> bool {
    const PAIRS: [(&str, &str); 23] = [
        ("deu", "ger"),
        ("fra", "fre"),
        ("nld", "dut"),
        ("zho", "chi"),
        ("ces", "cze"),
        ("ell", "gre"),
        ("ron", "rum"),
        ("de", "ger"),
        ("en", "eng"),
        ("fr", "fre"),
        ("es", "spa"),
        ("it", "ita"),
        ("ja", "jpn"),
        ("ko", "kor"),
        ("ru", "rus"),
        ("pt", "por"),
        ("pl", "pol"),
        ("tr", "tur"),
        ("nl", "dut"),
        ("zh", "chi"),
        ("sv", "swe"),
        ("da", "dan"),
        ("fi", "fin"),
    ];
    let plain = |s: &str| {
        let s = s.to_lowercase();
        let short = s.split(['-', '_']).next().unwrap_or_default().to_owned();
        PAIRS
            .iter()
            .find(|(x, _)| *x == short)
            .map_or(short, |(_, y)| (*y).to_owned())
    };
    let (a, b) = (plain(a), plain(b));
    !a.is_empty() && a != "und" && a == b
}

/// The name hardware detection has for a format.
fn decoder_name(v: &MediaStream) -> Option<&'static str> {
    let deep = v.bit_depth.unwrap_or(8) > 8;
    Some(match (v.codec.as_str(), deep) {
        ("h264", false) => "H.264",
        ("hevc", false) => "HEVC",
        ("hevc", true) => "HEVC 10-bit",
        ("vp9", false) => "VP9",
        ("vp9", true) => "VP9 10-bit",
        ("av1", false) => "AV1",
        ("av1", true) => "AV1 10-bit",
        ("mpeg2video", false) => "MPEG-2",
        _ => return None,
    })
}

fn is_hdr(v: &MediaStream) -> Option<bool> {
    match v.video_range_type.as_str() {
        "" | "Unknown" => None,
        "SDR" => Some(false),
        _ => Some(true),
    }
}

/// Dolby Vision without a layer that other screens understand.
fn only_dolby_vision(v: &MediaStream) -> bool {
    v.video_range_type == "DOVI"
}

/// 2160, 1080 and so on, also for pictures with cut off bars.
fn lines(v: &MediaStream) -> Option<i32> {
    let (w, h) = (v.width?, v.height?);
    (w > 0 && h > 0).then(|| h.max((f64::from(w) * 9.0 / 16.0).round() as i32))
}

pub fn judge(s: &MediaSource, about: &Situation) -> Judged {
    let mut reasons: Vec<Reason> = Vec::new();
    let mut say = |points: i32, text: String| reasons.push(Reason { points, text });
    let mut refused = false;
    let video = s.streams("Video").next();
    let local = s.delivery() == Delivery::File;

    // --- Whether it plays at all ---
    if let Some(v) = video.filter(|v| !v.codec.is_empty() && !about.able.video(&v.codec)) {
        refused = true;
        let codec = v.codec.to_uppercase();
        say(
            -1000,
            tr_with("GStream has no decoder for {codec}.", &[("codec", &codec)]),
        );
    }
    if matches!(s.video_type.as_str(), "Dvd" | "BluRay" | "Iso") {
        refused = true;
        say(
            -1000,
            tr("A disc folder, which only plays after repackaging.").into(),
        );
    }
    let bitrate = s.bitrate.filter(|b| *b > 0);
    let caps = [
        about.limit,
        Some(about.policy.remote_client_bitrate_limit).filter(|l| *l > 0 && local),
    ];
    if let (Some(b), Some(limit)) = (bitrate, caps.into_iter().flatten().min())
        && b > limit
    {
        refused = true;
        let text = tr_with(
            "Needs {need} Mbit/s, more than the limit of {limit}.",
            &[("need", &mbit(b as f64)), ("limit", &mbit(limit as f64))],
        );
        say(-600, text);
    }

    // --- Picture ---
    let gpu = about.hardware.as_ref().and_then(|h| {
        h.gpus
            .iter()
            .find(|g| !about.adapter.is_empty() && g.name == about.adapter)
            .or_else(|| h.gpus.iter().find(|g| g.has_screen))
            .or(h.gpus.first())
    });
    let screen = about.hardware.as_ref().and_then(|h| {
        h.screens
            .iter()
            .map(|s| s.height.min(s.width) as i32)
            .max()
            .filter(|h| *h > 0)
    });
    if let Some(v) = video {
        if let Some(n) = lines(v) {
            let most = match about.choosing.sharpest {
                Sharpest::Any => None,
                Sharpest::Screen => screen,
                Sharpest::Uhd => Some(2160),
                Sharpest::FullHd => Some(1080),
                Sharpest::Hd => Some(720),
            };
            let shown = most.map_or(n, |m| n.min(m));
            // 480 to 2160 lines are 48 to 216 points.
            let points = shown / 10;
            let size = format!("{}×{}", v.width.unwrap_or(0), v.height.unwrap_or(0));
            let values: [(&str, &dyn std::fmt::Display); 1] = [("size", &size)];
            let wasted = most.is_some_and(|m| n > m + m / 8);
            if wasted && about.choosing.sharpest != Sharpest::Screen {
                // The user asked for less, so more is worse than exactly that.
                say(
                    points - 60,
                    tr_with("Sharper than you want: {size}.", &values),
                );
            } else if wasted {
                say(
                    points - 6,
                    tr_with("Sharper than your screen can show: {size}.", &values),
                );
            } else {
                say(points, tr_with("Resolution {size}.", &values));
            }
        }
        if let (Some(gpu), Some(name)) = (gpu, decoder_name(v)) {
            let codec = gpu.codecs.iter().find(|c| c.name == name);
            let uhd = lines(v).unwrap_or(0) > 1440;
            let values: [(&str, &dyn std::fmt::Display); 1] = [("codec", &name)];
            match codec {
                Some(c) if c.uhd || !uhd => {
                    say(30, tr_with("Your graphics card decodes {codec}.", &values));
                }
                _ if uhd => say(
                    -90,
                    tr_with(
                        "The processor has to decode {codec} in 4K, which may stutter.",
                        &values,
                    ),
                ),
                _ => say(
                    -10,
                    tr_with("The processor has to decode {codec}.", &values),
                ),
            }
        }
        let shows = about
            .hardware
            .as_ref()
            .map(|h| about.hdr && h.screens.iter().any(|s| s.hdr));
        match (is_hdr(v), shows) {
            (Some(true), Some(true)) => say(35, tr("HDR, which your screen shows.").into()),
            (Some(true), Some(false)) if only_dolby_vision(v) => {
                say(
                    -50,
                    tr("Dolby Vision only, whose colors may look wrong here.").into(),
                );
            }
            (Some(true), Some(false)) => {
                say(-15, tr("HDR has to be converted for your screen.").into());
            }
            _ => {}
        }
    }

    // --- Sound ---
    let mut sound = s.streams("Audio").peekable();
    if sound.peek().is_some() {
        let tracks: Vec<&MediaStream> = sound.collect();
        let plays = |t: &&&MediaStream| t.codec.is_empty() || about.able.audio(&t.codec);
        if tracks.iter().filter(plays).count() == 0 {
            say(
                -400,
                tr("None of its sound tracks can be played here.").into(),
            );
        }
        if !about.sound.is_empty() {
            let known = tracks
                .iter()
                .any(|t| !matches!(t.language.as_str(), "" | "und"));
            if tracks
                .iter()
                .filter(plays)
                .any(|t| same_language(&t.language, &about.sound))
            {
                say(150, tr("Has sound in your language.").into());
            } else if known {
                say(-100, tr("Has no sound in your language.").into());
            }
        }
        let channels = tracks.iter().filter_map(|t| t.channels).max().unwrap_or(0);
        if channels > 2 && !about.stereo {
            let text = tr_with("Surround sound with {n} channels.", &[("n", &channels)]);
            say(channels.min(8), text);
        }
    }
    let subtitles = s.streams("Subtitle");
    if !about.subtitles.is_empty()
        && subtitles
            .into_iter()
            .any(|t| same_language(&t.language, &about.subtitles))
    {
        say(12, tr("Has subtitles in your language.").into());
    }

    // --- The way here ---
    if let (Some(b), Some(speed)) = (bitrate, about.measured)
        // Room for the peaks of a file.
        && b as f64 * 1.25 > speed
    {
        let text = tr_with(
            "Needs {need} Mbit/s, but the connection managed {speed} lately.",
            &[("need", &mbit(b as f64)), ("speed", &mbit(speed))],
        );
        say(-250, text);
    }
    if let Some(b) = bitrate {
        // Among equals the one that lost least in compression, unless small is what counts.
        let weight = ((b as f64 / 1e6).max(1.0).log2() * 2.5).round() as i32;
        let small = about.choosing.small;
        let values: [(&str, &dyn std::fmt::Display); 1] = [("rate", &mbit(b as f64))];
        let points = if small { -weight * 3 } else { weight };
        say(points, tr_with("{rate} Mbit/s.", &values));
    }
    if video.is_none() && s.streams("Audio").next().is_none() {
        say(
            0,
            tr("The server knows nothing about this file's contents.").into(),
        );
    }

    let points = reasons.iter().map(|r| r.points).sum();
    reasons.sort_by_key(|r| std::cmp::Reverse(r.points.abs()));
    Judged {
        id: s.id.clone(),
        name: s.name.clone(),
        points,
        reasons,
        refused,
    }
}

fn mbit(bits: f64) -> String {
    let m = bits / 1e6;
    if m < 10.0 {
        format!("{m:.1}")
    } else {
        format!("{m:.0}")
    }
}

/// The server's order decides between equals.
pub fn rank(sources: &[MediaSource], about: &Situation) -> Verdict {
    let mut ranked: Vec<Judged> = sources.iter().map(|s| judge(s, about)).collect();
    if about.choosing.automatic {
        ranked.sort_by_key(|j| (j.refused, std::cmp::Reverse(j.points)));
    }
    Verdict { ranked }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{Adapter, Codec, Screen};

    fn video(codec: &str, w: i32, h: i32, bits: i32, range: &str) -> MediaStream {
        MediaStream {
            kind: "Video".into(),
            codec: codec.into(),
            width: Some(w),
            height: Some(h),
            bit_depth: Some(bits),
            video_range_type: range.into(),
            ..Default::default()
        }
    }

    fn sound(codec: &str, language: &str, channels: i32) -> MediaStream {
        MediaStream {
            kind: "Audio".into(),
            codec: codec.into(),
            language: language.into(),
            channels: Some(channels),
            ..Default::default()
        }
    }

    fn file(id: &str, mbit: i64, streams: Vec<MediaStream>) -> MediaSource {
        MediaSource {
            id: id.into(),
            name: id.into(),
            bitrate: Some(mbit * 1_000_000),
            protocol: "File".into(),
            media_streams: streams,
            ..Default::default()
        }
    }

    fn pc(height: u32, hdr: bool, codecs: &[(&'static str, bool)]) -> Situation {
        Situation {
            hdr: true,
            hardware: Some(Hardware {
                gpus: vec![Adapter {
                    has_screen: true,
                    codecs: codecs
                        .iter()
                        .map(|(name, uhd)| Codec { name, uhd: *uhd })
                        .collect(),
                    ..Default::default()
                }],
                screens: vec![Screen {
                    width: height * 16 / 9,
                    height,
                    hdr,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    const ALL: [(&str, bool); 4] = [
        ("H.264", true),
        ("HEVC", true),
        ("HEVC 10-bit", true),
        ("AV1 10-bit", true),
    ];

    fn first(files: &[MediaSource], s: &Situation) -> String {
        rank(files, s).ranked[0].id.clone()
    }

    fn uhd() -> MediaSource {
        file(
            "uhd",
            60,
            vec![
                video("hevc", 3840, 2160, 10, "HDR10"),
                sound("truehd", "eng", 8),
            ],
        )
    }
    fn hd() -> MediaSource {
        file(
            "hd",
            12,
            vec![video("h264", 1920, 1080, 8, "SDR"), sound("aac", "eng", 2)],
        )
    }

    #[test]
    fn the_screen_and_the_decoder_decide() {
        let files = [hd(), uhd()];
        assert_eq!(first(&files, &pc(2160, true, &ALL)), "uhd");
        // A screen that shows neither the lines nor the colors.
        assert_eq!(first(&files, &pc(1080, false, &ALL)), "hd");
        // 4K that only the processor could decode.
        assert_eq!(first(&files, &pc(2160, false, &[("H.264", true)])), "hd");
        // Nothing known about the PC: the better picture.
        assert_eq!(first(&files, &Situation::default()), "uhd");
    }

    #[test]
    fn wishes_and_limits_come_first() {
        let files = [uhd(), hd()];
        let mut s = pc(2160, true, &ALL);
        s.choosing.sharpest = Sharpest::FullHd;
        assert_eq!(first(&files, &s), "hd");
        let mut s = pc(2160, true, &ALL);
        s.measured = Some(30e6);
        assert_eq!(first(&files, &s), "hd");
        s.measured = Some(300e6);
        assert_eq!(first(&files, &s), "uhd");
        s.policy.remote_client_bitrate_limit = 20_000_000;
        let v = rank(&files, &s);
        assert_eq!(v.ranked[0].id, "hd");
        assert!(v.of("uhd").unwrap().refused);
        // The server doesn't apply its limit to what it only hands through.
        let relayed = MediaSource {
            protocol: "Http".into(),
            ..uhd()
        };
        assert!(!judge(&relayed, &s).refused);
    }

    #[test]
    fn language_beats_sharpness() {
        let german = file(
            "german",
            8,
            vec![video("h264", 1920, 1080, 8, "SDR"), sound("aac", "deu", 2)],
        );
        let files = [uhd(), german];
        let mut s = pc(2160, true, &ALL);
        s.sound = "ger".into();
        assert_eq!(first(&files, &s), "german");
        // An unnamed language is no reason against a file.
        let unnamed = file(
            "x",
            60,
            vec![video("hevc", 3840, 2160, 10, "SDR"), sound("aac", "", 2)],
        );
        let judged = judge(&unnamed, &s);
        assert!(judged.reasons.iter().all(|r| r.points > -50), "{judged:?}");
    }

    #[test]
    fn unknown_stays_unknown() {
        let blank = MediaSource {
            id: "blank".into(),
            ..Default::default()
        };
        let j = judge(&blank, &pc(1080, false, &ALL));
        assert_eq!((j.points, j.refused), (0, false));
        assert_eq!(j.reasons.len(), 1);
        // A format nobody measured: no claim about the graphics card.
        let odd = file("odd", 5, vec![video("prores", 1920, 1080, 10, "")]);
        let j = judge(&odd, &pc(1080, false, &ALL));
        assert!(j.reasons.iter().all(|r| !r.text.contains("graphics card")));
        assert!(j.reasons.iter().all(|r| !r.text.contains("HDR")));
    }

    #[test]
    fn what_cant_be_decoded_goes_last_and_stays_listed() {
        let mut s = pc(2160, true, &ALL);
        s.able.video = vec!["h264".into()];
        let v = rank(&[uhd(), hd()], &s);
        assert_eq!(v.ranked[0].id, "hd");
        assert!(v.ranked[1].refused && v.ranked.len() == 2);
    }

    #[test]
    fn the_servers_order_holds_for_equals_and_when_asked_for() {
        let a = hd();
        let b = MediaSource {
            id: "second".into(),
            ..hd()
        };
        assert_eq!(first(&[a.clone(), b.clone()], &pc(1080, false, &ALL)), "hd");
        let mut s = pc(1080, false, &ALL);
        s.choosing.automatic = false;
        assert_eq!(first(&[uhd(), a], &s), "uhd");
        // Small files on request.
        let big = file("big", 40, vec![video("h264", 1920, 1080, 8, "SDR")]);
        let small = file("small", 4, vec![video("h264", 1920, 1080, 8, "SDR")]);
        let mut s = pc(1080, false, &ALL);
        assert_eq!(first(&[small.clone(), big.clone()], &s), "big");
        s.choosing.small = true;
        assert_eq!(first(&[big, small], &s), "small");
    }

    #[test]
    fn languages_have_several_names() {
        for (a, b) in [
            ("ger", "deu"),
            ("de", "ger"),
            ("en-US", "eng"),
            ("FRE", "fra"),
        ] {
            assert!(same_language(a, b), "{a} {b}");
        }
        for (a, b) in [("ger", "eng"), ("", ""), ("und", "und")] {
            assert!(!same_language(a, b), "{a} {b}");
        }
    }

    #[test]
    fn wide_pictures_count_by_their_width() {
        assert_eq!(lines(&video("hevc", 3840, 1600, 10, "")), Some(2160));
        assert_eq!(lines(&video("h264", 1440, 1080, 8, "")), Some(1080));
        assert_eq!(lines(&video("h264", 0, 0, 8, "")), None);
    }
}
