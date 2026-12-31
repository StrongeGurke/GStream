//! Everything between "play this queue" and the media engine: stream negotiation, track
//! mapping, progress reports, segments and queue handling. `tracks` has sound and subtitle tracks,
//! `ahead` what makes one song follow the other without a gap.

mod ahead;
mod tracks;

pub use ahead::{LONGEST as LONGEST_FADE, can_fade};
pub use tracks::subtitle_name;

use crate::i18n::{tr, tr_with};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use gstream_api::ItemQuery;
use gstream_api::models::{Item, Kind, Lyrics, Segment};
use gstream_api::models::{MediaSource, UserPolicy};
use gstream_api::net::USER_AGENT;
use gstream_api::{
    Client, Conversion, Error, PlayMethod, PlaybackReport, PlaybackRequest, Stream, from_ticks,
};
use gstream_player::host::HostWindow;
use gstream_player::{EndReason, Event, Fault, LoadRequest, Player, PlayerOptions, State};

use crate::config::{Config, SkipMode};
use crate::recovery::{Assistant, Cause, Failure, Situation, Step};
use crate::resolve::Queue;
use crate::source::Verdict;
use crate::task::{Load, Rt};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// The item being played (or opened).
#[derive(Default)]
pub struct Current {
    pub item: Item,
    pub stream: Stream,
    /// Jellyfin stream indices; `None` for subtitles means off.
    pub audio: Option<i32>,
    pub sub: Option<i32>,
    /// Shown at the top in addition.
    pub second_sub: Option<i32>,
    /// Section that repeats: start, and end once it's set.
    pub section: Option<(f64, Option<f64>)>,
    /// Full item with chapters, trickplay and all versions.
    pub detail: Load<Item>,
    pub segments: Load<Vec<Segment>>,
    pub lyrics: Load<Lyrics>,
    /// How the files of the title compare, if it has several.
    pub verdict: Verdict,
    /// The user picked this file.
    pub picked: bool,
    /// Loaded into the engine, not just negotiating.
    pub loaded: bool,
    started: bool,
    start: f64,
    skipped: Vec<i64>,
    assistant: Assistant,
    /// Position of the last interruption.
    broke_at: f64,
    /// The audio stream the engine was told to start with.
    opened_with: Option<i32>,
}

impl Current {
    pub fn is_audio(&self) -> bool {
        self.item.is_audio()
    }

    /// All files of this title, as far as they are known.
    pub fn versions(&self) -> &[MediaSource] {
        match self.detail.ready() {
            Some(d) if !d.media_sources.is_empty() => &d.media_sources,
            _ => &self.item.media_sources,
        }
    }

    fn active_segment(&self, position: f64) -> Option<&Segment> {
        self.segments.ready()?.iter().find(|s| {
            let (a, b) = (from_ticks(s.start_ticks), from_ticks(s.end_ticks));
            position >= a && position < b - 1.0
        })
    }
}

/// When to stop for the night.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sleep {
    At(Instant),
    /// After this title.
    End,
}

pub enum Notice {
    Error(String),
    Info(String),
    /// Playback is over and the player should close.
    Closed,
    /// Watched state on the server probably changed.
    Progressed,
    /// An item played to its end inside a SyncPlay group.
    Ended,
    /// The engine is ready to go; SyncPlay waits for this.
    Loaded,
}

/// So many episodes follow each other by themselves before the next one waits.
const STILL_WATCHING: u32 = 3;

fn waits_for_somebody(unattended: u32) -> bool {
    unattended >= STILL_WATCHING
}

/// Songs left in the queue at which "Shuffle all" draws again, and how long it waits after that.
const DRAW_AT: usize = 10;
const DRAW_REST: Duration = Duration::from_secs(30);
/// A song doesn't come back while it is among this many of the last ones.
const REMEMBERED: usize = 300;

/// What of a new draw goes into the queue: nothing that was among the last songs. A library that
/// is too small for that starts over.
fn drawn_songs(queue: &[Item], found: Vec<Item>) -> Vec<Item> {
    let recent = &queue[queue.len().saturating_sub(REMEMBERED)..];
    let fresh: Vec<Item> = found
        .iter()
        .filter(|i| recent.iter().all(|q| q.id != i.id))
        .cloned()
        .collect();
    if fresh.is_empty() { found } else { fresh }
}

pub struct Playback {
    rt: Rt,
    hwnd: *mut c_void,
    player: Option<Player>,
    pub host: Option<HostWindow>,
    pub queue: Vec<Item>,
    pub index: usize,
    unshuffled: Option<Vec<Item>>,
    pub repeat: Repeat,
    pub current: Option<Current>,
    opening: Load<(Stream, Verdict)>,
    /// Preferences of the user's Jellyfin profile: language of sound and of subtitles.
    pub languages: (String, String),
    /// Best speed of the last title from this server, in bits per second.
    measured: Option<f64>,
    /// The engine was given the file again while handling its events.
    restarted: bool,
    /// There is no way to the server right now; goes on at `Current::start` once there is.
    pub waiting: bool,
    loading_since: Option<Instant>,
    /// It was paused when the route changed.
    stay_paused: bool,
    /// Negotiate again at this time.
    retry_at: Option<Instant>,
    /// Set when the title can't be played, until the user decides what to do.
    pub failure: Option<Failure>,
    /// What the server allows the signed-in user.
    pub policy: UserPolicy,
    pub state: State,
    /// Overrides the configured limit until playback ends.
    pub bitrate: Option<Option<i64>>,
    pub speed: f64,
    pub hold: bool,
    /// Episodes that followed each other since somebody last did something.
    unattended: u32,
    pub sleep: Option<Sleep>,
    /// More like the last song of the queue, and for which song.
    more: Load<Vec<Item>>,
    more_for: String,
    /// What "Shuffle all" draws from, so that the queue never runs out.
    endless: Option<ItemQuery>,
    /// When it was last asked for more, so that a server that fails isn't asked every frame.
    drawn: Option<Instant>,
    picture: Load<()>,
    ahead: ahead::Ahead,
    /// Series and language of the second subtitles.
    second_language: Option<(String, String)>,
    /// Entry id in a SyncPlay group.
    pub playlist_item: Option<String>,
    /// Set while in a SyncPlay group: user commands then go to the group, which answers with a
    /// schedule for everybody, us included.
    pub group: Option<Client>,
    /// Codec and decoder of the last video, for the settings.
    pub decoder: Option<String>,
    /// What the engine was started with.
    adapter: String,
    last_report: Instant,
    /// The engine is kept for a moment, then its memory is worth more.
    idle_since: Option<Instant>,
    last_paused: bool,
    notices: Vec<Notice>,
}

impl Playback {
    pub fn new(rt: Rt, hwnd: *mut c_void) -> Self {
        Self {
            rt,
            hwnd,
            player: None,
            host: None,
            queue: Vec::new(),
            index: 0,
            unshuffled: None,
            repeat: Repeat::Off,
            current: None,
            opening: Load::Idle,
            languages: Default::default(),
            measured: None,
            restarted: false,
            waiting: false,
            loading_since: None,
            stay_paused: false,
            retry_at: None,
            failure: None,
            policy: UserPolicy::default(),
            state: State::default(),
            bitrate: None,
            speed: 1.0,
            hold: false,
            unattended: 0,
            sleep: None,
            more: Load::Idle,
            more_for: String::new(),
            endless: None,
            drawn: None,
            picture: Load::Idle,
            ahead: Default::default(),
            second_language: None,
            playlist_item: None,
            group: None,
            decoder: None,
            adapter: String::new(),
            last_report: Instant::now(),
            idle_since: None,
            last_paused: false,
            notices: Vec::new(),
        }
    }

    pub fn is_video(&self) -> bool {
        self.current.as_ref().is_some_and(|c| !c.is_audio())
    }

    pub fn is_audio(&self) -> bool {
        self.current.as_ref().is_some_and(Current::is_audio)
    }

    pub fn is_shuffled(&self) -> bool {
        self.unshuffled.is_some()
    }

    pub fn duration(&self) -> f64 {
        let Some(c) = &self.current else { return 0.0 };
        // Transcodes report a growing duration, so the library's runtime wins there.
        if c.item.run_time_ticks > 0
            && (c.stream.method != PlayMethod::DirectPlay || self.state.duration <= 0.0)
        {
            c.item.runtime()
        } else {
            self.state.duration
        }
    }

