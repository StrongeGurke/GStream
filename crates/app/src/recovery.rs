//! Playback Recovery Assistant: finds out why something doesn't play and what to try next.
//!
//! Every step only changes how this file is played, right now and on this PC. Settings stay as
//! they are, and nothing here can ask the server to convert.

use crate::i18n::{tr, tr_with};
use gstream_api::models::MediaSource;
use gstream_api::{Capabilities, Error, Refusal};
use gstream_player::{Fault, HwDecoder, PlayerOptions, Upscaler};

#[derive(Clone, Debug, PartialEq)]
pub enum Cause {
    Engine(Fault),
    /// The stream ended long before the film does.
    EndedEarly,
    Request(Error),
}

/// Something to try.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// The same again, after a moment.
    Retry,
    Decoder(HwDecoder),
    /// Without upscaler and interpolation.
    PlainPicture,
    /// Without passthrough, exclusive mode and a fixed device.
    PlainSound,
    Audio(i32),
    NoSubtitle,
    Version {
        id: String,
        name: String,
    },
    /// Without the bitrate limit set in GStream.
    Original,
}

impl Step {
    /// What the user reads once it worked.
    pub fn done(&self) -> String {
        match self {
            Self::Retry => tr("The connection was interrupted and has been restored.").into(),
            Self::Decoder(HwDecoder::Software) => {
                tr("Your graphics card couldn't decode this video, so the processor does it now.")
                    .into()
            }
            Self::Decoder(_) => tr("This video now uses a more compatible hardware decoder.").into(),
            Self::PlainPicture => tr("Upscaling and smooth motion are off for this video.").into(),
            Self::PlainSound => tr("Sound now goes through the standard Windows output.").into(),
            Self::Audio(_) => tr("The audio track couldn't be played, so another one is used.").into(),
            Self::NoSubtitle => tr("The subtitle couldn't be loaded and is off.").into(),
            Self::Version { name, .. } if name.is_empty() => {
                tr("Another version of this title is playing.").into()
            }
            Self::Version { name, .. } => tr_with("Another version is playing: {name}.", &[("name", &name)]),
            Self::Original => {
                tr("Your bitrate limit needs conversion on the server, which isn't available. Playing the original.").into()
            }
        }
    }

    /// For the list of attempts.
    pub fn attempt(&self) -> String {
        match self {
            Self::Retry => tr("Connected again").into(),
            Self::Decoder(HwDecoder::Software) => tr("Decoding with the processor").into(),
            Self::Decoder(_) => tr("Another hardware decoder").into(),
            Self::PlainPicture => tr("Without picture enhancements").into(),
            Self::PlainSound => tr("Standard audio output").into(),
            Self::Audio(_) => tr("Another audio track").into(),
            Self::NoSubtitle => tr("Without subtitles").into(),
            Self::Version { name, .. } => tr_with("Version {name}", &[("name", &name)])
                .trim_end()
                .to_owned(),
            Self::Original => tr("Original quality").into(),
        }
    }
}

/// Changes for the current title only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overrides {
    decoder: Option<HwDecoder>,
    plain_picture: bool,
    plain_sound: bool,
    pub original: bool,
}

impl Overrides {
    pub fn add(&mut self, step: &Step) {
        match step {
            Step::Decoder(d) => self.decoder = Some(*d),
            Step::PlainPicture => self.plain_picture = true,
            Step::PlainSound => self.plain_sound = true,
            Step::Original => self.original = true,
            _ => {}
        }
    }

    pub fn apply(&self, o: &PlayerOptions) -> PlayerOptions {
        let mut o = o.clone();
        if let Some(d) = self.decoder {
            o.decoder = d;
        }
        if self.plain_picture {
            o.upscaler = Upscaler::Off;
            o.smooth_motion = false;
        }
        if self.plain_sound {
            o.passthrough = false;
            o.exclusive = false;
            o.audio_device = "auto".into();
        }
        o
    }
}

