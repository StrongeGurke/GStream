//! Everything between "play this queue" and the media engine: stream negotiation, track
//! mapping, progress reports, segments and queue handling.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use gstream_api::models::{Item, Lyrics, MediaStream, Segment};
use gstream_api::{Client, Error, PlayMethod, PlaybackReport, PlaybackRequest, Stream, from_ticks};
use gstream_player::host::HostWindow;
use gstream_player::{EndReason, Event, LoadRequest, Player, State, Track, TrackKind};

use crate::config::{Config, SkipMode};
use crate::resolve::Queue;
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
    /// Full item with chapters, trickplay and all versions.
    pub detail: Load<Item>,
    pub segments: Load<Vec<Segment>>,
    pub lyrics: Load<Lyrics>,
    /// Loaded into the engine, not just negotiating.
    pub loaded: bool,
    started: bool,
    start: f64,
    fell_back: bool,
    skipped: Vec<i64>,
}

impl Current {
    pub fn is_audio(&self) -> bool {
        self.item.is_audio()
    }

    fn active_segment(&self, position: f64) -> Option<&Segment> {
        self.segments.ready()?.iter().find(|s| {
            let (a, b) = (from_ticks(s.start_ticks), from_ticks(s.end_ticks));
            position >= a && position < b - 1.0
        })
    }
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
    opening: Load<Stream>,
    pub state: State,
    /// Overrides the configured limit until playback ends.
    pub bitrate: Option<Option<i64>>,
    pub speed: f64,
    pub hold: bool,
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
            state: State::default(),
            bitrate: None,
            speed: 1.0,
            hold: false,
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

    pub fn play(&mut self, client: &Client, cfg: &Config, q: Queue) {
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
        self.index = index;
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
        // The detail page puts the version the user picked first.
        if let [first, _, ..] = &item.media_sources[..] {
            c.stream.source.id.clone_from(&first.id);
        }
        c.item = item;
        self.current = Some(c);
        self.negotiate(client, cfg, start, false);
    }

    /// Asks the server for a stream of the current item.
    fn negotiate(&mut self, client: &Client, cfg: &Config, start: f64, force_transcode: bool) {
        let Some(c) = &mut self.current else { return };
        c.loaded = false;
        c.start = start;
        let request = PlaybackRequest {
            item: c.item.id.clone(),
            audio: c.is_audio(),
            source: (!c.stream.source.id.is_empty()).then(|| c.stream.source.id.clone()),
            start,
            max_bitrate: self.bitrate.unwrap_or(cfg.max_bitrate),
            audio_stream: c.audio,
            // -1 tells the server that subtitles are off on purpose.
            subtitle_stream: if c.started {
                Some(c.sub.unwrap_or(-1))
            } else {
                None
            },
            force_transcode,
            allow_hevc: cfg.allow_hevc,
        };
        let client = client.clone();
        self.state = State {
            buffering: true,
            position: start,
            ..State::default()
        };
        self.opening = self
            .rt
            .load(async move { client.open_stream(&request).await });
    }

    /// Restarts the stream at the current position, e.g. for another quality or version.
    pub fn reopen(&mut self, client: &Client, cfg: &Config, source: Option<String>) {
        let position = self.state.position;
        self.report_stop(client);
        if let Some(c) = &mut self.current
            && let Some(id) = source
        {
            c.stream.source.id = id;
            (c.audio, c.sub, c.started) = (None, None, false);
        }
        self.negotiate(client, cfg, position, false);
    }

    pub fn stop(&mut self, client: &Client) {
        self.report_stop(client);
        if let Some(p) = &self.player {
            p.stop();
        }
        if let Some(h) = &mut self.host {
            h.set_visible(false);
        }
        self.current = None;
        self.opening = Load::Idle;
        self.state = State::default();
        self.speed = 1.0;
        self.hold = false;
        self.playlist_item = None;
        self.queue.clear();
        self.unshuffled = None;
        keep_awake(false);
        self.notices.push(Notice::Closed);
    }

