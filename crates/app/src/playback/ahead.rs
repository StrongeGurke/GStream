//! Songs that follow each other without a gap, or fade into each other.
//!
//! Without a gap: the engine gets the next song while the current one still plays and goes on by
//! itself, on the same output. Fading needs both at once, so a second engine without a window opens
//! the next song and waits; then their volumes cross and the first one goes. Only songs do any of
//! this. Films, episodes, audiobooks and groups are opened one after the other as always.

use std::time::{Duration, Instant};

use gstream_api::models::{Item, Kind};
use gstream_api::{Client, PlaybackRequest, Stream};
use gstream_player::host::HostWindow;
use gstream_player::{EndReason, Event, LoadRequest, Player};

use super::{Playback, Repeat, Sleep};
use crate::config::Config;
use crate::task::Load;

/// The next song is asked for this long before it is needed: a slow server gets its time, and a
/// queue that is still being edited isn't asked for in vain.
const EARLY: f64 = 25.0;
/// Steps of a fade. Finer ones can't be heard.
const STEP: Duration = Duration::from_millis(40);
pub const LONGEST: u32 = 12;

#[derive(Default)]
pub(super) struct Ahead {
    /// Which song is prepared, and for which place of the queue.
    next: Option<(usize, String)>,
    stream: Load<Stream>,
    ready: Option<Stream>,
    /// The engine has it in line and goes on by itself.
    lined_up: bool,
    /// An engine that has the next song open and waits.
    spare: Load<Player>,
    waiting: Option<Player>,
    /// The song that is fading out.
    fade: Option<Fade>,
    /// It didn't work for this song, so it starts like any other.
    given_up: Option<String>,
}

struct Fade {
    player: Player,
    /// Its window goes after it.
    _host: Option<HostWindow>,
    since: Instant,
    seconds: f64,
    /// Time spent paused doesn't count.
    done: f64,
}

impl Ahead {
    pub fn leaving(&self) -> Option<&Player> {
        self.fade.as_ref().map(|f| &f.player)
    }

    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }
}

/// Volumes of the leaving and of the coming song after `k` of the fade, as parts of the user's.
/// Their power adds up to the same all the time, and the engine's volume is cubic.
fn volumes(k: f64) -> (f64, f64) {
    let angle = k.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
    (angle.cos().max(0.0).cbrt(), angle.sin().max(0.0).cbrt())
}

/// How long the fade between two songs is: never more than a third of either.
fn fade_seconds(wanted: u32, this: f64, next: f64) -> f64 {
    let most = if next > 0.0 { this.min(next) } else { this } / 3.0;
    f64::from(wanted.min(LONGEST)).min(most)
}

/// Whether two songs may sound at once. A receiver gets one stream, and an output that is taken
/// exclusively can't be opened twice.
pub fn can_fade(cfg: &Config) -> bool {
    !cfg.player.passthrough && !cfg.player.exclusive
}

impl Playback {
    /// The place of the song that will follow, if it is one that can follow directly.
    fn following(&self) -> Option<usize> {
        let c = self.current.as_ref().filter(|c| c.loaded)?;
        let alone = self.group.is_some() || self.playlist_item.is_some();
        if c.item.kind != Kind::Audio || alone || self.sleep == Some(Sleep::End) || c.stream.live {
            return None;
        }
        let next = match self.repeat {
            Repeat::One => self.index,
            _ if !self.has_next() => return None,
            _ => (self.index + 1) % self.queue.len(),
        };
        (self.queue.get(next)?.kind == Kind::Audio).then_some(next)
    }

    /// Prepares the next song and starts the fade. Call once per frame.
    pub(super) fn look_ahead(&mut self, client: &Client, cfg: &Config) {
        self.step_fade(cfg);
        let next = self
            .following()
            .and_then(|n| Some((n, self.queue.get(n)?.id.clone())));
        if self.ahead.next.is_some() && self.ahead.next != next {
            // The queue, its order or what repeats has changed.
            self.drop_next();
        }
        let Some((index, id)) = next else {
            return;
        };
        let left = (self.duration() - self.state.position) / self.speed.max(0.1);
        if self.duration() <= 0.0 || self.ahead.fading() {
            return;
        }
        let coming = self.queue[index].clone();
        let fade = if can_fade(cfg) {
            fade_seconds(cfg.crossfade, self.duration(), coming.runtime())
        } else {
            0.0
        };
        let fades = fade > 0.4;
        if !cfg.gapless && !fades {
            return;
        }
        if left > EARLY + fade {
            if !self.state.paused {
                // An idle page draws nothing, and this has to happen in time.
                let wait = Duration::from_secs_f64((left - EARLY - fade).max(0.1));
                self.rt.ctx.request_repaint_after(wait);
            }
            return;
        }
        if self.ahead.given_up.as_ref() == Some(&id) {
            return;
        }
        if self.ahead.next.is_none() {
            self.ahead.next = Some((index, id.clone()));
            let request = self.request_for(cfg, &coming);
            let client = client.clone();
            self.ahead.stream = self.rt.fetch(async move {
                let mut request = request;
                request.capabilities = tokio::task::spawn_blocking(crate::caps::capabilities)
                    .await
                    .unwrap_or_default();
                client.open_stream(&request).await
            });
        }
        match self.ahead.stream.take() {
            Some(Ok(s)) => self.ahead.ready = Some(s),
            Some(Err(e)) => {
                // Opened again in the normal way, which knows how to deal with problems.
                log::info!("the next song couldn't be prepared: {e}");
                self.drop_next();
                self.ahead.given_up = Some(id);
                return;
            }
            None => {}
        }
        if fades {
            self.prepare_fade(client, cfg, left, fade);
        } else {
            self.line_up(client);
        }
    }