    pub fn can_seek(&self) -> bool {
        self.current.as_ref().is_some_and(|c| !c.stream.live) && self.duration() > 0.0
    }

    // --- Starting and stopping ---

    /// Plays `q`, the first draw of `from`, and goes on drawing from it for as long as it plays.
    pub fn play_endless(&mut self, client: &Client, cfg: &Config, q: Queue, from: ItemQuery) {
        self.play(client, cfg, q);
        self.endless = Some(from);
    }

    /// Somebody did something: they are still there.
    pub fn attended(&mut self) {
        self.unattended = 0;
    }

    pub fn play(&mut self, client: &Client, cfg: &Config, q: Queue) {
        self.unattended = 0;
        self.endless = None;
        self.drawn = None;
        self.more = Load::Idle;
        self.unshuffled = None;
        self.bitrate = None;
        self.queue = q.items;
        self.open(client, cfg, q.index, q.start);
    }

    pub fn open(&mut self, client: &Client, cfg: &Config, index: usize, start: f64) {
        let Some(item) = self.queue.get(index).cloned() else {
            return;
        };
        self.report_stop(client);
        self.leave_ahead();
        self.index = index;
        for (name, value) in [
            ("ab-loop-a", "no"),
            ("ab-loop-b", "no"),
            ("secondary-sid", "no"),
        ] {
            self.set_property(name, value);
        }
        let mut c = self.current_for(client, &item, start);
        if let Some(id) = &item.picked {
            c.stream.source.id.clone_from(id);
            c.picked = true;
        }
        self.current = Some(c);
        self.negotiate(client, cfg, start);
    }

    /// An entry of the queue with everything about it on its way.
    fn current_for(&self, client: &Client, item: &Item, start: f64) -> Current {
        let mut c = Current {
            start,
            ..Default::default()
        };
        let (cl, id) = (client.clone(), item.id.clone());
        c.detail = self.rt.load(async move { cl.item(&id).await });
        if item.is_audio() {
            let (cl, id) = (client.clone(), item.id.clone());
            c.lyrics = self.rt.load(async move { cl.lyrics(&id).await });
        } else if !item.is_live_channel() {
            let (cl, id) = (client.clone(), item.id.clone());
            c.segments = self.rt.load(async move { cl.segments(&id).await });
        }
        c.item = item.clone();
        c
    }

    /// Conversion the user wants and may use. Picking a lower quality is asking for it.
    pub fn conversion(&self, cfg: &Config) -> Conversion {
        let wish = cfg.account().map(|a| a.conversion).unwrap_or_default();
        let audio = self.is_audio();
        let may = if audio {
            self.policy.enable_audio_playback_transcoding
        } else {
            self.policy.enable_video_playback_transcoding
        };
        Conversion {
            remux: wish.remux && (self.policy.enable_playback_remuxing || may),
            transcode: may && (wish.transcode || self.max_bitrate(cfg).is_some()),
        }
    }

    fn max_bitrate(&self, cfg: &Config) -> Option<i64> {
        let original = |c: &Current| c.assistant.overrides.original;
        if self.current.as_ref().is_some_and(original) {
            return None;
        }
        self.bitrate.unwrap_or(cfg.max_bitrate)
    }

    /// Asks the server for a stream of the current item.
    fn negotiate(&mut self, client: &Client, cfg: &Config, start: f64) {
        let (max_bitrate, conversion) = (self.max_bitrate(cfg), self.conversion(cfg));
        let policy = self.policy.clone();
        self.retry_at = None;
        self.failure = None;
        self.waiting = false;
        let Some(c) = &mut self.current else { return };
        c.loaded = false;
        c.start = start;
        let mut request = PlaybackRequest {
            item: c.item.id.clone(),
            audio: c.is_audio(),
            source: (!c.stream.source.id.is_empty()).then(|| c.stream.source.id.clone()),
            start,
            max_bitrate,
            audio_stream: c.audio,
            // -1 tells the server that subtitles are off on purpose.
            subtitle_stream: if c.started {
                Some(c.sub.unwrap_or(-1))
            } else {
                None
            },
            allow_hevc: cfg.allow_hevc,
            conversion,
            policy,
            ..Default::default()
        };
        let mut about = crate::source::Situation {
            choosing: cfg.choosing.clone(),
            adapter: cfg.player.adapter.clone(),
            hdr: cfg.player.hdr,
            stereo: cfg.player.stereo,
            sound: self.languages.0.clone(),
            subtitles: self.languages.1.clone(),
            policy: request.policy.clone(),
            limit: max_bitrate,
            measured: self.measured,
            ..Default::default()
        };
        let client = client.clone();
        self.state = State {
            buffering: true,
            position: start,
            volume: self.state.volume,
            muted: self.state.muted,
            ..State::default()
        };
        self.opening = self.rt.load(async move {
            // Asks the engine only once, but that takes a moment.
            request.capabilities = tokio::task::spawn_blocking(crate::caps::capabilities)
                .await
                .unwrap_or_default();
            let info = client.playback_info(&request, true).await?;
            let mut verdict = Verdict::default();
            if !request.audio && info.media_sources.len() > 1 {
                about.able = request.capabilities.clone();
                about.hardware = tokio::task::spawn_blocking(crate::hardware::recent)
                    .await
                    .ok();
                verdict = crate::source::rank(&info.media_sources, &about);
                // What was picked by hand, or plays already, stays.
                if request.source.is_none() && about.choosing.automatic {
                    let best = verdict.ranked.first().filter(|j| !j.refused);
                    request.source = best.map(|j| j.id.clone());
                }
            }
            let stream = client.pick_stream(&request, info).map_err(Error::Refused)?;
            Ok((stream, verdict))
        });
    }

    /// Restarts the stream at the current position, e.g. for another quality or version.
    pub fn reopen(&mut self, client: &Client, cfg: &Config, source: Option<String>) {
        let position = self.state.position;
        self.report_stop(client);
        if let Some(c) = &mut self.current
            && let Some(id) = source
        {
            c.stream.source.id = id;
            c.picked = true;
            (c.audio, c.sub, c.started) = (None, None, false);
        }
        self.negotiate(client, cfg, position);
    }

    /// Leaves the choice between the files to GStream again.
    pub fn choose_version(&mut self, client: &Client, cfg: &Config) {
        let position = self.state.position;
        self.report_stop(client);
        if let Some(c) = &mut self.current {
            c.stream.source.id.clear();
            c.picked = false;
            (c.audio, c.sub, c.started) = (None, None, false);
        }
        self.negotiate(client, cfg, position);
    }

    /// The network route has changed. The engine ends, and with it every connection it had; then
    /// playback goes on at the same position, or waits until there is a way again.
    pub fn rerouted(&mut self, client: &Client, cfg: &Config) {
        self.ahead = Default::default();
        self.measured = None;
        self.player = None;
        self.host = None;
        let Some(c) = &mut self.current else { return };
        if self.failure.is_some() {
            return;
        }
        if c.loaded {
            c.start = self.state.position;
            self.stay_paused = self.state.paused;
        }
        c.loaded = false;
        let start = c.start;
        self.opening = Load::Idle;
        self.retry_at = None;
        if gstream_api::net::route() == gstream_api::net::Route::Closed {
            self.wait_for_route(start);
        } else {
            self.negotiate(client, cfg, start);
        }
    }

    fn wait_for_route(&mut self, position: f64) {
        self.waiting = true;
        self.state = State {
            buffering: true,
            position,
            volume: self.state.volume,
            muted: self.state.muted,
            ..State::default()
        };
    }

    pub fn stop(&mut self, client: &Client) {
        self.report_stop(client);
        if let Some(p) = &self.player {
            p.stop();
        }
        self.leave_ahead();
        if let Some(h) = &mut self.host {
            h.set_visible(false);
        }
        self.current = None;
        self.failure = None;
        self.waiting = false;
        self.stay_paused = false;
        self.retry_at = None;
        self.opening = Load::Idle;
        self.state = State::default();
        self.speed = 1.0;
        self.hold = false;
        self.playlist_item = None;
        self.queue.clear();
        self.unshuffled = None;
        self.endless = None;
        keep_awake(false);
        self.notices.push(Notice::Closed);
    }

