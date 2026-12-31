use std::ffi::{CStr, CString, c_char, c_double, c_int};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use crate::Equalizer;
use crate::ffi::{self, Api, Ctx};
use crate::options::PlayerOptions;

#[derive(Debug, Clone)]
pub struct PlayerError(pub String);

impl std::fmt::Display for PlayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PlayerError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

/// A track as seen by mpv. `id` is only meaningful within its kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: TrackKind,
    pub external: bool,
    pub selected: bool,
}

/// Snapshot of the playback state, kept current by the event thread.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// A file is loaded and its tracks are known.
    pub loaded: bool,
    pub paused: bool,
    pub buffering: bool,
    pub seeking: bool,
    pub position: f64,
    pub duration: f64,
    /// Absolute time up to which the stream is buffered.
    pub cached_until: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub tracks: Vec<Track>,
    /// Codec of the video and what decodes it: an API like `d3d11va`, or `no` for the CPU.
    pub codec: String,
    pub decoder: String,
    /// Bytes per second that arrive, and whether the buffer still has room for them.
    pub download: f64,
    pub filling: bool,
    /// How often playback had to wait for data since the file was opened.
    pub stalls: u32,
    /// Technical details, refreshed once per second while requested.
    pub stats: Vec<(&'static str, String)>,
}

/// Everything `State::stats` can hold, by mpv's names. A property the engine has no answer for
/// right now stays away, which isn't the same as zero.
const STATS: [&str; 34] = [
    "video-format",
    "video-codec-desc",
    "width",
    "height",
    "video-out-params/dw",
    "video-out-params/dh",
    "container-fps",
    "estimated-vf-fps",
    "display-fps",
    "video-params/pixelformat",
    "video-params/hw-pixelformat",
    "video-params/primaries",
    "video-params/gamma",
    "video-target-params/gamma",
    "hwdec-current",
    "current-vo",
    "current-gpu-context",
    "video-bitrate",
    "frame-drop-count",
    "decoder-frame-drop-count",
    "vo-delayed-frame-count",
    "audio-codec-name",
    "audio-bitrate",
    "audio-params/channel-count",
    "audio-params/samplerate",
    "audio-out-params/channel-count",
    "audio-out-params/channels",
    "audio-out-params/samplerate",
    "audio-out-params/format",
    "current-ao",
    "demuxer-cache-duration",
    "demuxer-cache-state/fw-bytes",
    "cache-speed",
    "file-format",
];

#[derive(Clone, Debug, PartialEq)]
pub enum EndReason {
    Finished,
    Stopped,
    Error(Fault),
}

/// What went wrong, as far as the engine tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The server answered with this status instead of the file.
    Http(u16),
    /// No connection, or it broke before the file ended.
    Connection,
    /// Not a media file, or damaged beyond recognition.
    Format,
    VideoDecoder,
    AudioDecoder,
    AudioOutput,
    VideoOutput,
    Subtitle,
    /// The one shown next to the main subtitle, which isn't affected.
    SecondSubtitle,
    /// Neither picture nor sound could be played.
    Nothing,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Loaded,
    /// Playback goes on, but without a part of it.
    Trouble(Fault),
    /// The file ended at `position`, and the one that was lined up plays now.
    Advanced {
        position: f64,
    },
    Ended(EndReason),
}

#[derive(Clone, Debug, Default)]
pub struct LoadRequest {
    pub url: String,
    /// Seconds.
    pub start: f64,
    /// Sent as `Authorization`; never part of the URL, so it can't leak through logs.
    pub authorization: Option<String>,
    /// HTTP proxy for everything the file refers to. Stays for the life of the player.
    pub proxy: Option<String>,
    pub audio_only: bool,
    /// Number of the audio track to start with, counted from 1. `None` lets the engine pick.
    pub audio: Option<i64>,
    pub paused: bool,
    /// Start at this very frame instead of the last keyframe before it, see `Player::seek`.
    pub precise: bool,
}

impl LoadRequest {
    /// Any start, even 0, makes the engine fetch the index first. That is often at the end of the
    /// file and costs a connection and two round trips.
    fn options(&self) -> String {
        match (self.start > 0.0, self.precise) {
            (false, _) => String::new(),
            (true, true) => format!("start={:.3}", self.start),
            // Only for the start: every later seek says itself what it wants.
            (true, false) => format!("start={:.3},hr-seek=no", self.start),
        }
    }
}

struct Shared {
    api: Api,
    ctx: Ctx,
    state: Mutex<State>,
    quit: AtomicBool,
    want_stats: AtomicBool,
    /// Filters as they should be, while the running ones only got commands. A seek builds them
    /// anew from the property and would forget those.
    filters: Mutex<Option<String>>,
    /// Another file is lined up behind the one that plays.
    lined_up: AtomicBool,
    /// Number of the newest subtitle choice per `Place`.
    choices: [AtomicU64; 2],
}

// SAFETY: the mpv client API is documented as thread-safe for a single handle, apart from
// mpv_wait_event, which only the event thread calls.
unsafe impl Send for Shared {}
// SAFETY: see above.
unsafe impl Sync for Shared {}