    fn load(&mut self, client: &Client, cfg: &Config, stream: Stream) {
        if self.player.is_none() {
            self.host = HostWindow::new(self.hwnd);
            let ctx = self.rt.ctx.clone();
            let agent = format!("GStream/{}", env!("CARGO_PKG_VERSION"));
            match Player::new(
                self.host.as_ref().map(HostWindow::wid),
                &cfg.player,
                &agent,
                move || ctx.request_repaint(),
            ) {
                Ok(p) => {
                    self.adapter.clone_from(&cfg.player.adapter);
                    p.set_volume(cfg.volume);
                    self.player = Some(p);
                }
                Err(e) => {
                    self.notices.push(Notice::Error(e.to_string()));
                    self.stop(client);
                    return;
                }
            }
        }
        let (Some(p), Some(c)) = (&self.player, &mut self.current) else {
            return;
        };
        if c.audio.is_none() {
            c.audio = stream.source.default_audio_stream_index;
        }
        if !c.started {
            c.sub = stream
                .source
                .default_subtitle_stream_index
                .filter(|i| *i >= 0);
        }
        log::info!("playing: {}", stream.method.label());
        p.load(&LoadRequest {
            url: stream.url.clone(),
            start: if stream.live { 0.0 } else { c.start },
            authorization: Some(client.authorization()),
            audio_only: c.is_audio(),
            paused: self.hold,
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
            Some(Ok(stream)) => self.load(client, cfg, stream),
            Some(Err(e)) => {
                self.notices.push(Notice::Error(e.to_string()));
                self.stop(client);
            }
            None => {}
        }
        if let Some(c) = &mut self.current {
            c.detail.poll();
            c.segments.poll();
            c.lyrics.poll();
        }
        let mut events = Vec::new();
        if let Some(p) = &self.player {
            while let Some(e) = p.poll() {
                events.push(e);
            }
            if self.opening.is_idle() && self.current.is_some() {
                self.state = p.state();
                if !self.state.decoder.is_empty() && !self.state.codec.is_empty() {
                    let how = match self.state.decoder.as_str() {
                        "no" => "decoded by the CPU".to_owned(),
                        api => format!("decoded by the GPU through {api}"),
                    };
                    self.decoder = Some(format!("{}, {how}", self.state.codec.to_uppercase()));
                }
            }
        }
        for e in events {
            match e {
                Event::Loaded => self.on_loaded(client),
                // `Stopped` also arrives whenever a new file replaces the old one.
                Event::Ended(EndReason::Stopped) => {}
                Event::Ended(_) if !self.opening.is_idle() => {}
                Event::Ended(EndReason::Finished) => self.on_finished(client, cfg),
                Event::Ended(EndReason::Error(why)) => self.on_error(client, cfg, &why),
            }
        }
        self.auto_skip(cfg);
        self.report(client);
        std::mem::take(&mut self.notices)
    }

    fn on_loaded(&mut self, client: &Client) {
        let Some(c) = &mut self.current else { return };
        c.loaded = true;
        c.started = true;
        self.apply_tracks(client);
        if let Some(r) = self.make_report() {
            self.last_report = Instant::now();
            let client = client.clone();
            self.rt
                .spawn(async move { drop(client.report_start(&r).await) });
        }
        self.notices.push(Notice::Loaded);
    }

    fn on_error(&mut self, client: &Client, cfg: &Config, why: &str) {
        let Some(c) = &mut self.current else { return };
        log::warn!("playback failed: {why}");
        if c.stream.method != PlayMethod::Transcode && !c.fell_back && !c.is_audio() {
            c.fell_back = true;
            let at = if c.loaded {
                self.state.position
            } else {
                c.start
            };
            self.notices.push(Notice::Info(
                "Direct play failed, trying a transcode".into(),
            ));
            self.negotiate(client, cfg, at, true);
        } else {
            self.notices
                .push(Notice::Error(format!("Playback failed: {why}")));
            self.stop(client);
        }
    }

    fn on_finished(&mut self, client: &Client, cfg: &Config) {
        let duration = self.duration();
        // Marks the item as played instead of leaving a resume point near the end.
        if duration > 0.0 {
            self.state.position = duration;
        }
        // In a SyncPlay group the server decides what comes next.
        if self.playlist_item.is_some() {
            self.report_stop(client);
            self.notices.push(Notice::Ended);
            return;
        }
        let audio = self.is_audio();
        if self.repeat == Repeat::One {
            self.open(client, cfg, self.index, 0.0);
        } else if (audio || cfg.autoplay_next) && self.has_next() {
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
        if let Some(p) = &self.player {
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

    pub fn seek_now(&mut self, to: f64) {
        if !self.can_seek() {
            return;
        }
        let to = to.clamp(0.0, (self.duration() - 0.5).max(0.0));
        self.state.position = to;
        if let Some(p) = &self.player {
            p.seek(to);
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
            p.set_volume(cfg.volume);
            if self.state.muted {
                p.set_muted(false);
            }
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        if let Some(p) = &self.player {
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
            p.apply(&cfg.player);
        }
    }

    // --- Tracks ---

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

    fn apply_tracks(&mut self, client: &Client) {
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
            p.add_subtitle(&client.subtitle_url(&c.item.id, &c.stream.source.id, sub));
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
            self.notices
                .push(Notice::Info(label.replacen("Skip", "Skipped", 1)));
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
        if let Some(r) = self.make_report() {
            let _: Option<Result<(), Error>> = self.rt.finish(client.report_stop(&r));
        }
        self.player = None;
    }
}

fn segment_label(kind: &str, cfg: &Config) -> Option<(&'static str, SkipMode)> {
    Some(match kind {
        "Intro" => ("Skip intro", cfg.skip_intro),
        "Recap" => ("Skip recap", cfg.skip_intro),
        "Commercial" => ("Skip ads", cfg.skip_intro),
        "Preview" => ("Skip preview", cfg.skip_outro),
        "Outro" => ("Skip credits", cfg.skip_outro),
        _ => return None,
    })
}

/// Jellyfin numbers all streams of a file, including external subtitles; mpv numbers each kind
/// on its own. Both keep the file's order, so the n-th embedded stream of a kind is the same.
fn engine_track(streams: &[MediaStream], tracks: &[Track], kind: &str, index: i32) -> Option<i64> {
    let mut embedded: Vec<i32> = streams
        .iter()
        .filter(|s| s.kind == kind && !s.is_external)
        .map(|s| s.index)
        .collect();
    embedded.sort_unstable();
    let nth = embedded.iter().position(|i| *i == index)?;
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
    fn shuffle_keeps_all_items() {
        let mut v: Vec<u32> = (0..100).collect();
        shuffle(&mut v);
        assert_ne!(v, (0..100).collect::<Vec<_>>());
        v.sort_unstable();
        assert_eq!(v, (0..100).collect::<Vec<_>>());
    }
}