    /// The user's options with the changes the assistant made for this title.
    fn options(&self, cfg: &Config) -> PlayerOptions {
        self.current.as_ref().map_or_else(
            || cfg.player.clone(),
            |c| c.assistant.overrides.apply(&cfg.player),
        )
    }

    /// The picture of the player, for the interface to draw.
    #[cfg(not(windows))]
    pub fn video_output(&self) -> Option<gstream_player::VideoOutput> {
        self.player.as_ref()?.video_output()
    }

    fn load(&mut self, client: &Client, cfg: &Config, stream: Stream) {
        let options = self.options(cfg);
        // A player that was made for a song has no window.
        if self.host.is_none() && self.is_video() {
            self.player = None;
        }
        if self.player.is_none() {
            self.host = HostWindow::new(self.hwnd);
            let ctx = self.rt.ctx.clone();
            match Player::new(
                self.host.as_ref().map(HostWindow::wid),
                &options,
                USER_AGENT,
                move || ctx.request_repaint(),
            ) {
                Ok(p) => {
                    self.adapter.clone_from(&cfg.player.adapter);
                    p.set_volume(cfg.volume);
                    self.player = Some(p);
                }
                Err(e) => {
                    log::warn!("the player couldn't be started: {e}");
                    self.notices.push(Notice::Error(e.to_string()));
                    self.stop(client);
                    return;
                }
            }
        }
        let (Some(p), Some(c)) = (&mut self.player, &mut self.current) else {
            return;
        };
        p.apply(&options);
        if c.audio.is_none() {
            c.audio = stream.source.default_audio_stream_index;
        }
        if !c.started {
            c.sub = stream
                .source
                .default_subtitle_stream_index
                .filter(|i| *i >= 0);
        }
        log::info!(
            "playing: {}, {}, container {}{}",
            stream.method.label(),
            stream.delivery.label(),
            stream.source.container,
            if stream.unconfirmed {
                ", although the server has doubts"
            } else {
                ""
            }
        );
        if !stream.reasons.is_empty() {
            log::info!(
                "the server converts because of {}",
                stream.reasons.join(", ")
            );
        }
        // Known in advance, so that no other track is opened first. A broken one must be tried only
        // once, or its second failure would be blamed on the replacement.
        let first = c
            .audio
            .filter(|_| stream.method == PlayMethod::DirectPlay && !stream.live)
            .and_then(|a| tracks::nth_embedded(&stream.source.media_streams, "Audio", a));
        c.opened_with = first.and(c.audio);
        self.loading_since = Some(Instant::now());
        let (url, proxy) = crate::tor::media(&self.rt, client, &stream.url);
        p.load(&LoadRequest {
            url,
            start: if stream.live { 0.0 } else { c.start },
            // The relay adds it on its own, and only for the server.
            authorization: proxy.is_none().then(|| client.authorization()),
            proxy,
            audio_only: c.is_audio(),
            audio: first.map(|n| n as i64 + 1),
            paused: self.hold | std::mem::take(&mut self.stay_paused),
            // Nobody misses a frame when a film goes on after days, but they do in the middle.
            precise: c.started || c.is_audio() || self.group.is_some(),
        });
        if (self.speed - 1.0).abs() > 0.01 {
            p.set_speed(self.speed);
        }
        let video = !c.is_audio();
        c.stream = stream;
        keep_awake(video);
    }

    // --- Per frame ---

    /// Shuts the engine down after a while without playback. Returns when to look again.
    pub fn rest(&mut self) -> Option<Duration> {
        const KEEP: Duration = Duration::from_secs(30);
        if self.player.is_none() || self.current.is_some() {
            self.idle_since = None;
            return None;
        }
        let left = KEEP.checked_sub(self.idle_since.get_or_insert_with(Instant::now).elapsed());
        if left.is_none() {
            self.player = None;
            self.host = None;
            self.idle_since = None;
        }
        left
    }

    pub fn tick(&mut self, client: &Client, cfg: &mut Config) -> Vec<Notice> {
        match self.opening.take() {
            Some(Ok((stream, verdict))) => {
                if let Some(c) = &mut self.current
                    && !verdict.ranked.is_empty()
                {
                    if let Some(j) = verdict.of(&stream.source.id) {
                        let of = verdict.ranked.len();
                        log::info!("chose one of {of} versions with {} points", j.points);
                    }
                    c.verdict = verdict;
                }
                self.load(client, cfg, stream);
            }
            // The new route follows, see `rerouted`.
            Some(Err(Error::Blocked | Error::Interrupted)) => {
                let start = self.current.as_ref().map_or(0.0, |c| c.start);
                self.wait_for_route(start);
            }
            Some(Err(e)) => self.recover(client, cfg, Cause::Request(e)),
            None => {}
        }
        if let Some(at) = self.retry_at {
            let now = Instant::now();
            if now >= at {
                let start = self.current.as_ref().map_or(0.0, |c| c.start);
                self.negotiate(client, cfg, start);
            } else {
                self.rt.ctx.request_repaint_after(at - now);
            }
        }
        if let Some(c) = &mut self.current {
            c.detail.poll();
            c.segments.poll();
            c.lyrics.poll();
        }
        self.measure();
        let mut events = Vec::new();
        if let Some(p) = &self.player {
            while let Some(e) = p.poll() {
                events.push(e);
            }
            // After a failure the engine still reports what it played before.
            let current = self.current.is_some() && self.failure.is_none();
            if self.opening.is_idle() && self.retry_at.is_none() && current {
                self.state = p.state();
                if !self.state.decoder.is_empty() && !self.state.codec.is_empty() {
                    let how = match self.state.decoder.as_str() {
                        "no" => tr("decoded by the CPU").to_owned(),
                        api => tr_with("decoded by the GPU through {api}", &[("api", &api)]),
                    };
                    self.decoder = Some(format!("{}, {how}", self.state.codec.to_uppercase()));
                }
            }
        }
        for e in events {
            // Fixing something may have started over, then the rest is about the past.
            if self.restarted {
                break;
            }
            match e {
                Event::Loaded => self.on_loaded(client),
                Event::Advanced { .. } if self.current.is_none() => {}
                Event::Advanced { position } => self.advanced(client, cfg, position),
                // `Stopped` also arrives whenever a new file replaces the old one.
                Event::Ended(EndReason::Stopped) => {}
                _ if !self.opening.is_idle() || self.retry_at.is_some() => {}
                Event::Ended(EndReason::Finished) if self.ended_early() => {
                    self.recover(client, cfg, Cause::EndedEarly);
                }
                Event::Ended(EndReason::Finished) => self.on_finished(client, cfg),
                Event::Ended(EndReason::Error(fault)) => {
                    self.recover(client, cfg, Cause::Engine(fault));
                }
                Event::Trouble(Fault::SecondSubtitle) => self.drop_second_subtitle(),
                Event::Trouble(fault) => self.recover(client, cfg, Cause::Engine(fault)),
            }
        }
        self.restarted = false;
        self.fall_asleep();
        self.look_ahead(client, cfg);
        self.keep_playing(client, cfg);
        match self.picture.take() {
            Some(Ok(())) => self
                .notices
                .push(Notice::Info(tr("Saved in Pictures\\GStream").into())),
            Some(Err(_)) => self
                .notices
                .push(Notice::Error(tr("The picture couldn't be saved.").into())),
            None => {}
        }
        self.confirm();
        self.auto_skip(cfg);
        self.report(client);
        std::mem::take(&mut self.notices)
    }

    /// Remembers how fast data came at best while the buffer was filling. A full buffer says
    /// nothing about the connection.
    fn measure(&mut self) {
        let s = &self.state;
        if s.filling && s.download > 0.0 && s.position > 5.0 {
            let bits = s.download * 8.0;
            self.measured = Some(self.measured.map_or(bits, |m| m.max(bits)));
        }
    }

    /// Takes over the languages of the user's Jellyfin profile.
    pub fn know(&mut self, profile: &serde_json::Map<String, serde_json::Value>) {
        let get = |key: &str| {
            let value = profile.get(key).and_then(|v| v.as_str());
            value.unwrap_or_default().to_owned()
        };
        self.languages = (
            get("AudioLanguagePreference"),
            get("SubtitleLanguagePreference"),
        );
    }