/// Lives on the UI thread and never blocks it. mpv's video window is a child of ours, so mpv's
/// render thread sometimes waits for our message loop; a synchronous mpv call from the UI thread
/// would then deadlock. Hence everything here is asynchronous, and the event thread does the
/// reading as well as the teardown.
pub struct Player {
    shared: Arc<Shared>,
    events: Receiver<Event>,
    applied: Vec<(&'static str, String)>,
    /// The equalizer that is running.
    equalizer: Option<Equalizer>,
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// SAFETY: `p` must be null or a valid NUL-terminated string.
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

/// The two places where subtitles can be. Files from the network arrive some time after they were
/// asked for, so every choice gets a number and only the newest one per place counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Main = 0,
    Second = 1,
}

impl Place {
    const ALL: [Self; 2] = [Self::Main, Self::Second];

    fn property(self) -> &'static str {
        ["sid", "secondary-sid"][self as usize]
    }

    fn fault(self) -> Fault {
        [Fault::Subtitle, Fault::SecondSubtitle][self as usize]
    }

    /// Marks the reply to `sub-add`. Never 0, which all other commands use.
    fn ticket(self, choice: u64) -> u64 {
        choice * 2 + self as u64
    }

    fn of(ticket: u64) -> Option<(Self, u64)> {
        (ticket > 1).then(|| (Self::ALL[(ticket % 2) as usize], ticket / 2))
    }
}

/// Finds the added file again. Several can load at once, so the newest isn't always the right one.
fn title(ticket: u64) -> String {
    format!("gstream-{ticket}")
}

/// Understands the messages mpv has no error codes for. Checked against libmpv 0.42.
fn fault(prefix: &str, msg: &str) -> Option<Fault> {
    if let Some(code) = msg.strip_prefix("HTTP error ") {
        return Some(Fault::Http(code.trim().parse().unwrap_or(0)));
    }
    let failed = msg.contains("Failed to initialize a decoder");
    match prefix {
        "curl" => Some(Fault::Connection),
        "vd" if failed => Some(Fault::VideoDecoder),
        "ad" if failed => Some(Fault::AudioDecoder),
        "cplayer" if msg.contains("-> no sound") => Some(Fault::AudioOutput),
        _ if msg.contains("initializing/selecting video output") => Some(Fault::VideoOutput),
        _ => None,
    }
}

/// Codecs and containers of the bundled engine, by FFmpeg's names. Takes a moment, so never
/// call it on the UI thread.
#[derive(Clone, Debug, Default)]
pub struct Support {
    pub codecs: Vec<String>,
    pub containers: Vec<String>,
    /// Version of libmpv.
    pub version: String,
    /// Name for the engine and description of every audio output.
    pub audio_devices: Vec<(String, String)>,
}

impl Support {
    pub fn detect() -> Option<Self> {
        let api = Api::load().ok()?;
        // SAFETY: no preconditions; null is handled.
        let ctx = unsafe { (api.mpv_create)() };
        if ctx.is_null() {
            return None;
        }
        let shared = Shared {
            api,
            ctx,
            state: Mutex::default(),
            quit: AtomicBool::new(false),
            want_stats: AtomicBool::new(false),
            filters: Mutex::new(None),
            lined_up: AtomicBool::new(false),
            choices: Default::default(),
        };
        for (k, v) in [
            (c"config", c"no"),
            (c"load-scripts", c"no"),
            (c"vo", c"null"),
            (c"ytdl", c"no"),
        ] {
            // SAFETY: valid handle and strings.
            unsafe { (shared.api.mpv_set_option_string)(ctx, k.as_ptr(), v.as_ptr()) };
        }
        // SAFETY: valid handle.
        let ready = unsafe { (shared.api.mpv_initialize)(ctx) } >= 0;
        let found = ready.then(|| {
            // A JSON list of objects; all values are plain names.
            let decoders = shared.get("decoder-list").unwrap_or_default();
            let count = shared.number("audio-device-list/count").unwrap_or(0.0) as usize;
            Self {
                codecs: values(&decoders, "codec"),
                containers: shared
                    .get("demuxer-lavf-list")
                    .unwrap_or_default()
                    .split(',')
                    .map(str::to_owned)
                    .collect(),
                version: shared.get("mpv-version").unwrap_or_default(),
                audio_devices: (0..count)
                    .filter_map(|i| {
                        Some((
                            shared.get(&format!("audio-device-list/{i}/name"))?,
                            shared.get(&format!("audio-device-list/{i}/description"))?,
                        ))
                    })
                    .collect(),
            }
        });
        // SAFETY: the handle isn't used afterwards, and without a window nothing waits for us.
        unsafe { (shared.api.mpv_terminate_destroy)(ctx) };
        found
    }
}