/// Everything a decision depends on.
pub struct Situation<'a> {
    pub options: &'a PlayerOptions,
    pub capabilities: &'a Capabilities,
    pub source: &'a MediaSource,
    pub versions: &'a [MediaSource],
    pub audio: Option<i32>,
    /// A television channel instead of a file.
    pub live: bool,
}

/// Shown when nothing helped.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub why: String,
    pub advice: String,
    pub tried: Vec<String>,
    /// The server has nothing to play at all, so asking for the title is what is left.
    pub missing: bool,
}

#[derive(Default)]
pub struct Assistant {
    pub tried: Vec<Step>,
    /// Applied but not proven yet.
    pub pending: Option<Step>,
    pub overrides: Overrides,
}

impl Assistant {
    /// Playback went well for a while, so another interruption deserves new attempts.
    pub fn stable(&mut self) {
        self.tried.retain(|s| *s != Step::Retry);
    }

    fn retries(&self) -> usize {
        self.tried.iter().filter(|s| **s == Step::Retry).count()
    }

    /// The next thing worth trying, or `None` when it's time to be honest.
    pub fn next(&mut self, cause: &Cause, s: &Situation) -> Option<Step> {
        let step = self
            .candidates(cause, s)
            .into_iter()
            .find(|c| (*c == Step::Retry && self.retries() < 3) || !self.tried.contains(c))?;
        self.overrides.add(&step);
        self.tried.push(step.clone());
        self.pending = Some(step.clone());
        Some(step)
    }

    fn candidates(&self, cause: &Cause, s: &Situation) -> Vec<Step> {
        let mut out = Vec::new();
        let decodable = s
            .source
            .streams("Video")
            .next()
            .is_none_or(|v| s.capabilities.video(&v.codec));
        let picture = |out: &mut Vec<Step>| {
            if !decodable {
                return;
            }
            if !matches!(s.options.decoder, HwDecoder::Software | HwDecoder::Copy) {
                out.push(Step::Decoder(HwDecoder::Copy));
            }
            if s.options.upscaler != Upscaler::Off || s.options.smooth_motion {
                out.push(Step::PlainPicture);
            }
            if s.options.decoder != HwDecoder::Software {
                out.push(Step::Decoder(HwDecoder::Software));
            }
        };
        let special_sound =
            s.options.passthrough || s.options.exclusive || s.options.audio_device != "auto";
        match cause {
            Cause::Engine(Fault::VideoDecoder | Fault::VideoOutput) => picture(&mut out),
            Cause::Engine(Fault::Nothing | Fault::Other) => {
                picture(&mut out);
                if special_sound {
                    out.push(Step::PlainSound);
                }
            }
            Cause::Engine(Fault::AudioOutput) => {
                if special_sound {
                    out.push(Step::PlainSound);
                }
                // A film without sound is better than none, so no other version here.
                return out;
            }
            Cause::Engine(Fault::AudioDecoder) => {
                if s.options.passthrough {
                    out.push(Step::PlainSound);
                }
                out.extend(other_audio(s).map(Step::Audio));
                if s.source.streams("Audio").count() > 1 {
                    return out;
                }
            }
            Cause::Engine(Fault::Subtitle) => return vec![Step::NoSubtitle],
            // Nothing else depends on it.
            Cause::Engine(Fault::SecondSubtitle) => return out,
            Cause::Engine(Fault::Http(404 | 410) | Fault::Format) => {}
            Cause::Engine(Fault::Http(401 | 403)) => {
                if self.retries() == 0 {
                    out.push(Step::Retry);
                }
            }
            Cause::Engine(Fault::Http(_) | Fault::Connection) | Cause::EndedEarly => {
                if self.retries() < 3 {
                    out.push(Step::Retry);
                }
            }
            Cause::Request(Error::Refused(Refusal::LocalBitrate(_))) => {
                return vec![Step::Original];
            }
            Cause::Request(Error::Refused(
                Refusal::NotAllowed | Refusal::TooManyStreams | Refusal::Nothing | Refusal::Other,
            )) => return out,
            Cause::Request(Error::Refused(_)) => {}
            Cause::Request(Error::Unreachable | Error::Timeout | Error::Server(_)) => {
                if self.retries() < 2 {
                    out.push(Step::Retry);
                }
                return out;
            }
            Cause::Request(_) => return out,
        }
        // Another file of the same title, best match first: decodable and smaller is safer.
        let mut others: Vec<&MediaSource> = s
            .versions
            .iter()
            .filter(|v| v.id != s.source.id)
            .filter(|v| {
                v.streams("Video")
                    .next()
                    .is_none_or(|x| s.capabilities.video(&x.codec))
            })
            .collect();
        others.sort_by_key(|v| std::cmp::Reverse(v.bitrate.unwrap_or(0)));
        out.extend(others.into_iter().map(|v| Step::Version {
            id: v.id.clone(),
            name: v.name.clone(),
        }));
        out
    }

