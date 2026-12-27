use std::ffi::{CStr, CString, c_char, c_double, c_int};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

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
    /// Technical details, refreshed once per second while requested.
    pub stats: Vec<(&'static str, String)>,
}

/// mpv property and its label in the stats overlay.
const STATS: [(&str, &str); 12] = [
    ("video-format", "Video codec"),
    ("video-params/w", "Width"),
    ("video-params/h", "Height"),
    ("container-fps", "Frame rate"),
    ("video-params/pixelformat", "Pixel format"),
    ("video-params/gamma", "Transfer"),
    ("hwdec-current", "Decoder"),
    ("current-vo", "Renderer"),
    ("video-bitrate", "Video bitrate"),
    ("frame-drop-count", "Dropped frames"),
    ("audio-codec-name", "Audio codec"),
    ("audio-out-params/channels", "Audio output"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum EndReason {
    Finished,
    Stopped,
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Loaded,
    Ended(EndReason),
}

#[derive(Clone, Debug, Default)]
pub struct LoadRequest {
    pub url: String,
    /// Seconds.
    pub start: f64,
    /// Sent as `Authorization`; never part of the URL, so it can't leak through logs.
    pub authorization: Option<String>,
    pub audio_only: bool,
    pub paused: bool,
}

struct Shared {
    api: Api,
    ctx: Ctx,
    state: Mutex<State>,
    quit: AtomicBool,
    want_stats: AtomicBool,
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
            ("vo", "gpu-next,gpu,"),
            ("gpu-context", "d3d11,auto"),
            ("d3d11-exclusive-fs", "no"),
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
            ("sub-font", "Segoe UI Semibold"),
            ("sub-border-size", "2.2"),
            ("sub-shadow-offset", "1"),
            ("sub-back-color", "#A0000000"),
            ("screenshot-format", "png"),
            ("audio-client-name", "GStream"),
            ("volume-max", "150"),
        ] {
            set(k, v);
        }
        set("user-agent", user_agent);
        if !opts.adapter.is_empty() {
            set("d3d11-adapter", &opts.adapter);
        }
        match wid {
            Some(wid) => set("wid", &wid.to_string()),
            None => set("vo", "null"),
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
                ("speed", ffi::FORMAT_DOUBLE),
                ("track-list", ffi::FORMAT_NONE),
                ("video-format", ffi::FORMAT_STRING),
                ("hwdec-current", ffi::FORMAT_STRING),
            ] {
                (shared.api.mpv_observe_property)(ctx, 0, cstr(name).as_ptr(), format);
            }
        }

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
        let header = r
            .authorization
            .as_ref()
            .map(|a| format!("Authorization: {a}"))
            .unwrap_or_default();
        self.set("http-header-fields", &header);
        self.set("vid", if r.audio_only { "no" } else { "auto" });
        // Unset tracks: `Loaded` is the point where the caller picks them.
        self.set("aid", "auto");
        self.set("sid", "no");
        self.set("speed", "1");
        self.set("sub-delay", "0");
        self.set("audio-delay", "0");
        self.set("pause", if r.paused { "yes" } else { "no" });
        let start = format!("start={:.3}", r.start.max(0.0));
        self.command(&["loadfile", &r.url, "replace", "-1", &start]);
    }

    pub fn stop(&self) {
        self.command(&["stop"]);
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.state().paused = paused;
        self.set("pause", if paused { "yes" } else { "no" });
    }

    pub fn seek(&self, seconds: f64) {
        let mut s = self.shared.state();
        s.position = seconds.max(0.0);
        s.seeking = true;
        drop(s);
        self.command(&["seek", &format!("{:.3}", seconds.max(0.0)), "absolute"]);
    }

    pub fn set_volume(&self, percent: f64) {
        self.shared.state().volume = percent;
        self.set("volume", &format!("{percent:.0}"));
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.state().muted = muted;
        self.set("mute", if muted { "yes" } else { "no" });
    }

    pub fn set_speed(&self, speed: f64) {
        self.shared.state().speed = speed;
        self.set("speed", &format!("{speed:.2}"));
    }

    /// `None` turns the track kind off.
    pub fn select(&self, kind: TrackKind, id: Option<i64>) {
        let prop = match kind {
            TrackKind::Video => "vid",
            TrackKind::Audio => "aid",
            TrackKind::Sub => "sid",
        };
        self.set(prop, &id.map_or("no".to_owned(), |i| i.to_string()));
    }

    pub fn add_subtitle(&self, url: &str) {
        self.command(&["sub-add", url, "select"]);
    }

    /// Runtime property, for delays, aspect and the like.
    pub fn set(&self, name: &str, value: &str) {
        let value = cstr(value);
        let mut data = value.as_ptr();
        // SAFETY: valid handle; FORMAT_STRING takes a pointer to the string pointer, and mpv
        // copies the value before returning.
        let rc = unsafe {
            (self.shared.api.mpv_set_property_async)(
                self.shared.ctx,
                0,
                cstr(name).as_ptr(),
                ffi::FORMAT_STRING,
                (&raw mut data).cast(),
            )
        };
        if rc < 0 {
            // The value may be a header: never log it.
            log::warn!("mpv rejected property {name}: {}", self.shared.error(rc));
        }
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
        for (k, v) in &next {
            if !self.applied.iter().any(|(ak, av)| ak == k && av == v) {
                self.set(k, v);
            }
        }
        self.applied = next;
    }

    fn command(&self, args: &[&str]) {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: null-terminated argument vector that mpv copies before returning.
        let rc =
            unsafe { (self.shared.api.mpv_command_async)(self.shared.ctx, 0, ptrs.as_mut_ptr()) };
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

fn event_loop(shared: &Shared, tx: &Sender<Event>, wake: &dyn Fn()) {
    let mut stats_at: Option<Instant> = None;
    while !shared.quit.load(Ordering::Acquire) {
        let stats = shared.want_stats.load(Ordering::Acquire);
        // SAFETY: only this thread waits for events; the event is valid until the next call.
        let ev =
            unsafe { &*(shared.api.mpv_wait_event)(shared.ctx, if stats { 0.25 } else { -1.0 }) };
        if stats && stats_at.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
            stats_at = Some(Instant::now());
            let values = STATS
                .iter()
                .filter_map(|(p, label)| Some((*label, shared.get(p)?)))
                .collect();
            shared.state().stats = values;
            wake();
        }
        match ev.event_id {
            ffi::EVENT_SHUTDOWN => break,
            ffi::EVENT_START_FILE => shared.state().loaded = false,
            ffi::EVENT_FILE_LOADED => {
                let tracks = shared.tracks();
                let mut s = shared.state();
                s.tracks = tracks;
                s.loaded = true;
                drop(s);
                let _ = tx.send(Event::Loaded);
                wake();
            }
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
                let reason = match end.reason {
                    0 => EndReason::Finished,
                    4 => EndReason::Error(shared.error(end.error)),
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
                if !msg.contains("://") {
                    log::warn!("[mpv/{prefix}] {}", msg.trim_end());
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
            "paused-for-cache" => s.buffering = v,
            "seeking" => s.seeking = v,
            "mute" => s.muted = v,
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
        "volume" => s.volume = v,
        "speed" => s.speed = v,
        _ => return false,
    }
    matches!(name, "duration" | "volume" | "speed")
}