    pub fn measured(&self) -> Option<f64> {
        self.measured
    }

    fn fall_asleep(&mut self) {
        let Some(Sleep::At(at)) = self.sleep else {
            return;
        };
        let now = Instant::now();
        if self.current.is_none() {
            self.sleep = None;
        } else if now >= at {
            self.sleep = None;
            self.set_paused(true);
            self.notices
                .push(Notice::Info(tr("Paused by the sleep timer").into()));
        } else {
            self.rt.ctx.request_repaint_after(at - now);
        }
    }

    /// Draws the next songs of "Shuffle all" well before the queue ends.
    fn draw_more(&mut self, client: &Client, from: ItemQuery) {
        if let Some(done) = self.more.take() {
            match done {
                Ok(found) if !self.queue.is_empty() => {
                    let fresh = drawn_songs(&self.queue, found);
                    self.enqueue(fresh, false);
                }
                Ok(_) => {}
                Err(e) => log::warn!("no more songs to shuffle: {e}"),
            }
        }
        let playing = self
            .current
            .as_ref()
            .is_some_and(|c| c.loaded && c.item.kind == Kind::Audio);
        let rested = self.drawn.is_none_or(|t| t.elapsed() > DRAW_REST);
        let low = self.queue.len().saturating_sub(self.index) <= DRAW_AT;
        if playing && low && rested && self.group.is_none() && !self.more.is_pending() {
            self.drawn = Some(Instant::now());
            let client = client.clone();
            self.more = self
                .rt
                .fetch(async move { Ok(client.items(&from).await?.items) });
        }
    }

    /// Continues with similar songs when the queue ends.
    fn keep_playing(&mut self, client: &Client, cfg: &Config) {
        if let Some(from) = self.endless.clone() {
            return self.draw_more(client, from);
        }
        if let Some(Ok(items)) = self.more.take() {
            let fresh: Vec<Item> = items
                .into_iter()
                .filter(|i| self.queue.iter().all(|q| q.id != i.id))
                .take(25)
                .collect();
            if !self.queue.is_empty() {
                self.enqueue(fresh, false);
            }
        }
        let Some(c) = self.current.as_ref().filter(|c| c.loaded) else {
            return;
        };
        if !cfg.keep_playing
            || c.item.kind != Kind::Audio
            || self.group.is_some()
            || self.repeat != Repeat::Off
            || self.has_next()
            || self.more_for == c.item.id
        {
            return;
        }
        let (c, id) = (client.clone(), c.item.id.clone());
        self.more_for.clone_from(&id);
        self.more = self.rt.fetch(async move { c.instant_mix(&id).await });
    }