    fn request_for(&self, cfg: &Config, item: &Item) -> PlaybackRequest {
        PlaybackRequest {
            item: item.id.clone(),
            audio: true,
            max_bitrate: self.bitrate.unwrap_or(cfg.max_bitrate),
            conversion: self.conversion(cfg),
            policy: self.policy.clone(),
            ..Default::default()
        }
    }

    fn load_request(&self, client: &Client, stream: &Stream) -> LoadRequest {
        let (url, proxy) = crate::tor::media(&self.rt, client, &stream.url);
        LoadRequest {
            url,
            authorization: proxy.is_none().then(|| client.authorization()),
            proxy,
            audio_only: true,
            precise: true,
            ..Default::default()
        }
    }

    /// Gives the engine the next song.
    fn line_up(&mut self, client: &Client) {
        if self.ahead.lined_up {
            return;
        }
        let Some(stream) = &self.ahead.ready else {
            return;
        };
        let request = self.load_request(client, stream);
        if let Some(p) = &self.player {
            p.append(&request);
            self.ahead.lined_up = true;
            log::debug!("the next song is lined up");
        }
    }

    /// The engine went on to the song that was lined up.
    pub(super) fn advanced(&mut self, client: &Client, cfg: &Config, position: f64) {
        self.state.position = position;
        let prepared = (self.ahead.next.take(), self.ahead.ready.take());
        self.ahead.lined_up = false;
        let ((Some((index, _)), Some(stream)), None) =
            (prepared, self.sleep.filter(|s| *s == Sleep::End))
        else {
            // Changed at the last moment: whatever plays now isn't what should.
            self.on_finished(client, cfg);
            return;
        };
        self.follow(client, index, stream);
    }

    /// Everything about the song that plays now belongs to entry `index`.
    fn follow(&mut self, client: &Client, index: usize, stream: Stream) {
        let duration = self.duration();
        if duration > 0.0 {
            // Heard to its end.
            self.state.position = duration;
        }
        self.report_stop(client);
        let Some(item) = self.queue.get(index).cloned() else {
            return;
        };
        self.index = index;
        let mut c = self.current_for(client, &item, 0.0);
        c.audio = stream.source.default_audio_stream_index;
        c.stream = stream;
        self.current = Some(c);
        self.state.position = 0.0;
        self.state.duration = 0.0;
    }