    /// Explains what can't be fixed from here.
    pub fn failure(&self, cause: &Cause, s: &Situation) -> Failure {
        let codec = s
            .source
            .streams("Video")
            .next()
            .map_or(String::new(), |v| v.codec.to_uppercase());
        let (why, advice): (String, &str) = match cause {
            // Jellyfin hides the tuner's own answer behind a plain error 500.
            Cause::Request(Error::Server(_) | Error::NotFound)
            | Cause::Engine(Fault::Http(_) | Fault::Format | Fault::Nothing)
                if s.live =>
            {
                (
                    tr("The tuner delivers no picture for this channel.").into(),
                    tr(
                        "Either there is no signal, the channel is encrypted, or all tuners are in use by recordings and other viewers. Other channels may work.",
                    ),
                )
            }
            Cause::EndedEarly | Cause::Engine(Fault::Connection) if s.live => (
                tr("The broadcast broke off.").into(),
                tr(
                    "The signal may be weak, or a recording took over the tuner. Try again in a moment.",
                ),
            ),
            Cause::Engine(Fault::Http(401 | 403)) => (
                tr("The server refused access to the file.").into(),
                tr(
                    "Sign in again. If that doesn't help, your account may lack the permission to play media.",
                ),
            ),
            Cause::Engine(Fault::Http(404 | 410)) => (
                tr("The server knows this title, but its file is gone.").into(),
                tr(
                    "The file was moved or its link has expired. The server's owner can check the storage or scan the library again.",
                ),
            ),
            Cause::Engine(Fault::Http(code)) => (
                tr_with(
                    "The server couldn't deliver the file (error {code}).",
                    &[("code", &code)],
                ),
                tr(
                    "Remote storage behind the server may be busy or unavailable. Try again in a few minutes.",
                ),
            ),
            Cause::Engine(Fault::Connection) => (
                tr("The connection to the file broke off.").into(),
                tr(
                    "Check your network. For remote files the server has to reach their storage as well.",
                ),
            ),
            Cause::EndedEarly => (
                tr("The stream keeps ending too early.").into(),
                tr(
                    "The file is incomplete, or its storage cuts the connection. Another version may work.",
                ),
            ),
            Cause::Engine(Fault::Format) => (
                tr("This isn't a readable media file.").into(),
                tr("The file is damaged or incomplete, so converting it wouldn't help either."),
            ),
            Cause::Engine(Fault::VideoDecoder | Fault::Nothing) => (
                if codec.is_empty() {
                    tr("None of the decoders on this PC can play this video.").into()
                } else {
                    tr_with(
                        "None of the decoders on this PC can play this {codec} video.",
                        &[("codec", &codec)],
                    )
                },
                tr("Playing it takes another version of the file or conversion on the server."),
            ),
            Cause::Engine(Fault::VideoOutput) => (
                tr("The video output couldn't be started.").into(),
                tr("Update the graphics driver, or pick another graphics card in Settings."),
            ),
            Cause::Engine(_) => (
                tr("The player stopped unexpectedly.").into(),
                tr("Try again. If it keeps happening, create a diagnostic report in Settings."),
            ),
            Cause::Request(Error::Refused(r)) => (
                r.to_string(),
                match r {
                    Refusal::ServerBitrate(_) => tr(
                        "Only the server's owner can change this limit. On the same network as the server it doesn't apply.",
                    ),
                    Refusal::Disc | Refusal::Manifest => tr(
                        "Your account isn't allowed to have files repackaged, or it is turned off in Settings. A plain file (MKV or MP4) would play directly.",
                    ),
                    Refusal::ForcedConversion => tr(
                        "The server's owner can turn off “Force transcoding of remote media sources” for your account.",
                    ),
                    Refusal::Codec(_) => tr(
                        "Playing it takes another version of the file or conversion on the server.",
                    ),
                    Refusal::TooManyStreams => tr("Stop playback on another device first."),
                    Refusal::Nothing => tr("There may be no source for it yet. Try again later."),
                    _ => tr("The server's owner can check your account's permissions."),
                },
            ),
            Cause::Request(e) => (
                crate::i18n::error(e),
                tr("Check the connection and try again."),
            ),
        };
        let mut tried: Vec<String> = Vec::new();
        for t in self.tried.iter().map(Step::attempt) {
            if !tried.contains(&t) {
                tried.push(t);
            }
        }
        Failure {
            why,
            advice: advice.into(),
            tried,
            missing: matches!(cause, Cause::Request(Error::Refused(Refusal::Nothing))),
        }
    }
}