    /// Saves what is on screen. The engine has no answer for "done", so this waits for the file.
    pub fn take_picture(&mut self) {
        let (Some(p), Some(dir), Some(c)) =
            (&self.player, crate::system::pictures(), &self.current)
        else {
            return;
        };
        let dir = dir.join("GStream");
        if std::fs::create_dir_all(&dir).is_err() {
            self.notices
                .push(Notice::Error(tr("The picture couldn't be saved.").into()));
            return;
        }
        let name: String = c
            .item
            .name
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .take(80)
            .collect();
        let time = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
        let file = dir.join(format!("{} {time}.png", name.trim()));
        p.screenshot(&file.to_string_lossy());
        self.picture = self.rt.load(async move {
            for _ in 0..50 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if std::fs::metadata(&file).is_ok_and(|m| m.len() > 0) {
                    return Ok(());
                }
            }
            Err(Error::Timeout)
        });
    }

    /// Sets the start, then the end, then plays on normally.
    pub fn mark_section(&mut self) -> &'static str {
        let now = self.state.position;
        let Some(c) = &mut self.current else {
            return "";
        };
        let (section, text) = match c.section {
            None => (Some((now, None)), tr("Loop starts here")),
            Some((a, None)) if now > a + 0.5 => {
                (Some((a, Some(now))), tr("Repeating this section"))
            }
            _ => (None, tr("Loop off")),
        };
        c.section = section;
        let time = |t: Option<f64>| t.map_or("no".to_owned(), |t| format!("{t:.3}"));
        // The engine repeats once both ends are set.
        let both = section.filter(|s| s.1.is_some());
        self.set_property("ab-loop-a", &time(both.map(|s| s.0)));
        self.set_property("ab-loop-b", &time(both.and_then(|s| s.1)));
        text
    }

    fn on_loaded(&mut self, client: &Client) {
        let Some(c) = &mut self.current else { return };
        c.loaded = true;
        c.started = true;
        if let Some(t) = self.loading_since.take() {
            log::debug!("opened after {:.1} s", t.elapsed().as_secs_f32());
        }
        self.pick_tracks(client, false);
        // The engine starts every file without one.
        let second = self.current.as_ref().and_then(|c| {
            c.second_sub.or_else(|| {
                // The next episode goes on with the same language.
                let (_, language) = self
                    .second_language
                    .as_ref()
                    .filter(|(series, _)| *series == c.item.series_id)?;
                let found = c
                    .stream
                    .source
                    .streams("Subtitle")
                    .find(|s| s.language == *language && Some(s.index) != c.sub);
                found.map(|s| s.index)
            })
        });
        if let Some(second) = second {
            self.set_second_subtitle(client, Some(second));
        }
        if let Some(r) = self.make_report() {
            self.last_report = Instant::now();
            let client = client.clone();
            self.rt
                .spawn(async move { drop(client.report_start(&r).await) });
        }
        self.notices.push(Notice::Loaded);
    }

    /// The engine reports a broken connection as the end of the file.
    fn ended_early(&self) -> bool {
        let Some(c) = &self.current else { return false };
        let duration = self.duration();
        !c.stream.live
            && duration > 0.0
            && self.state.position < duration - (duration * 0.05).clamp(5.0, 60.0)
    }

    /// Says what was fixed once the picture really moves again.
    fn confirm(&mut self) {
        let position = self.state.position;
        let Some(c) = self.current.as_mut().filter(|c| c.loaded) else {
            return;
        };
        if !self.state.buffering && !self.state.seeking && position > c.start + 1.0 {
            if let Some(step) = c.assistant.pending.take() {
                log::info!("playback fixed: {}", step.attempt());
                self.notices.push(Notice::Info(step.done()));
            }
            if position > c.broke_at + 60.0 {
                c.assistant.stable();
            }
        }
    }

    /// The Playback Recovery Assistant: tries the next sensible thing or explains the problem.
    fn recover(&mut self, client: &Client, cfg: &Config, cause: Cause) {
        let (options, capabilities) = (self.options(cfg), crate::caps::known());
        let position = self.state.position;
        // Late messages of a file that was already given up.
        if self.failure.is_some() {
            return;
        }
        let Some(c) = &mut self.current else { return };
        log::warn!("playback problem: {cause:?}");
        if c.loaded {
            c.start = position;
        }
        let at = c.start;
        // Whatever comes next, this attempt didn't fix it.
        c.assistant.pending = None;
        c.broke_at = at;
        let mut assistant = std::mem::take(&mut c.assistant);
        let source = c.stream.source.clone();
        let situation = Situation {
            options: &options,
            capabilities: &capabilities,
            source: &source,
            versions: c.versions(),
            audio: c.audio,
            live: c.item.is_live_channel(),
        };
        let step = assistant.next(&cause, &situation);
        let failure = step
            .is_none()
            .then(|| assistant.failure(&cause, &situation));
        c.assistant = assistant;
        let Some(step) = step else {
            self.give_up(client, &cause, failure);
            return;
        };
        log::info!("trying: {}", step.attempt());
        match step {
            Step::Retry => {
                self.report_stop(client);
                let tries = self.current.as_ref().map_or(1, |c| {
                    c.assistant
                        .tried
                        .iter()
                        .filter(|s| **s == Step::Retry)
                        .count()
                });
                self.state.buffering = true;
                let wait = Duration::from_secs(tries as u64);
                self.retry_at = Some(Instant::now() + wait);
                self.rt.ctx.request_repaint_after(wait);
            }
            Step::Decoder(_) | Step::PlainPicture | Step::PlainSound => {
                // The same stream again with other options.
                let stream = c.stream.clone();
                c.loaded = false;
                self.state.buffering = true;
                self.restarted = true;
                self.load(client, cfg, stream);
            }
            Step::Audio(index) => self.set_audio(client, cfg, index),
            Step::NoSubtitle => {
                c.sub = None;
                self.apply_tracks(client);
            }
            Step::Version { id, .. } => {
                self.report_stop(client);
                if let Some(c) = &mut self.current {
                    c.stream.source.id = id;
                    (c.audio, c.sub, c.started) = (None, None, false);
                }
                self.negotiate(client, cfg, at);
            }
            Step::Original => self.negotiate(client, cfg, at),
        }
    }

    fn give_up(&mut self, client: &Client, cause: &Cause, failure: Option<Failure>) {
        // Playback goes on without this part.
        let missing = match cause {
            Cause::Engine(Fault::AudioOutput) => {
                Some(tr("Windows offers no working audio output."))
            }
            Cause::Engine(Fault::AudioDecoder) => {
                Some(tr("There is no audio track this PC can play."))
            }
            Cause::Engine(Fault::Subtitle) => Some(tr("The subtitle couldn't be loaded.")),
            _ => None,
        };
        if let Some(text) = missing {
            self.notices.push(Notice::Error(text.into()));
            return;
        }
        let Some(failure) = failure else { return };
        log::warn!("playback failed: {}", failure.why);
        self.report_stop(client);
        // Sound has no surface of its own to explain things on.
        if self.is_audio() || self.group.is_some() {
            self.notices.push(Notice::Error(failure.why));
            self.stop(client);
            return;
        }
        if let Some(p) = &self.player {
            p.stop();
        }
        if let Some(h) = &mut self.host {
            h.set_visible(false);
        }
        keep_awake(false);
        self.state.buffering = false;
        self.failure = Some(failure);
    }

    /// Starts over after a failure, with nothing ruled out.
    pub fn try_again(&mut self, client: &Client, cfg: &Config, source: Option<String>) {
        let Some(c) = &mut self.current else { return };
        c.assistant = Assistant::default();
        if let Some(id) = source {
            c.stream.source.id = id;
            (c.audio, c.sub, c.started) = (None, None, false);
        }
        let at = c.start;
        self.negotiate(client, cfg, at);
    }

    /// What the assistant changed for this title.
    pub fn fixes(&self) -> Vec<String> {
        let tried = |c: &Current| c.assistant.tried.iter().map(Step::attempt).collect();
        self.current.as_ref().map(tried).unwrap_or_default()
    }

    fn on_finished(&mut self, client: &Client, cfg: &Config) {
        let duration = self.duration();
        // Marks the item as played instead of leaving a resume point near the end.
        if duration > 0.0 {
            self.state.position = duration;
        }
        // In a SyncPlay group the server decides what comes next, but it stays silent after the
        // last title.
        if self.playlist_item.is_some() && self.has_next() {
            self.report_stop(client);
            self.notices.push(Notice::Ended);
            return;
        }
        if self.sleep == Some(Sleep::End) {
            self.sleep = None;
            self.stop(client);
            return;
        }
        let audio = self.is_audio();
        if self.repeat == Repeat::One {
            self.open(client, cfg, self.index, 0.0);
        } else if (audio || cfg.autoplay_next) && self.has_next() {
            let episode = self
                .current
                .as_ref()
                .is_some_and(|c| c.item.kind == Kind::Episode);
            // In a group others may well be watching.
            if episode && cfg.ask_still_watching && self.group.is_none() {
                if waits_for_somebody(self.unattended) {
                    self.stay_paused = true;
                    let text = tr("Still watching? Press play to go on.");
                    self.notices.push(Notice::Info(text.into()));
                }
                self.unattended += 1;
            }
            self.next(client, cfg);
        } else {
            self.stop(client);
        }
    }

    // --- Queue ---

    pub fn has_next(&self) -> bool {
        self.index + 1 < self.queue.len() || (self.repeat == Repeat::All && !self.queue.is_empty())
    }

    pub fn upcoming(&self) -> Option<&Item> {
        self.queue.get(self.index + 1)
    }

    fn skip_in_group(&self, forward: bool) -> bool {
        let (Some(c), Some(entry)) = (self.group.clone(), self.playlist_item.clone()) else {
            return false;
        };
        self.rt
            .spawn(async move { drop(c.sync_skip(forward, &entry).await) });
        true
    }

    /// Plays another entry of the queue.
    pub fn jump(&mut self, client: &Client, cfg: &Config, index: usize) {
        if let Some(c) = self.group.clone() {
            let ids: Vec<String> = self.queue.iter().map(|i| i.id.clone()).collect();
            self.rt
                .spawn(async move { drop(c.sync_queue(&ids, index, 0.0).await) });
        } else {
            self.open(client, cfg, index, 0.0);
        }
    }

    pub fn next(&mut self, client: &Client, cfg: &Config) {
        if self.skip_in_group(true) {
            return;
        }
        if self.has_next() {
            self.open(client, cfg, (self.index + 1) % self.queue.len(), 0.0);
        }
    }

    /// Restarts the item first, like every music player.
    pub fn previous(&mut self, client: &Client, cfg: &Config) {
        if self.state.position <= 5.0 && self.skip_in_group(false) {
            return;
        }
        if self.state.position > 5.0 || self.index == 0 {
            self.seek(0.0);
        } else {
            self.open(client, cfg, self.index - 1, 0.0);
        }
    }

    pub fn set_shuffle(&mut self, on: bool) {
        let Some(playing) = self.queue.get(self.index).map(|i| i.id.clone()) else {
            return;
        };
        if on && self.unshuffled.is_none() {
            self.unshuffled = Some(self.queue.clone());
            let current = self.queue.remove(self.index);
            shuffle(&mut self.queue);
            self.queue.insert(0, current);
            self.index = 0;
        } else if !on && let Some(q) = self.unshuffled.take() {
            self.index = q.iter().position(|i| i.id == playing).unwrap_or(0);
            self.queue = q;
        }
    }

    pub fn enqueue(&mut self, items: Vec<Item>, next: bool) {
        let at = if next {
            (self.index + 1).min(self.queue.len())
        } else {
            self.queue.len()
        };
        if let Some(u) = &mut self.unshuffled {
            u.extend(items.iter().cloned());
        }
        self.queue.splice(at..at, items);
    }

    pub fn remove(&mut self, index: usize) {
        if index != self.index && index < self.queue.len() {
            let gone = self.queue.remove(index);
            if let Some(u) = &mut self.unshuffled
                && let Some(i) = u.iter().position(|i| i.id == gone.id)
            {
                u.remove(i);
            }
            if index < self.index {
                self.index -= 1;
            }
        }
    }

    // --- Controls ---

    pub fn set_paused(&mut self, paused: bool) {
        if let Some(c) = self.group.clone() {
            self.rt.spawn(async move {
                drop(
                    c.sync_command(if paused { "Pause" } else { "Unpause" })
                        .await,
                )
            });
        } else {
            self.pause_now(paused);
        }
    }

    pub fn pause_now(&mut self, paused: bool) {
        self.state.paused = paused;
        for p in self.player.iter().chain(self.ahead.leaving()) {
            p.set_paused(paused);
        }
    }

    pub fn seek(&mut self, to: f64) {
        if let Some(c) = self.group.clone() {
            self.rt.spawn(async move { drop(c.sync_seek(to).await) });
        } else {
            self.seek_now(to);
        }
    }

    /// To a place on the timeline that somebody pointed at: near it is good enough, but fast.
    pub fn seek_near(&mut self, to: f64) {
        if self.group.is_some() || self.is_audio() {
            return self.seek(to);
        }
        // What is here already doesn't have to be loaded.
        let near = (self.state.position..self.state.cached_until).contains(&to);
        self.go_to(to, near);
    }

    pub fn seek_now(&mut self, to: f64) {
        self.go_to(to, true);
    }

    fn go_to(&mut self, to: f64, precise: bool) {
        if !self.can_seek() {
            return;
        }
        let to = to.clamp(0.0, (self.duration() - 0.5).max(0.0));
        self.state.position = to;
        self.end_fade();
        if let Some(p) = &self.player {
            p.seek(to, precise);
        }
        // Report soon, so that other clients follow.
        self.last_report = Instant::now()
            .checked_sub(Duration::from_secs(9))
            .unwrap_or_else(Instant::now);
    }

    pub fn set_volume(&mut self, cfg: &mut Config, volume: f64) {
        cfg.volume = volume.clamp(0.0, 150.0);
        self.state.volume = cfg.volume;
        if let Some(p) = &self.player {
            if !self.ahead.fading() {
                p.set_volume(cfg.volume);
            }
            if self.state.muted {
                p.set_muted(false);
            }
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        for p in self.player.iter().chain(self.ahead.leaving()) {
            p.set_muted(muted);
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.25, 4.0);
        if let Some(p) = &self.player {
            p.set_speed(self.speed);
        }
    }

    pub fn set_property(&self, name: &str, value: &str) {
        if let Some(p) = &self.player {
            p.set(name, value);
        }
    }

    pub fn show_stats(&self, on: bool) {
        if let Some(p) = &self.player {
            p.show_stats(on);
        }
    }

    pub fn apply_options(&mut self, cfg: &Config) {
        // The graphics card is fixed when the engine starts.
        if self.current.is_none() && self.adapter != cfg.player.adapter {
            self.player = None;
            self.host = None;
        }
        if let Some(p) = &mut self.player {
            p.apply(
                &self
                    .current
                    .as_ref()
                    .map_or_else(Default::default, |c| c.assistant.overrides.clone())
                    .apply(&cfg.player),
            );
        }
    }

    // --- Segments ---

    /// The segment to offer a skip button for: label and target position.
    pub fn skippable(&self, cfg: &Config) -> Option<(&'static str, f64)> {
        let c = self.current.as_ref()?;
        let s = c.active_segment(self.state.position)?;
        let (label, mode) = segment_label(&s.kind, cfg)?;
        (mode != SkipMode::Off).then(|| (label, from_ticks(s.end_ticks)))
    }

    /// Start of the credits, if the server knows it.
    pub fn outro_start(&self) -> Option<f64> {
        let segments = self.current.as_ref()?.segments.ready()?;
        segments
            .iter()
            .find(|s| s.kind == "Outro")
            .map(|s| from_ticks(s.start_ticks))
    }

    fn auto_skip(&mut self, cfg: &Config) {
        let position = self.state.position;
        let Some(c) = self.current.as_mut().filter(|c| c.loaded) else {
            return;
        };
        let Some(s) = c.active_segment(position) else {
            return;
        };
        let (start, end) = (s.start_ticks, from_ticks(s.end_ticks));
        let Some((label, SkipMode::Auto)) = segment_label(&s.kind, cfg) else {
            return;
        };
        // Only once each, so that seeking back into an intro works.
        if !c.skipped.contains(&start) {
            c.skipped.push(start);
            self.seek(end);
            self.notices.push(Notice::Info(skipped(label).into()));
        }
    }

    // --- Reports ---

    fn make_report(&self) -> Option<PlaybackReport> {
        let c = self.current.as_ref().filter(|c| c.started)?;
        Some(PlaybackReport {
            item: c.item.id.clone(),
            source: c.stream.source.id.clone(),
            session: c.stream.session.clone(),
            live_stream: c.stream.source.live_stream_id.clone(),
            method: c.stream.method,
            position: self.state.position,
            paused: self.state.paused,
            muted: self.state.muted,
            volume: self.state.volume as i32,
            audio_stream: c.audio,
            subtitle_stream: Some(c.sub.unwrap_or(-1)),
            can_seek: self.can_seek(),
            playlist_item: self.playlist_item.clone(),
        })
    }

    fn report(&mut self, client: &Client) {
        if !self.current.as_ref().is_some_and(|c| c.loaded) {
            return;
        }
        let toggled = self.last_paused != self.state.paused;
        if toggled || self.last_report.elapsed() >= Duration::from_secs(10) {
            self.last_paused = self.state.paused;
            self.last_report = Instant::now();
            if toggled {
                keep_awake(self.is_video() && !self.state.paused);
            }
            if let Some(r) = self.make_report() {
                let client = client.clone();
                self.rt
                    .spawn(async move { drop(client.report_progress(&r).await) });
            }
        }
    }

    fn report_stop(&mut self, client: &Client) {
        if !self.current.as_ref().is_some_and(|c| c.loaded) {
            return;
        }
        if let Some(r) = self.make_report() {
            let client = client.clone();
            self.rt
                .spawn(async move { drop(client.report_stop(&r).await) });
        }
        if let Some(c) = &mut self.current {
            c.loaded = false;
        }
        self.notices.push(Notice::Progressed);
    }

    /// Final report when the app closes.
    pub fn shutdown(&mut self, client: &Client) {
        self.ahead = Default::default();
        if let Some(r) = self.make_report() {
            let _: Option<Result<(), Error>> = self.rt.finish(client.report_stop(&r));
        }
        self.player = None;
    }
}