    fn prepare_fade(&mut self, client: &Client, cfg: &Config, left: f64, fade: f64) {
        let (Some(stream), Some((index, id))) = (&self.ahead.ready, self.ahead.next.clone()) else {
            return;
        };
        if self.ahead.waiting.is_none() && self.ahead.spare.is_idle() {
            let request = LoadRequest {
                paused: true,
                ..self.load_request(client, stream)
            };
            let route = gstream_api::net::epoch();
            let options = cfg.player.clone();
            let ctx = self.rt.ctx.clone();
            let agent = format!("GStream/{}", env!("CARGO_PKG_VERSION"));
            // Starting an engine takes a moment, which nobody should notice.
            self.ahead.spare = self.rt.load(async move {
                // When Tor is switched on meanwhile, the address belongs to the old way.
                let same_way = move || gstream_api::net::epoch() == route;
                let start = move || {
                    let p = Player::new(None, &options, &agent, move || ctx.request_repaint())
                        .map_err(|e| gstream_api::Error::Playback(e.to_string()))?;
                    p.set_volume(0.0);
                    if !same_way() {
                        return Err(gstream_api::Error::Interrupted);
                    }
                    p.load(&request);
                    // It says when the song is open.
                    let end = Instant::now() + Duration::from_secs(20);
                    while Instant::now() < end && same_way() {
                        match p.poll() {
                            Some(Event::Loaded) => return Ok(p),
                            Some(Event::Ended(EndReason::Error(_))) => break,
                            _ => std::thread::sleep(Duration::from_millis(20)),
                        }
                    }
                    Err(gstream_api::Error::Timeout)
                };
                tokio::task::spawn_blocking(start)
                    .await
                    .map_err(|_| gstream_api::Error::Interrupted)?
            });
        }
        match self.ahead.spare.take() {
            Some(Ok(p)) => self.ahead.waiting = Some(p),
            Some(Err(e)) => {
                log::info!("no fade into the next song: {e}");
                self.drop_next();
                self.ahead.given_up = Some(id);
                return;
            }
            None => {}
        }
        if left > fade {
            if !self.state.paused {
                let wait = Duration::from_secs_f64((left - fade).max(0.02));
                self.rt.ctx.request_repaint_after(wait);
            }
            return;
        }
        if self.state.paused || self.ahead.waiting.is_none() {
            return;
        }
        let (Some(new), Some(stream)) = (self.ahead.waiting.take(), self.ahead.ready.take()) else {
            return;
        };
        let Some(old) = self.player.replace(new) else {
            return;
        };
        self.ahead.fade = Some(Fade {
            player: old,
            _host: self.host.take(),
            since: Instant::now(),
            // What is left of the song, or its end would come before that of the fade.
            seconds: fade.min(left).max(0.05),
            done: 0.0,
        });
        self.ahead.next = None;
        let muted = self.state.muted;
        self.follow(client, index, stream);
        if let Some(p) = &self.player {
            p.set_muted(muted);
            p.set_speed(self.speed);
            p.set_paused(false);
            self.state = p.state();
        }
        self.on_loaded(client);
        self.step_fade(cfg);
    }

    fn step_fade(&mut self, cfg: &Config) {
        let paused = self.state.paused;
        let Some(f) = &mut self.ahead.fade else {
            return;
        };
        if !paused {
            f.done += f.since.elapsed().as_secs_f64();
        }
        f.since = Instant::now();
        let k = f.done / f.seconds;
        // Nobody reads its messages any more, but they shouldn't pile up.
        while f.player.poll().is_some() {}
        if k >= 1.0 {
            self.end_fade_at(cfg.volume);
            return;
        }
        let (old, new) = volumes(k);
        f.player.set_exact_volume(cfg.volume * old);
        if let Some(p) = &self.player {
            p.set_exact_volume(cfg.volume * new);
        }
        self.state.volume = cfg.volume;
        if !paused {
            self.rt.ctx.request_repaint_after(STEP);
        }
    }

    fn end_fade_at(&mut self, volume: f64) {
        if self.ahead.fade.take().is_some()
            && let Some(p) = &self.player
        {
            p.set_volume(volume);
        }
    }

    /// Somebody seeks or picks something else: the leaving song is gone at once.
    pub(super) fn end_fade(&mut self) {
        self.end_fade_at(self.state.volume);
    }

    fn drop_next(&mut self) {
        if self.ahead.lined_up
            && let Some(p) = &self.player
        {
            p.forget_next();
        }
        let fade = self.ahead.fade.take();
        self.ahead = Ahead {
            fade,
            ..Default::default()
        };
    }