/// Other tracks the engine can decode, same language first.
fn other_audio(s: &Situation) -> impl Iterator<Item = i32> {
    let current = s
        .source
        .streams("Audio")
        .find(|a| Some(a.index) == s.audio)
        .map(|a| a.language.clone())
        .unwrap_or_default();
    let mut tracks: Vec<(bool, i32)> = s
        .source
        .streams("Audio")
        .filter(|a| Some(a.index) != s.audio && s.capabilities.audio(&a.codec))
        .map(|a| (a.language != current, a.index))
        .collect();
    tracks.sort_unstable();
    tracks.into_iter().map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::MediaStream;

    fn stream(kind: &str, index: i32, codec: &str, language: &str) -> MediaStream {
        MediaStream {
            kind: kind.into(),
            index,
            codec: codec.into(),
            language: language.into(),
            ..Default::default()
        }
    }

    fn source(id: &str, codec: &str) -> MediaSource {
        MediaSource {
            id: id.into(),
            name: id.to_uppercase(),
            media_streams: vec![
                stream("Video", 0, codec, ""),
                stream("Audio", 1, "truehd", "eng"),
                stream("Audio", 2, "aac", "deu"),
                stream("Audio", 3, "ac3", "eng"),
                stream("Audio", 4, "ac4", "eng"),
            ],
            ..Default::default()
        }
    }

    /// Follows the assistant until it gives up.
    fn run(cause: &Cause, o: &PlayerOptions, versions: &[MediaSource]) -> (Vec<Step>, Failure) {
        let caps = Capabilities {
            video: vec!["h264".into(), "hevc".into()],
            audio: vec!["truehd".into(), "aac".into(), "ac3".into()],
            containers: Vec::new(),
        };
        let mut a = Assistant::default();
        let mut steps = Vec::new();
        loop {
            let options = a.overrides.apply(o);
            let s = Situation {
                options: &options,
                capabilities: &caps,
                source: &versions[0],
                versions,
                audio: Some(1),
                live: false,
            };
            match a.next(cause, &s) {
                Some(x) => steps.push(x),
                None => return (steps, a.failure(cause, &s)),
            }
            assert!(steps.len() < 20, "never ends: {steps:?}");
        }
    }

    #[test]
    fn decoder_problems_end_at_the_processor_then_another_version() {
        let versions = [source("a", "hevc"), source("b", "h264"), source("c", "vvc")];
        let o = PlayerOptions {
            upscaler: Upscaler::Nvidia,
            ..Default::default()
        };
        let (steps, failure) = run(&Cause::Engine(Fault::VideoDecoder), &o, &versions);
        assert_eq!(
            steps,
            [
                Step::Decoder(HwDecoder::Copy),
                Step::PlainPicture,
                Step::Decoder(HwDecoder::Software),
                Step::Version {
                    id: "b".into(),
                    name: "B".into()
                },
            ]
        );
        assert!(failure.why.contains("HEVC") && failure.tried.len() == 4);
        // The user's own settings are untouched.
        assert_eq!(o.upscaler, Upscaler::Nvidia);
    }

    #[test]
    fn channels_without_signal_blame_the_tuner() {
        let s = Situation {
            options: &PlayerOptions::default(),
            capabilities: &Capabilities::default(),
            source: &MediaSource::default(),
            versions: &[],
            audio: None,
            live: true,
        };
        let cause = Cause::Request(Error::Server(500));
        let mut a = Assistant::default();
        while a.next(&cause, &s).is_some() {}
        assert!(a.failure(&cause, &s).why.contains("tuner"));
        let film = Situation { live: false, ..s };
        assert!(!a.failure(&cause, &film).why.contains("tuner"));
    }

    #[test]
    fn unsupported_formats_skip_pointless_decoders() {
        let versions = [source("c", "vvc"), source("b", "h264")];
        let (steps, _) = run(
            &Cause::Engine(Fault::VideoDecoder),
            &PlayerOptions::default(),
            &versions,
        );
        assert!(matches!(&steps[..], [Step::Version { id, .. }] if id == "b"));
    }

    #[test]
    fn sound_problems_pick_a_track_of_the_same_language() {
        let (steps, _) = run(
            &Cause::Engine(Fault::AudioDecoder),
            &PlayerOptions::default(),
            &[source("a", "hevc")],
        );
        assert_eq!(steps, [Step::Audio(3), Step::Audio(2)]);
        let o = PlayerOptions {
            passthrough: true,
            ..Default::default()
        };
        let (steps, _) = run(
            &Cause::Engine(Fault::AudioOutput),
            &o,
            &[source("a", "hevc")],
        );
        assert_eq!(steps, [Step::PlainSound]);
    }

    #[test]
    fn connections_are_retried_a_few_times() {
        for cause in [
            Cause::Engine(Fault::Connection),
            Cause::Engine(Fault::Http(503)),
            Cause::EndedEarly,
        ] {
            let (steps, failure) = run(&cause, &PlayerOptions::default(), &[source("a", "h264")]);
            assert_eq!(steps, vec![Step::Retry; 3]);
            assert_eq!(failure.tried.len(), 1);
        }
        let (steps, _) = run(
            &Cause::Engine(Fault::Http(404)),
            &PlayerOptions::default(),
            &[source("a", "h264")],
        );
        assert!(steps.is_empty());
    }

    #[test]
    fn refusals_are_explained_not_worked_around() {
        let refused = |r| Cause::Request(Error::Refused(r));
        let o = PlayerOptions::default();
        let (steps, _) = run(
            &refused(Refusal::LocalBitrate(1)),
            &o,
            &[source("a", "h264")],
        );
        assert_eq!(steps, [Step::Original]);
        for r in [Refusal::NotAllowed, Refusal::TooManyStreams] {
            let versions = [source("a", "h264"), source("b", "h264")];
            assert!(run(&refused(r), &o, &versions).0.is_empty());
        }
        let (steps, failure) = run(
            &refused(Refusal::ServerBitrate(Some(8_000_000))),
            &o,
            &[source("a", "h264")],
        );
        assert!(steps.is_empty() && failure.why.contains("8.0 Mbit/s"));
    }
}