/// What was skipped, for the label of the button that did it.
pub fn skipped(label: &str) -> &'static str {
    [
        (tr("Skip intro"), tr("Skipped the intro")),
        (tr("Skip recap"), tr("Skipped the recap")),
        (tr("Skip ads"), tr("Skipped the ads")),
        (tr("Skip preview"), tr("Skipped the preview")),
    ]
    .into_iter()
    .find(|(skip, _)| *skip == label)
    .map_or(tr("Skipped the credits"), |(_, done)| done)
}

fn segment_label(kind: &str, cfg: &Config) -> Option<(&'static str, SkipMode)> {
    Some(match kind {
        "Intro" => (tr("Skip intro"), cfg.skip_intro),
        "Recap" => (tr("Skip recap"), cfg.skip_intro),
        "Commercial" => (tr("Skip ads"), cfg.skip_intro),
        "Preview" => (tr("Skip preview"), cfg.skip_outro),
        "Outro" => (tr("Skip credits"), cfg.skip_outro),
        _ => return None,
    })
}

pub fn shuffle<T>(items: &mut [T]) {
    use std::hash::{BuildHasher, Hasher};
    let seed = std::collections::hash_map::RandomState::new();
    for i in (1..items.len()).rev() {
        let mut h = seed.build_hasher();
        h.write_usize(i);
        items.swap(i, (h.finish() % (i as u64 + 1)) as usize);
    }
}

/// Stops the display from turning off during video.
#[cfg(not(windows))]
fn keep_awake(on: bool) {
    crate::droid::keep_screen_on(on);
}