/// All values of a key in simple JSON, without duplicates.
fn values(json: &str, key: &str) -> Vec<String> {
    let mut out: Vec<String> = json
        .split(&format!("\"{key}\":\""))
        .skip(1)
        .filter_map(|p| p.split('"').next())
        .map(str::to_owned)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

impl Player {
    /// `wid` is the HWND to render into; `wake` is called from another thread when something
    /// changed that the UI should show.
    pub fn new(
        wid: Option<isize>,
        opts: &PlayerOptions,
        user_agent: &str,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, PlayerError> {
        let api = Api::load().map_err(PlayerError)?;
        // SAFETY: no preconditions.
        if unsafe { (api.mpv_client_api_version)() } >> 16 != 2 {
            return Err(PlayerError("Unsupported libmpv version".into()));
        }
        // SAFETY: no preconditions; null is handled.
        let ctx = unsafe { (api.mpv_create)() };
        if ctx.is_null() {
            return Err(PlayerError("Could not create the media engine".into()));
        }
        let shared = Arc::new(Shared {
            api,
            ctx,
            state: Mutex::default(),
            quit: AtomicBool::new(false),
            want_stats: AtomicBool::new(false),
            filters: Mutex::default(),
            lined_up: AtomicBool::new(false),
            choices: Default::default(),
        });

        let set = |k: &str, v: &str| {
            // SAFETY: valid handle and NUL-terminated strings.
            let rc = unsafe {
                (shared.api.mpv_set_option_string)(ctx, cstr(k).as_ptr(), cstr(v).as_ptr())
            };
            if rc < 0 {
                log::warn!("mpv rejected {k}={v}: {}", shared.error(rc));
            }
        };
        for (k, v) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("osd-bar", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-cursor", "no"),
            ("cursor-autohide", "no"),
            ("idle", "yes"),
            ("keep-open", "no"),
            // One song after the other on the same output, as long as their formats are alike.
            ("gapless-audio", "weak"),
            ("prefetch-playlist", "yes"),
            ("hwdec-codecs", "all"),
            ("cache", "yes"),
            ("network-timeout", "30"),
            (
                "stream-lavf-o",
                "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=5",
            ),
            ("force-seekable", "no"),
            ("sub-auto", "no"),
            ("audio-file-auto", "no"),
            ("cover-art-auto", "no"),
            // Track selection is driven by Jellyfin's stream indices.
            ("subs-with-matching-audio", "yes"),
            ("sub-border-size", "2.2"),
            ("sub-shadow-offset", "1"),
            ("sub-back-color", "#A0000000"),
            ("screenshot-format", "png"),
            ("audio-client-name", "GStream"),
            ("volume-max", "150"),
        ] {
            set(k, v);
        }
        for (k, v) in platform_options() {
            set(k, &v);
        }
        set("user-agent", user_agent);
        if !opts.adapter.is_empty() {
            set("d3d11-adapter", &opts.adapter);
        }
        match wid {
            // 0 where the surface for the video isn't there yet, see `set_surface`.
            Some(0) | None => set("vo", "null"),
            Some(wid) => set("wid", &wid.to_string()),
        }
        let applied = opts.properties();
        for (k, v) in &applied {
            set(k, v);
        }

        // SAFETY: valid handle.
        let rc = unsafe { (shared.api.mpv_initialize)(ctx) };
        if rc < 0 {
            let msg = shared.error(rc);
            // SAFETY: the handle isn't used afterwards.
            unsafe { (shared.api.mpv_terminate_destroy)(ctx) };
            return Err(PlayerError(format!(
                "Could not start the media engine: {msg}"
            )));
        }
        // SAFETY: valid handle and strings; the formats match what the event loop reads.
        unsafe {
            (shared.api.mpv_request_log_messages)(ctx, c"warn".as_ptr());
            for (name, format) in [
                ("pause", ffi::FORMAT_FLAG),
                ("paused-for-cache", ffi::FORMAT_FLAG),
                ("seeking", ffi::FORMAT_FLAG),
                ("mute", ffi::FORMAT_FLAG),
                ("time-pos", ffi::FORMAT_DOUBLE),
                ("duration", ffi::FORMAT_DOUBLE),
                ("demuxer-cache-time", ffi::FORMAT_DOUBLE),
                ("volume", ffi::FORMAT_DOUBLE),
                ("cache-speed", ffi::FORMAT_DOUBLE),
                ("demuxer-cache-idle", ffi::FORMAT_FLAG),
                ("speed", ffi::FORMAT_DOUBLE),
                ("track-list", ffi::FORMAT_NONE),
                ("video-format", ffi::FORMAT_STRING),
                ("hwdec-current", ffi::FORMAT_STRING),
            ] {
                (shared.api.mpv_observe_property)(ctx, 0, cstr(name).as_ptr(), format);
            }
        }

        #[cfg(target_os = "android")]
        android::register(&shared, wid.is_some());

        let (tx, events) = channel();
        std::thread::Builder::new()
            .name("mpv-events".into())
            .spawn({
                let shared = shared.clone();
                move || event_loop(&shared, &tx, &wake)
            })
            .map_err(|e| PlayerError(e.to_string()))?;
        Ok(Self {
            shared,
            events,
            applied,
            equalizer: opts.equalizes().then_some(opts.equalizer),
        })
    }

    pub fn state(&self) -> State {
        self.shared.state().clone()
    }

    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub fn load(&self, r: &LoadRequest) {
        let mut s = self.shared.state();
        *s = State {
            buffering: true,
            paused: r.paused,
            position: r.start,
            volume: s.volume,
            muted: s.muted,
            speed: 1.0,
            ..State::default()
        };
        drop(s);
        self.shared.settle();
        // Setting the property would split the header at its commas and cut off the token.
        self.command(&["change-list", "http-header-fields", "clr", ""]);
        if let Some(a) = &r.authorization {
            let header = format!("Authorization: {a}");
            self.command(&["change-list", "http-header-fields", "append", &header]);
        }
        // Never taken back: a player that had one can't go around it any more.
        if let Some(proxy) = &r.proxy {
            self.set("http-proxy", proxy);
        }
        self.set("vid", if r.audio_only { "no" } else { "auto" });
        let audio = r.audio.map_or("auto".to_owned(), |n| n.to_string());
        self.set("aid", &audio);
        // `Loaded` is the point where the caller picks subtitles.
        self.select(TrackKind::Sub, None);
        self.select_second(None);
        self.set("speed", "1");
        self.set("sub-delay", "0");
        self.set("secondary-sub-delay", "0");
        self.set("audio-delay", "0");
        self.set("pause", if r.paused { "yes" } else { "no" });
        let options = r.options();
        self.shared.lined_up.store(false, Ordering::Release);
        self.command(&["loadfile", &r.url, "replace", "-1", &options]);
    }

    /// Lines up another file with the same sign-in. The engine opens it before the current one ends
    /// and goes on without a gap, then `Event::Advanced` arrives. Replaces what was lined up.
    pub fn append(&self, r: &LoadRequest) {
        self.command(&["playlist-clear"]);
        // The track that was picked belongs to the current file.
        self.command(&["loadfile", &r.url, "append", "-1", "aid=auto"]);
        self.shared.lined_up.store(true, Ordering::Release);
    }

    /// The current file ends like the last one again.
    pub fn forget_next(&self) {
        self.shared.lined_up.store(false, Ordering::Release);
        self.command(&["playlist-clear"]);
    }

    pub fn stop(&self) {
        self.command(&["stop"]);
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.state().paused = paused;
        self.set("pause", if paused { "yes" } else { "no" });
    }

    /// Pictures only make sense from a keyframe on. For a `precise` one the engine has to load and
    /// decode everything since then, which are up to ten seconds of film.
    pub fn seek(&self, seconds: f64, precise: bool) {
        let mut s = self.shared.state();
        s.position = seconds.max(0.0);
        s.seeking = true;
        drop(s);
        self.shared.settle();
        let how = if precise {
            "absolute+exact"
        } else {
            "absolute+keyframes"
        };
        self.command(&["seek", &format!("{:.3}", seconds.max(0.0)), how]);
    }

    pub fn set_volume(&self, percent: f64) {
        self.shared.state().volume = percent;
        self.set("volume", &format!("{percent:.0}"));
    }

    /// For fades: finer than whole percents, and not what the user set.
    pub fn set_exact_volume(&self, percent: f64) {
        self.set("volume", &format!("{percent:.3}"));
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.state().muted = muted;
        self.set("mute", if muted { "yes" } else { "no" });
    }

    pub fn set_speed(&self, speed: f64) {
        self.shared.state().speed = speed;
        self.shared.settle();
        self.set("speed", &format!("{speed:.2}"));
    }

    /// `None` turns the track kind off.
    pub fn select(&self, kind: TrackKind, id: Option<i64>) {
        let prop = match kind {
            TrackKind::Video => "vid",
            TrackKind::Audio => "aid",
            TrackKind::Sub => "sid",
        };
        if kind == TrackKind::Audio {
            self.shared.settle();
        }
        if kind == TrackKind::Sub {
            self.shared.choose(Place::Main);
        }
        self.set(prop, &id.map_or("no".to_owned(), |i| i.to_string()));
    }

    /// Subtitle at the top, next to the selected one.
    pub fn select_second(&self, id: Option<i64>) {
        self.shared.choose(Place::Second);
        self.set(
            Place::Second.property(),
            &id.map_or("no".to_owned(), |i| i.to_string()),
        );
    }

    /// Shown once it is loaded. If that fails, `Fault::Subtitle` arrives.
    pub fn add_subtitle(&self, url: &str) {
        self.add(Place::Main, url);
    }

    /// The same at the top. If that fails, `Fault::SecondSubtitle` arrives.
    pub fn add_second_subtitle(&self, url: &str) {
        self.add(Place::Second, url);
    }

    fn add(&self, place: Place, url: &str) {
        let ticket = place.ticket(self.shared.choose(place));
        self.command_with(ticket, &["sub-add", url, "auto", &title(ticket)]);
    }

    /// Saves the picture as it is on screen, with subtitles.
    pub fn screenshot(&self, file: &str) {
        self.command(&["screenshot-to-file", file, "subtitles"]);
    }

    /// Runtime property, for delays, aspect and the like.
    pub fn set(&self, name: &str, value: &str) {
        self.shared.set(name, value);
    }

    /// Keeps `State::stats` filled while on.
    pub fn show_stats(&self, on: bool) {
        if self.shared.want_stats.swap(on, Ordering::AcqRel) != on {
            // SAFETY: thread-safe on a live handle.
            unsafe { (self.shared.api.mpv_wakeup)(self.shared.ctx) };
        }
    }

    pub fn apply(&mut self, opts: &PlayerOptions) {
        let next = opts.properties();
        let changed =
            |k: &str, v: &String| !self.applied.iter().any(|(ak, av)| *ak == k && av == v);
        let equalizer = opts.equalizes().then_some(opts.equalizer);
        // Turning a knob goes to the running filters: building them anew would click.
        let live = match (&equalizer, &self.equalizer) {
            (Some(new), Some(old)) if new != old => {
                let only = next.iter().all(|(k, v)| *k == "af" || !changed(k, v));
                only.then(|| new.changes(old))
            }
            _ => None,
        };
        self.equalizer = equalizer;
        if let Some(commands) = live {
            for c in &commands {
                self.command(&c.each_ref().map(String::as_str));
            }
            let af = next.iter().find(|(k, _)| *k == "af");
            *self
                .shared
                .filters
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = af.map(|(_, v)| v.clone());
            self.applied = next;
            return;
        }
        self.shared.settle();
        for (k, v) in &next {
            if !self.applied.iter().any(|(ak, av)| ak == k && av == v) {
                self.set(k, v);
            }
        }
        self.applied = next;
    }

    fn command(&self, args: &[&str]) {
        self.command_with(0, args);
    }

    /// `id` comes back with the reply.
    fn command_with(&self, id: u64, args: &[&str]) {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: null-terminated argument vector that mpv copies before returning.
        let rc =
            unsafe { (self.shared.api.mpv_command_async)(self.shared.ctx, id, ptrs.as_mut_ptr()) };
        if rc < 0 {
            log::warn!("mpv command {} failed: {}", args[0], self.shared.error(rc));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        // SAFETY: the event thread destroys the handle only after seeing `quit` and holding the
        // last word on it; waking up is the last thing we do with it.
        unsafe { (self.shared.api.mpv_wakeup)(self.shared.ctx) };
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, name: &str, value: &str) {
        let value = cstr(value);
        let mut data = value.as_ptr();
        // SAFETY: valid handle; FORMAT_STRING takes a pointer to the string pointer, and mpv
        // copies the value before returning.
        let rc = unsafe {
            (self.api.mpv_set_property_async)(
                self.ctx,
                0,
                cstr(name).as_ptr(),
                ffi::FORMAT_STRING,
                (&raw mut data).cast(),
            )
        };
        if rc < 0 {
            // The value may be a header: never log it.
            log::warn!("mpv rejected property {name}: {}", self.error(rc));
        }
    }

    /// Makes everything asked for earlier outdated and returns the number of the new choice.
    fn choose(&self, place: Place) -> u64 {
        self.choices[place as usize].fetch_add(1, Ordering::AcqRel) + 1
    }

    fn is_newest(&self, place: Place, choice: u64) -> bool {
        self.choices[place as usize].load(Ordering::Acquire) == choice
    }

    /// Makes changes of the running filters permanent.
    fn settle(&self) {
        let filters = self
            .filters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(f) = filters {
            self.set("af", &f);
        }
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: returns a static string for any code.
        unsafe { text((self.api.mpv_error_string)(code)) }
    }

    fn get(&self, name: &str) -> Option<String> {
        // SAFETY: valid handle; the result is ours to free.
        unsafe {
            let p = (self.api.mpv_get_property_string)(self.ctx, cstr(name).as_ptr());
            if p.is_null() {
                return None;
            }
            let s = text(p);
            (self.api.mpv_free)(p.cast());
            Some(s)
        }
    }

    fn number(&self, name: &str) -> Option<f64> {
        let mut out: c_double = 0.0;
        // SAFETY: `out` matches FORMAT_DOUBLE.
        let rc = unsafe {
            (self.api.mpv_get_property)(self.ctx, cstr(name).as_ptr(), ffi::FORMAT_DOUBLE, &mut out)
        };
        (rc >= 0).then_some(out)
    }

    /// Number of the track with this title.
    fn titled(&self, title: &str) -> Option<i64> {
        let count = self.number("track-list/count")? as usize;
        let i = (0..count)
            .find(|i| self.get(&format!("track-list/{i}/title")).as_deref() == Some(title))?;
        Some(self.number(&format!("track-list/{i}/id"))? as i64)
    }

    fn tracks(&self) -> Vec<Track> {
        let flag = |name: String| self.get(&name).as_deref() == Some("yes");
        let count = self.number("track-list/count").unwrap_or(0.0) as usize;
        (0..count)
            .filter_map(|i| {
                let kind = match self.get(&format!("track-list/{i}/type"))?.as_str() {
                    "video" => TrackKind::Video,
                    "audio" => TrackKind::Audio,
                    "sub" => TrackKind::Sub,
                    _ => return None,
                };
                Some(Track {
                    id: self.number(&format!("track-list/{i}/id"))? as i64,
                    kind,
                    external: flag(format!("track-list/{i}/external")),
                    selected: flag(format!("track-list/{i}/selected")),
                })
            })
            .collect()
    }
}

/// So many undecodable frames in one file mean the decoder is the problem.
const BAD_FRAMES: i32 = 40;

fn event_loop(shared: &Shared, tx: &Sender<Event>, wake: &dyn Fn()) {
    let mut stats_at: Option<Instant> = None;
    // The most telling message since the file was opened.
    let mut hint: Option<Fault> = None;
    let mut opened = false;
    let mut bad_frames = 0;
    while !shared.quit.load(Ordering::Acquire) {
        let stats = shared.want_stats.load(Ordering::Acquire);
        // SAFETY: only this thread waits for events; the event is valid until the next call.
        let ev =
            unsafe { &*(shared.api.mpv_wait_event)(shared.ctx, if stats { 0.25 } else { -1.0 }) };
        if stats && stats_at.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
            stats_at = Some(Instant::now());
            let values = STATS
                .iter()
                .filter_map(|p| Some((*p, shared.get(p)?)))
                .collect();
            shared.state().stats = values;
            wake();
        }
        match ev.event_id {
            ffi::EVENT_SHUTDOWN => break,
            ffi::EVENT_START_FILE => {
                (hint, opened, bad_frames) = (None, false, 0);
                let mut s = shared.state();
                (s.loaded, s.stalls) = (false, 0);
                drop(s);
            }
            ffi::EVENT_COMMAND_REPLY => {
                let Some((place, choice)) = Place::of(ev.reply_userdata) else {
                    continue;
                };
                // Something else was chosen meanwhile, or another file is playing.
                if !shared.is_newest(place, choice) {
                    continue;
                }
                let added = (ev.error >= 0)
                    .then(|| shared.titled(&title(ev.reply_userdata)))
                    .flatten();
                if let Some(id) = added {
                    shared.set(place.property(), &id.to_string());
                } else {
                    let _ = tx.send(Event::Trouble(place.fault()));
                    wake();
                }
            }
            ffi::EVENT_FILE_LOADED => {
                let tracks = shared.tracks();
                let mut s = shared.state();
                s.tracks = tracks;
                s.loaded = true;
                drop(s);
                opened = true;
                // Decoders are set up before this event, so their failures were seen already.
                // Sent first, so that nobody selects the broken track again.
                if let Some(f @ (Fault::VideoDecoder | Fault::AudioDecoder)) = hint {
                    let _ = tx.send(Event::Trouble(f));
                }
                let _ = tx.send(Event::Loaded);
                wake();
            }
            // Also the ones nobody asked for here, like the jump back of a repeated section.
            ffi::EVENT_SEEK => shared.settle(),
            ffi::EVENT_PLAYBACK_RESTART => {
                let mut s = shared.state();
                s.seeking = false;
                s.buffering = false;
                drop(s);
                wake();
            }
            ffi::EVENT_END_FILE => {
                // SAFETY: END_FILE events carry this struct.
                let end = unsafe { &*(ev.data as *const ffi::RawEndFile) };
                if end.reason == 0 && shared.lined_up.swap(false, Ordering::AcqRel) {
                    let position = shared.state().position;
                    let _ = tx.send(Event::Advanced { position });
                    wake();
                    continue;
                }
                let reason = match end.reason {
                    0 => EndReason::Finished,
                    4 => {
                        log::warn!("playback ended: {}", shared.error(end.error));
                        EndReason::Error(match end.error {
                            // MPV_ERROR_LOADING_FAILED and the ones after it.
                            -13 => hint.unwrap_or(Fault::Connection),
                            -14 => Fault::AudioOutput,
                            -15 => Fault::VideoOutput,
                            -16 => Fault::Nothing,
                            -17 => Fault::Format,
                            _ => hint.unwrap_or(Fault::Other),
                        })
                    }
                    _ => EndReason::Stopped,
                };
                let _ = tx.send(Event::Ended(reason));
                wake();
            }
            ffi::EVENT_LOG => {
                // SAFETY: LOG events carry this struct.
                let l = unsafe { &*(ev.data as *const ffi::RawLog) };
                // SAFETY: both are valid strings. URLs can hold item ids, so only show the module.
                let (prefix, msg) = unsafe { (text(l.prefix), text(l.text)) };
                let msg = msg.trim();
                // Damaged files repeat themselves for every frame.
                let bad_frame = prefix == "vd" && msg.starts_with("Error while decoding frame");
                bad_frames += i32::from(bad_frame);
                if !msg.is_empty()
                    && !msg.contains("://")
                    && !prefix.starts_with("ffmpeg/")
                    && (!bad_frame || bad_frames <= 3)
                {
                    log::warn!("[mpv/{prefix}] {msg}");
                }
                let found = if bad_frames == BAD_FRAMES {
                    Some(Fault::VideoDecoder)
                } else {
                    fault(&prefix, msg)
                };
                if let Some(f) = found {
                    // A broken connection in the middle shows itself by how playback ends.
                    let telling = !matches!(f, Fault::Http(_) | Fault::Connection);
                    if opened && telling {
                        let _ = tx.send(Event::Trouble(f));
                        wake();
                    } else if !opened {
                        hint = Some(f);
                    }
                }
            }
            ffi::EVENT_PROPERTY_CHANGE => {
                // SAFETY: PROPERTY_CHANGE events carry this struct.
                let p = unsafe { &*(ev.data as *const ffi::RawProperty) };
                // SAFETY: `name` is a valid string.
                if property_changed(shared, unsafe { text(p.name) }.as_str(), p) {
                    wake();
                }
            }
            _ => {}
        }
    }
    // The UI thread keeps pumping messages meanwhile, which mpv needs to close its window.
    // SAFETY: `Player` is gone (or mpv shut down by itself, after which it only sees errors).
    unsafe { (shared.api.mpv_terminate_destroy)(shared.ctx) };
}

/// Returns whether the UI needs to know right away. Position updates don't count: a visible
/// progress bar polls at its own rate, so hidden controls cost nothing.
fn property_changed(shared: &Shared, name: &str, p: &ffi::RawProperty) -> bool {
    if name == "track-list" {
        let tracks = shared.tracks();
        shared.state().tracks = tracks;
        return true;
    }
    if p.data.is_null() || p.format == ffi::FORMAT_NONE {
        return false;
    }
    let mut s = shared.state();
    if p.format == ffi::FORMAT_FLAG {
        // SAFETY: FLAG data is a C int.
        let v = unsafe { *(p.data as *const c_int) } != 0;
        match name {
            "pause" => s.paused = v,
            "paused-for-cache" => {
                s.stalls += u32::from(v && s.loaded && !s.buffering);
                s.buffering = v;
            }
            "seeking" => s.seeking = v,
            "mute" => s.muted = v,
            "demuxer-cache-idle" => {
                s.filling = !v;
                return false;
            }
            _ => return false,
        }
        return true;
    }
    if p.format == ffi::FORMAT_STRING {
        // SAFETY: STRING data points to a valid string pointer.
        let v = unsafe { text(*(p.data as *const *const c_char)) };
        match name {
            "video-format" => s.codec = v,
            "hwdec-current" => s.decoder = v,
            _ => {}
        }
        return false;
    }
    // SAFETY: everything else is observed as DOUBLE.
    let v = unsafe { *(p.data as *const c_double) };
    match name {
        // Keep the optimistic position while a seek is in flight.
        "time-pos" if !s.seeking => s.position = v,
        "duration" => s.duration = v,
        "demuxer-cache-time" => s.cached_until = v,
        "cache-speed" => s.download = v,
        "volume" => s.volume = v,
        "speed" => s.speed = v,
        _ => return false,
    }
    matches!(name, "duration" | "volume" | "speed")
}

#[cfg(windows)]
fn platform_options() -> Vec<(&'static str, String)> {
    [
        ("vo", "gpu-next,gpu,"),
        ("gpu-context", "d3d11,auto"),
        ("d3d11-exclusive-fs", "no"),
        ("sub-font", "Segoe UI Semibold"),
    ]
    .map(|(k, v)| (k, v.to_owned()))
    .into()
}

#[cfg(target_os = "android")]
use android::platform_options;
#[cfg(target_os = "android")]
pub(crate) use android::surface;
#[cfg(target_os = "android")]
pub use android::{pause_all, set_ca_file, set_java_vm, set_surface, set_surface_size};

/// Only tests run here, with whatever the system's libmpv picks.
#[cfg(not(any(windows, target_os = "android")))]
fn platform_options() -> Vec<(&'static str, String)> {
    Vec::new()
}

#[cfg(target_os = "android")]
mod android {
    use std::ffi::{c_int, c_void};
    use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

    use super::{Shared, cstr};

    static SURFACE: AtomicIsize = AtomicIsize::new(0);
    static SIZE: AtomicU64 = AtomicU64::new(0);
    /// All players, with whether they show video: those are told when the surface comes and goes.
    static PLAYERS: Mutex<Vec<(Weak<Shared>, bool)>> = Mutex::new(Vec::new());
    static CA_FILE: OnceLock<String> = OnceLock::new();

    fn players() -> MutexGuard<'static, Vec<(Weak<Shared>, bool)>> {
        PLAYERS.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn running(video_only: bool) -> Vec<Arc<Shared>> {
        players()
            .iter()
            .filter(|(_, video)| *video || !video_only)
            .filter_map(|(p, _)| p.upgrade())
            .filter(|p| !p.quit.load(Ordering::Acquire))
            .collect()
    }

    pub(crate) fn surface() -> isize {
        SURFACE.load(Ordering::Acquire)
    }

    pub(super) fn register(shared: &Arc<Shared>, video: bool) {
        let mut all = players();
        all.retain(|(p, _)| p.strong_count() > 0);
        all.push((Arc::downgrade(shared), video));
    }

    /// `surface` is a global JNI reference to an `android.view.Surface`, or 0 when it goes away.
    /// Returns only after the engine let go of the old one.
    pub fn set_surface(surface: isize) {
        SURFACE.store(surface, Ordering::Release);
        for p in running(true) {
            if surface == 0 {
                p.set_now("vo", "null");
                p.set_now("wid", "0");
            } else {
                p.set_now("wid", &surface.to_string());
                p.set_now("vo", "gpu");
            }
        }
    }

    /// The engine can't ask the surface for its size by itself.
    pub fn set_surface_size(width: i32, height: i32) {
        SIZE.store(
            (u64::from(width.max(0) as u32) << 32) | u64::from(height.max(0) as u32),
            Ordering::Release,
        );
        for p in running(true) {
            p.set_now("android-surface-size", &format!("{width}x{height}"));
        }
    }

    /// When the app leaves the screen.
    pub fn pause_all() {
        for p in running(false) {
            p.set_now("pause", "yes");
        }
    }

    /// The certificate authorities the engine accepts, as one PEM file.
    pub fn set_ca_file(path: &std::path::Path) {
        let _ = CA_FILE.set(path.display().to_string());
    }

    /// MediaCodec is reached through Java, which FFmpeg has to be told about once.
    ///
    /// # Safety
    /// `vm` must be the `JavaVM` of this process.
    pub unsafe fn set_java_vm(vm: *mut c_void) -> bool {
        type Set = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
        // SAFETY: loading has no preconditions, the signature is the one of libavcodec/jni.h, and
        // the library stays loaded.
        unsafe {
            let Ok(lib) = libloading::Library::new("libavcodec.so") else {
                return false;
            };
            let ok = lib
                .get::<Set>(b"av_jni_set_java_vm\0")
                .is_ok_and(|set| set(vm, std::ptr::null_mut()) == 0);
            std::mem::forget(lib);
            ok
        }
    }

    pub(super) fn platform_options() -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = [
            ("vo", "gpu"),
            ("gpu-context", "android"),
            ("opengl-es", "yes"),
            ("ao", "audiotrack"),
            // Unlike Windows, Android has no TLS of its own for mpv to use.
            ("tls-verify", "yes"),
            // libass finds the system's fonts itself nowhere on Android.
            ("sub-fonts-dir", "/system/fonts"),
            ("sub-font", "Roboto"),
        ]
        .map(|(k, v)| (k, v.to_owned()))
        .into();
        let size = SIZE.load(Ordering::Acquire);
        if size != 0 {
            out.push((
                "android-surface-size",
                format!("{}x{}", size >> 32, size & 0xFFFF_FFFF),
            ));
        }
        if let Some(path) = CA_FILE.get() {
            out.push(("tls-ca-file", path.clone()));
        }
        out
    }

    impl Shared {
        fn set_now(&self, name: &str, value: &str) {
            // SAFETY: valid handle and NUL-terminated strings, which mpv copies.
            let rc = unsafe {
                (self.api.mpv_set_property_string)(
                    self.ctx,
                    cstr(name).as_ptr(),
                    cstr(value).as_ptr(),
                )
            };
            if rc < 0 {
                log::warn!("mpv rejected {name}: {}", self.error(rc));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_at_the_beginning_is_no_seek() {
        let options = |start, precise| {
            LoadRequest {
                start,
                precise,
                ..Default::default()
            }
            .options()
        };
        assert_eq!(options(0.0, true), "");
        assert_eq!(options(90.5, true), "start=90.500");
        assert_eq!(options(90.5, false), "start=90.500,hr-seek=no");
    }

    #[test]
    fn understands_engine_messages() {
        assert_eq!(fault("curl", "HTTP error 404"), Some(Fault::Http(404)));
        assert_eq!(
            fault("curl", "error: Could not connect to server"),
            Some(Fault::Connection)
        );
        assert_eq!(
            fault("vd", "Failed to initialize a decoder for codec 'x'."),
            Some(Fault::VideoDecoder)
        );
        assert_eq!(
            fault(
                "cplayer",
                "Could not open/initialize audio device -> no sound."
            ),
            Some(Fault::AudioOutput)
        );
        assert_eq!(fault("mkv", "Corrupt file detected."), None);
    }

    #[test]
    fn subtitle_replies_know_their_place() {
        for choice in 1..4 {
            for place in Place::ALL {
                assert_eq!(Place::of(place.ticket(choice)), Some((place, choice)));
            }
        }
        // Replies to all other commands.
        assert_eq!(Place::of(0), None);
        assert_eq!(Place::Second.fault(), Fault::SecondSubtitle);
        assert_eq!(Place::Main.fault(), Fault::Subtitle);
    }

    #[test]
    fn reads_names_from_the_decoder_list() {
        let json = r#"[{"codec":"hevc","driver":"hevc"},{"codec":"hevc","driver":"hevc_cuvid"},{"codec":"aac","driver":"aac"}]"#;
        assert_eq!(values(json, "codec"), ["aac", "hevc"]);
    }
}