    /// Something else plays now, or nothing.
    pub(super) fn leave_ahead(&mut self) {
        self.end_fade();
        self.drop_next();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::Rt;

    #[test]
    fn a_fade_keeps_the_same_loudness() {
        for i in 0..=20 {
            let (old, new) = volumes(f64::from(i) / 20.0);
            // Back from the engine's scale to amplitudes.
            let power = old.powi(3).powi(2) + new.powi(3).powi(2);
            assert!((power - 1.0).abs() < 1e-9, "{i}: {power}");
        }
        assert_eq!(volumes(0.0), (1.0, 0.0));
        assert!(volumes(1.0).0 < 1e-5 && volumes(7.0).1 == 1.0);
    }

    #[test]
    fn short_songs_get_short_fades() {
        assert_eq!(fade_seconds(6, 200.0, 180.0), 6.0);
        assert_eq!(fade_seconds(6, 200.0, 9.0), 3.0);
        assert_eq!(fade_seconds(6, 9.0, 0.0), 3.0);
        assert_eq!(fade_seconds(0, 200.0, 200.0), 0.0);
        assert_eq!(fade_seconds(99, 900.0, 900.0), f64::from(LONGEST));
    }

    #[test]
    fn receivers_and_exclusive_outputs_dont_fade() {
        let mut cfg = Config::default();
        assert!(can_fade(&cfg));
        assert_eq!(cfg.crossfade, 0, "off unless somebody wants it");
        cfg.player.passthrough = true;
        assert!(!can_fade(&cfg));
        cfg.player.passthrough = false;
        cfg.player.exclusive = true;
        assert!(!can_fade(&cfg));
    }

    fn playing(kinds: &[Kind], index: usize) -> Playback {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let mut pb = Playback::new(rt, std::ptr::null_mut());
        pb.queue = kinds
            .iter()
            .enumerate()
            .map(|(n, kind)| Item {
                id: n.to_string(),
                kind: *kind,
                ..Default::default()
            })
            .collect();
        pb.index = index;
        pb.current = Some(super::super::Current {
            item: pb.queue[index].clone(),
            loaded: true,
            ..Default::default()
        });
        pb
    }

    #[test]
    fn follows_shuffle_repeat_and_the_kind_of_media() {
        use Kind::{Audio, AudioBook, Movie};
        let mut pb = playing(&[Audio, Audio, Audio], 1);
        assert_eq!(pb.following(), Some(2));
        pb.repeat = Repeat::One;
        assert_eq!(pb.following(), Some(1));
        pb.repeat = Repeat::Off;
        pb.sleep = Some(Sleep::End);
        assert_eq!(pb.following(), None);
        let mut pb = playing(&[Audio, Audio], 1);
        assert_eq!(pb.following(), None);
        pb.repeat = Repeat::All;
        assert_eq!(pb.following(), Some(0));
        // Shuffling puts another song there.
        pb.repeat = Repeat::Off;
        pb.set_shuffle(true);
        assert_eq!((pb.index, pb.following()), (0, Some(1)));
        for other in [Movie, AudioBook] {
            assert_eq!(playing(&[other, Audio], 0).following(), None);
            assert_eq!(playing(&[Audio, other], 0).following(), None);
        }
        let mut pb = playing(&[Audio, Audio], 0);
        pb.playlist_item = Some("group".into());
        assert_eq!(pb.following(), None);
    }

    /// Plays the songs of `scripts/test_server.py` to their ends, once each way.
    #[test]
    #[ignore = "needs scripts/test_server.py and libmpv-2.dll"]
    fn songs_follow_and_fade_on_a_real_server() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let mut cfg = Config::default();
        let device = gstream_api::DeviceInfo {
            id: format!("gstream-ahead-{}", std::process::id()),
            ..cfg.device()
        };
        let guest = Client::new("http://127.0.0.1:8098", device).unwrap();
        let auth = rt.finish(guest.login("direct", "test")).unwrap().unwrap();
        let client = guest.with_session(&auth.access_token, &auth.user.id);
        let query = gstream_api::ItemQuery {
            kinds: "Audio",
            ..Default::default()
        };
        let songs = rt.finish(client.items(&query)).unwrap().unwrap().items;
        assert!(songs.len() >= 3);
        for (gapless, crossfade) in [(true, 0), (false, 3)] {
            (cfg.gapless, cfg.crossfade) = (gapless, crossfade);
            let mut pb = Playback::new(rt.clone(), std::ptr::null_mut());
            pb.policy = auth.user.policy.clone();
            let queue = crate::resolve::Queue {
                items: songs[..2].to_vec(),
                index: 0,
                start: 0.0,
            };
            pb.play(&client, &cfg, queue);
            let begin = Instant::now();
            let (mut lined_up, mut both, mut starts, mut closed) = (false, 0, 0, false);
            let mut sought = [false; 2];
            // The longest time without a playing engine between the two songs.
            let mut last = Instant::now();
            let mut gap = Duration::ZERO;
            while !closed && begin.elapsed() < Duration::from_secs(40) {
                for n in pb.tick(&client, &mut cfg) {
                    match n {
                        super::super::Notice::Loaded => starts += 1,
                        super::super::Notice::Closed => closed = true,
                        super::super::Notice::Error(e) => panic!("{e}"),
                        _ => {}
                    }
                }
                lined_up |= pb.ahead.lined_up;
                both += u32::from(pb.ahead.fading());
                let loaded = pb.current.as_ref().is_some_and(|c| c.loaded);
                if loaded && pb.state.position > 0.2 {
                    if sought[0] && !closed {
                        gap = gap.max(last.elapsed());
                    }
                    last = Instant::now();
                    // Seeking ends a fade, as it should.
                    if !sought[pb.index] && !pb.ahead.fading() {
                        sought[pb.index] = true;
                        let to = pb.duration() - 7.0;
                        pb.seek_now(to);
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            println!("gapless {gapless}, fade {crossfade}: gap {gap:?}, {both} steps with both");
            assert!(closed, "the queue didn't end");
            assert_eq!(starts, 2);
            assert_eq!(lined_up, gapless);
            // Three seconds of fading in steps of ten milliseconds.
            assert_eq!(both > 200, crossfade > 0, "{both}");
            assert!(gap < Duration::from_millis(1500), "{gap:?}");
        }
    }
}