/// Stops the display from turning off during video.
#[cfg(windows)]
fn keep_awake(on: bool) {
    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: no preconditions. The state belongs to the UI thread, which always calls this.
    unsafe { SetThreadExecutionState(flags) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::User;

    #[test]
    fn shuffle_keeps_all_items() {
        let mut v: Vec<u32> = (0..100).collect();
        shuffle(&mut v);
        assert_ne!(v, (0..100).collect::<Vec<_>>());
        v.sort_unstable();
        assert_eq!(v, (0..100).collect::<Vec<_>>());
    }

    /// A signed-in account of `scripts/test_server.py` as this PC's only one. `tag` keeps the tests
    /// apart, as signing in again on the same device would end the other session.
    fn signed_in(rt: &Rt, cfg: &mut Config, tag: &str, name: &str) -> (Client, User) {
        let device = gstream_api::DeviceInfo {
            id: format!("gstream-{tag}-{}", std::process::id()),
            ..cfg.device()
        };
        let guest = Client::new("http://127.0.0.1:8098", device).unwrap();
        let auth = rt.finish(guest.login(name, "test")).unwrap().unwrap();
        cfg.accounts.push(Default::default());
        cfg.active = Some(0);
        let client = guest.with_session(&auth.access_token, &auth.user.id);
        (client, auth.user)
    }

    /// Autoplay without any input: three episodes follow by themselves, the next one waits.
    #[test]
    #[ignore = "needs scripts/test_server.py and libmpv-2.dll"]
    fn the_fourth_episode_by_itself_waits() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let mut cfg = Config::default();
        let (client, _) = signed_in(&rt, &mut cfg, "still", "full");
        let query = gstream_api::ItemQuery {
            kinds: "Episode",
            recursive: true,
            ..Default::default()
        };
        let found = rt.finish(client.items(&query)).unwrap().unwrap().items;
        let mut items: Vec<Item> = found
            .into_iter()
            .filter(|i| i.series_name.starts_with("Test Show"))
            .take(4)
            .collect();
        assert_eq!(items.len(), 4, "test library incomplete");
        items.push(items[0].clone());
        let mut pb = Playback::new(rt.clone(), std::ptr::null_mut());
        pb.play(
            &client,
            &cfg,
            Queue {
                items,
                index: 0,
                start: 0.0,
            },
        );
        for n in 0..5 {
            let begin = Instant::now();
            // Loaded and either moving or deliberately standing.
            while !(pb.index == n
                && pb.current.as_ref().is_some_and(|c| c.loaded)
                && pb.duration() > 0.0
                && (pb.state.position > 0.5 || pb.state.paused))
            {
                pb.tick(&client, &mut cfg);
                assert!(pb.failure.is_none(), "{n}: {:?}", pb.failure);
                assert!(begin.elapsed().as_secs() < 30, "episode {n} didn't start");
                std::thread::sleep(Duration::from_millis(10));
            }
            if n < 4 {
                assert!(!pb.state.paused, "episode {n} waits too early");
                pb.seek_now(pb.duration() - 0.7);
            }
        }
        std::thread::sleep(Duration::from_millis(600));
        pb.tick(&client, &mut cfg);
        assert!(pb.state.paused, "nobody was asked");
        pb.stop(&client);
    }

    /// Plays every title of `scripts/test_server.py` through negotiation, engine and assistant,
    /// for an account that may neither transcode nor remux.
    #[test]
    #[ignore = "needs scripts/test_server.py and libmpv-2.dll"]
    fn restricted_account_plays_originals() {
        let _ = env_logger::builder()
            .is_test(true)
            .filter_level(log::LevelFilter::Info)
            .try_init();
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let mut cfg = Config::default();
        let (client, user) = signed_in(&rt, &mut cfg, "test", "direct");
        let policy = user.policy;
        assert!(!policy.is_administrator && !policy.enable_video_playback_transcoding);
        assert!(!policy.enable_playback_remuxing && !policy.enable_audio_playback_transcoding);
        let query = gstream_api::ItemQuery {
            kinds: "Movie",
            ..Default::default()
        };
        let items = rt.finish(client.items(&query)).unwrap().unwrap().items;
        assert!(items.len() >= 20, "test library incomplete");
        let mut report = Vec::new();
        // Pick a few with e.g. TITLES="Bad audio".
        let only = std::env::var("TITLES").unwrap_or_default();
        // Those of `test_gelato.py` have rules of their own, one never has anything to play.
        let ours = |i: &Item| i.name.contains(&only) && !i.name.starts_with("Gelato");
        for item in items.into_iter().filter(ours) {
            let mut pb = Playback::new(rt.clone(), std::ptr::null_mut());
            pb.policy = policy.clone();
            let name = item.name.clone();
            // A leftover limit the server can't serve must not get in the way either.
            cfg.max_bitrate = (name.starts_with("H264 AAC")).then_some(1_000_000);
            pb.play(
                &client,
                &cfg,
                Queue {
                    items: vec![item],
                    index: 0,
                    start: 5.0,
                },
            );
            if name.starts_with("Remote flaky") {
                pb.speed = 4.0;
            }
            let begin = Instant::now();
            let mut notes = Vec::new();
            loop {
                for n in pb.tick(&client, &mut cfg) {
                    if let Notice::Info(t) | Notice::Error(t) = n {
                        notes.push(t);
                    }
                }
                let playing = pb.current.as_ref().is_some_and(|c| {
                    let far = if name.starts_with("Remote flaky") {
                        40.0
                    } else {
                        6.5
                    };
                    c.loaded && c.assistant.pending.is_none() && pb.state.position > far
                });
                if playing || pb.failure.is_some() || begin.elapsed().as_secs() > 45 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let c = pb.current.as_ref().unwrap();
            println!(
                "{name:28} {:>5} ms  {:12} {:10} {} {} {notes:?} {:?}",
                begin.elapsed().as_millis(),
                c.stream.method.label(),
                pb.state.codec,
                if c.stream.unconfirmed {
                    "unconfirmed"
                } else {
                    ""
                },
                pb.state.decoder,
                pb.failure.as_ref().map(|f| (&f.why, &f.tried)),
            );
            assert_eq!(c.stream.method, PlayMethod::DirectPlay, "{name}");
            assert!(c.stream.reasons.is_empty());
            if name.starts_with("Bad video codec") {
                assert_eq!(pb.state.codec, "h264");
            }
            if name.starts_with("Bad audio codec") {
                assert_eq!(
                    notes,
                    ["The audio track couldn't be played, so another one is used."]
                );
                assert_eq!(c.audio, Some(2));
            }
            report.push((name, pb.failure.is_none() && c.loaded));
            pb.stop(&client);
        }
        for (name, played) in &report {
            let broken = name.starts_with("Broken") || name.starts_with("Remote gone");
            assert_eq!(*played, !broken, "{name}");
        }
    }

    /// TorBoxfin and Protonfin of `scripts/test_plugins.py`, for an account that may remux but not
    /// transcode video: the original through the server, with seeking and all tracks.
    #[test]
    #[ignore = "needs scripts/test_plugins.py and libmpv-2.dll"]
    fn relayed_media_plays() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        relayed(rt, "http://127.0.0.1:8098", || {});
    }

    /// The same through the entrance to Tor, with a direct connection behind it instead of Tor.
    /// The name of the server only means something there, so whatever arrives took that way. Then
    /// the way breaks in the middle of a film.
    #[test]
    #[ignore = "needs scripts/test_plugins.py and libmpv-2.dll, on its own"]
    fn relayed_media_plays_through_the_gateway() {
        use gstream_api::net::{self, Route};
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let hosts = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
        let seen = hosts.clone();
        let dial: gstream_tor::Dialer = std::sync::Arc::new(move |host: String, port| {
            seen.lock().unwrap().insert(format!("{host}:{port}"));
            Box::pin(async move {
                let host = host.replace("jellyfin.test", "127.0.0.1");
                let s = tokio::net::TcpStream::connect((host, port)).await?;
                Ok(Box::new(s) as Box<dyn gstream_tor::Stream>)
            })
        });
        let gateway = rt.block(gstream_tor::Gateway::start(dial)).unwrap();
        let open = || net::set_route(Route::Proxy(gateway.proxy(true))).unwrap();
        open();
        relayed(rt, "http://jellyfin.test:8098", || {
            let blocked = net::route() == Route::Closed;
            if blocked {
                open();
            } else {
                net::set_route(Route::Closed).unwrap();
            }
        });
        println!("through the gateway: {:?}", hosts.lock().unwrap());
        assert!(hosts.lock().unwrap().contains("jellyfin.test:8098"));
        net::set_route(Route::Direct).unwrap();
    }

    /// `switch` closes the network, and opens it the next time.
    fn relayed(rt: Rt, base: &str, switch: impl Fn()) {
        let mut cfg = Config::default();
        let device = gstream_api::DeviceInfo {
            id: format!("gstream-relay-{}", std::process::id()),
            ..cfg.device()
        };
        let guest = Client::new(base, device).unwrap();
        let auth = rt.finish(guest.login("relay", "test")).unwrap().unwrap();
        let client = guest.with_session(&auth.access_token, &auth.user.id);
        cfg.accounts.push(Default::default());
        cfg.active = Some(0);
        assert!(cfg.accounts[0].conversion.remux);
        // A limit set for local files must not get in the way.
        cfg.max_bitrate = Some(1_000_000);
        let query = gstream_api::ItemQuery {
            kinds: "Movie,Audio",
            ..Default::default()
        };
        let items = rt.finish(client.items(&query)).unwrap().unwrap().items;
        assert_eq!(items.len(), 7);
        for item in items {
            let name = item.name.clone();
            let mut pb = Playback::new(rt.clone(), std::ptr::null_mut());
            pb.policy = auth.user.policy.clone();
            let start = 5.0;
            let queue = Queue {
                items: vec![item],
                index: 0,
                start,
            };
            pb.play(&client, &cfg, queue);
            let begin = Instant::now();
            let mut until = |pb: &mut Playback, what: &str, done: &dyn Fn(&Playback) -> bool| {
                let t = Instant::now();
                while !done(pb) {
                    pb.tick(&client, &mut cfg);
                    assert!(pb.failure.is_none(), "{name}: {:?}", pb.failure);
                    assert!(t.elapsed().as_secs() < 20, "{name}: {what}");
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            until(&mut pb, "start", &|p| p.state.position > start + 0.5);
            let started = begin.elapsed().as_millis();
            let c = pb.current.as_ref().unwrap();
            let method = (c.stream.method, c.stream.delivery);
            assert_eq!(
                method,
                (PlayMethod::DirectPlay, gstream_api::Delivery::Relay)
            );
            let tried = &c.assistant.tried;
            assert!(
                tried.is_empty() && !c.stream.unconfirmed,
                "{name}: {tried:?}"
            );
            let streams = c.stream.source.media_streams.clone();
            let duration = pb.state.duration;

            pb.pause_now(true);
            until(&mut pb, "pause", &|p| p.state.paused);
            std::thread::sleep(Duration::from_millis(300));
            pb.tick(&client, &mut Config::default());
            let at = pb.state.position;
            std::thread::sleep(Duration::from_millis(300));
            pb.tick(&client, &mut Config::default());
            assert_eq!(pb.state.position, at, "{name} moves while paused");
            pb.pause_now(false);
            until(&mut pb, "resume", &|p| p.state.position > at + 0.3);

            pb.seek_now(duration * 0.7);
            until(&mut pb, "seek", &|p| {
                p.state.position > duration * 0.7 + 0.3
            });
            pb.seek_now(2.0);
            until(&mut pb, "seek back", &|p| {
                (2.0..9.0).contains(&p.state.position)
            });

            for kind in ["Audio", "Subtitle"] {
                for s in streams.iter().filter(|s| s.kind == kind) {
                    if kind == "Audio" {
                        pb.set_audio(&client, &Config::default(), s.index);
                    } else {
                        pb.set_subtitle(&client, &Config::default(), Some(s.index));
                    }
                    let at = pb.state.position;
                    until(&mut pb, kind, &|p| p.state.position > at + 0.4);
                }
            }
            let route = gstream_api::net::epoch();
            switch();
            if gstream_api::net::epoch() != route {
                let at = pb.state.position;
                pb.rerouted(&client, &Config::default());
                assert!(pb.waiting && pb.player.is_none());
                for _ in 0..30 {
                    pb.tick(&client, &mut Config::default());
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert!(pb.waiting && pb.failure.is_none());
                assert_eq!(pb.state.position, at);
                switch();
                pb.rerouted(&client, &Config::default());
                until(&mut pb, "back", &|p| p.state.position > at + 0.4);
                assert!(pb.state.position < at + 5.0, "{name} went on elsewhere");
            }
            println!(
                "{name:30} {started:>5} ms  {:8} {:14} {duration:.0} s",
                pb.state.codec, pb.state.decoder
            );
            pb.stop(&client);
        }
    }

    /// How long somebody waits, over the slow line of `scripts/latency.py`. `VIA=relay` measures
    /// the way of Tor mode, `ROUNDS` how often. Prints the median of every step in ms.
    #[test]
    #[ignore = "needs test_server.py --speed and latency.py; measures, checks nothing"]
    fn waiting_times() {
        use gstream_api::net::{self, Route};
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let dial: gstream_tor::Dialer = std::sync::Arc::new(move |host: String, port| {
            Box::pin(async move {
                let host = host.replace("jellyfin.test", "127.0.0.1");
                let s = tokio::net::TcpStream::connect((host, port)).await?;
                Ok(Box::new(s) as Box<dyn gstream_tor::Stream>)
            })
        });
        let gateway = rt.block(gstream_tor::Gateway::start(dial)).unwrap();
        let mut base = "http://127.0.0.1:8110";
        if var("VIA") == "relay" {
            net::set_route(Route::Proxy(gateway.proxy(true))).unwrap();
            base = "http://jellyfin.test:8110";
        }
        let mut cfg = Config::default();
        let device = gstream_api::DeviceInfo {
            id: format!("gstream-speed-{}", std::process::id()),
            ..cfg.device()
        };
        let guest = Client::new(base, device).unwrap();
        let auth = rt.finish(guest.login("direct", "test")).unwrap().unwrap();
        let client = guest.with_session(&auth.access_token, &auth.user.id);
        cfg.accounts.push(Default::default());
        cfg.active = Some(0);
        let query = gstream_api::ItemQuery {
            kinds: "Movie",
            search: "Speed".into(),
            ..Default::default()
        };
        let items = rt.finish(client.items(&query)).unwrap().unwrap().items;
        assert_eq!(items.len(), 2, "start test_server.py with --speed");
        crate::caps::capabilities();
        let rounds = var("ROUNDS").parse().unwrap_or(3);
        let log = || {
            let mut s = std::net::TcpStream::connect("127.0.0.1:8110").unwrap();
            let mut out = String::new();
            std::io::Write::write_all(&mut s, b"GET /__log HTTP/1.1\r\n\r\n").unwrap();
            std::io::Read::read_to_string(&mut s, &mut out).unwrap();
            let body = out.split_once("\r\n\r\n").unwrap().1.to_owned();
            serde_json::from_str::<Vec<serde_json::Value>>(&body).unwrap()
        };
        let mut wait = |pb: &mut Playback, done: &dyn Fn(&Playback) -> bool| {
            let t = Instant::now();
            while !done(pb) {
                pb.tick(&client, &mut cfg);
                assert!(pb.failure.is_none(), "{:?}", pb.failure);
                assert!(t.elapsed().as_secs() < 40, "stuck");
                std::thread::sleep(Duration::from_millis(2));
            }
            t.elapsed().as_millis()
        };
        let runs = |p: &Playback| !p.state.buffering && !p.state.seeking;
        let show = |title: &str, on: bool| {
            let requests = log();
            if on {
                println!("    {title}");
                for r in requests {
                    println!("      {r}");
                }
            }
        };
        for (item, at) in items.iter().flat_map(|i| [(i, 0.0), (i, 150.5)]) {
            let mut steps: Vec<(&str, Vec<u128>)> = Vec::new();
            for round in 0..rounds {
                let mut note = |name, ms| match steps.iter_mut().find(|s| s.0 == name) {
                    Some(s) => s.1.push(ms),
                    None => steps.push((name, vec![ms])),
                };
                let mut pb = Playback::new(rt.clone(), std::ptr::null_mut());
                pb.policy = auth.user.policy.clone();
                log();
                let queue = Queue {
                    items: vec![item.clone()],
                    index: 0,
                    start: at,
                };
                pb.play(&client, &Config::default(), queue);
                let a = wait(&mut pb, &|p| p.opening.is_idle());
                let b = wait(&mut pb, &|p| p.current.as_ref().is_some_and(|c| c.loaded));
                let c = wait(&mut pb, &|p| {
                    runs(p) && p.state.position != at && p.state.position > 0.01
                });
                note("negotiate", a);
                note("open", b);
                note("first frame", c);
                note("total", a + b + c);
                show("start", round == 0);
                let settled = Instant::now();
                wait(&mut pb, &|_| settled.elapsed().as_millis() > 1500);
                pb.pause_now(true);
                note("pause", wait(&mut pb, &|p| p.state.paused));
                let here = pb.state.position;
                pb.pause_now(false);
                note("resume", wait(&mut pb, &|p| p.state.position > here + 0.02));
                log();
                for (name, to) in [
                    ("near", at + 4.0),
                    ("far", 261.8),
                    ("back", 81.5),
                    ("skip", 91.5),
                ] {
                    if name == "near" && round == 0 {
                        println!("    here up to {:.1}", pb.state.cached_until);
                    }
                    if name == "skip" {
                        pb.seek_now(to);
                    } else {
                        pb.seek_near(to);
                    }
                    note(name, wait(&mut pb, &|p| runs(p) && p.state.position != to));
                    show(name, round == 0);
                }
                pb.stop(&client);
            }
            print!("{} at {at:>5}:", item.name);
            for (name, ms) in &mut steps {
                ms.sort_unstable();
                print!("  {name} {}", ms[ms.len() / 2]);
            }
            println!();
        }
        net::set_route(Route::Direct).unwrap();
    }
}
