//! The connection to the Discord app on this PC, over the named pipe it offers for that. Nothing
//! here goes to the internet, and nothing runs unless the user turned it on.
//!
//! Protocol: https://docs.discord.com/developers/topics/rpc. Frames are two little-endian
//! numbers, operation and length, followed by JSON.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eframe::egui::Context;
use gstream_api::Client;
use gstream_api::models::{Item, MediaSource};
use serde_json::{Value, json};
/// Discord is reached through a named pipe of Windows. Elsewhere the type only has to fit.
#[cfg(not(windows))]
use tokio::io::DuplexStream as NamedPipeClient;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
#[cfg(windows)]
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::playback::Playback;
use crate::presence::{Activity, Discord, Field, Media, Now, Share, compose, public_cover};
use crate::task::{Load, Rt};

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// Discord takes five updates in twenty seconds.
const PACE: Duration = Duration::from_secs(4);
/// How often to look for Discord while there is something to show.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    /// Discord isn't running.
    Missing,
    Connecting,
    Connected,
    /// What Discord didn't like, in its own words.
    Refused(String),
}

#[derive(Clone, Default, PartialEq)]
struct Want {
    /// Application id, `None` disconnects.
    app: Option<String>,
    activity: Option<Activity>,
}

struct Shared {
    status: Mutex<Status>,
    ctx: Context,
}

impl Shared {
    fn set(&self, s: Status) {
        let mut now = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        if *now != s {
            *now = s;
            drop(now);
            self.ctx.request_repaint();
        }
    }
}

pub struct Link {
    want: watch::Sender<Want>,
    shared: Arc<Shared>,
}

/// Without the number at the end. Development can point it at a stand-in.
fn pipe() -> String {
    #[cfg(debug_assertions)]
    if let Ok(name) = std::env::var("GSTREAM_DISCORD_PIPE") {
        return format!(r"\\.\pipe\{name}-");
    }
    r"\\.\pipe\discord-ipc-".into()
}

/// Ids are numbers of 17 to 20 digits.
pub fn is_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

impl Link {
    pub fn start(rt: &Rt) -> Self {
        Self::at(rt, pipe())
    }

    fn at(rt: &Rt, pipe: String) -> Self {
        let (want, rx) = watch::channel(Want::default());
        let shared = Arc::new(Shared {
            status: Mutex::default(),
            ctx: rt.ctx.clone(),
        });
        rt.spawn(run(rx, shared.clone(), pipe));
        Self { want, shared }
    }

    /// Without an id Discord forgets the activity and the connection ends, right away.
    pub fn set(&self, app: Option<&str>, activity: Option<Activity>) {
        let next = Want {
            app: app.map(Into::into),
            activity,
        };
        self.want.send_if_modified(|w| {
            let new = *w != next;
            if new {
                *w = next;
            }
            new
        });
    }

    pub fn status(&self) -> Status {
        let s = self.shared.status.lock();
        s.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Clears the activity and waits for that, before the app ends.
    pub async fn close(&self) {
        self.set(None, None);
        while self.status() != Status::Off {
            sleep(Duration::from_millis(5)).await;
        }
    }
}

enum Fail {
    Missing,
    Refused(String),
}

impl From<io::Error> for Fail {
    fn from(_: io::Error) -> Self {
        Self::Missing
    }
}

async fn run(mut want: watch::Receiver<Want>, shared: Arc<Shared>, pipe: String) {
    loop {
        let Some(app) = want.borrow_and_update().app.clone() else {
            shared.set(Status::Off);
            if want.changed().await.is_err() {
                return;
            }
            continue;
        };
        if shared.status.lock().is_ok_and(|s| *s != Status::Missing) {
            shared.set(Status::Connecting);
        }
        let result = match connect(&pipe, &app).await {
            Ok(io) => {
                log::info!("discord: connected");
                shared.set(Status::Connected);
                talk(io, &app, &mut want, &shared).await
            }
            Err(e) => Err(e),
        };
        match result {
            // Something else is wanted now.
            Ok(()) => continue,
            Err(Fail::Refused(why)) => {
                log::warn!("discord refused the connection");
                shared.set(Status::Refused(why));
                // Asking again won't change its mind.
                let other = want.wait_for(|w| w.app.as_ref() != Some(&app)).await;
                if other.is_err() {
                    return;
                }
                continue;
            }
            Err(Fail::Missing) => shared.set(Status::Missing),
        }
        let again = Instant::now() + PATIENCE;
        loop {
            let showing = want.borrow().activity.is_some();
            tokio::select! {
                changed = want.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let w = want.borrow();
                    if w.app.as_ref() != Some(&app) {
                        break;
                    }
                }
                () = sleep_until(again), if showing => break,
            }
        }
    }
}

type Frames = mpsc::Receiver<(u32, Value)>;

struct Io {
    frames: Frames,
    out: WriteHalf<NamedPipeClient>,
    /// Ends the reading together with the rest.
    reader: tokio::task::JoinHandle<()>,
}

impl Drop for Io {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// Several Discords can run at once, each with its own number.
#[cfg(windows)]
fn open(pipe: &str) -> Option<NamedPipeClient> {
    (0..10).find_map(|i| ClientOptions::new().open(format!("{pipe}{i}")).ok())
}

/// Android's Discord has no way in for other apps.
#[cfg(not(windows))]
fn open(_pipe: &str) -> Option<NamedPipeClient> {
    None
}

async fn connect(pipe: &str, app: &str) -> Result<Io, Fail> {
    let open = open(pipe);
    let (rd, mut out) = tokio::io::split(open.ok_or(Fail::Missing)?);
    let (tx, mut frames) = mpsc::channel(8);
    let reader = tokio::spawn(read(rd, tx));
    write(&mut out, HANDSHAKE, &json!({"v": 1, "client_id": app})).await?;
    let hello = timeout(Duration::from_secs(10), frames.recv()).await;
    let io = Io {
        frames,
        out,
        reader,
    };
    match hello {
        Ok(Some((FRAME, v))) if v["evt"] == "READY" => Ok(io),
        Ok(Some((_, v))) => Err(Fail::Refused(message(&v))),
        _ => Err(Fail::Missing),
    }
}

/// The text of an error, wherever it is.
fn message(v: &Value) -> String {
    let text = v["message"].as_str().or(v["data"]["message"].as_str());
    text.unwrap_or("?").chars().take(200).collect()
}

/// Keeps Discord up to date until the connection breaks or another one is wanted.
async fn talk(
    mut io: Io,
    app: &str,
    want: &mut watch::Receiver<Want>,
    shared: &Shared,
) -> Result<(), Fail> {
    let mut shown: Option<Activity> = None;
    let mut last: Option<Instant> = None;
    let mut nonce = 0u32;
    loop {
        let w = want.borrow_and_update().clone();
        let leaving = w.app.as_deref() != Some(app);
        let next = w.activity.filter(|_| !leaving);
        let mut later = None;
        let mut sent = false;
        if next != shown {
            let at = last.map_or_else(Instant::now, |t| t + PACE);
            // Hiding something never waits.
            if next.is_none() || at <= Instant::now() {
                nonce += 1;
                let command = json!({
                    "cmd": "SET_ACTIVITY",
                    "args": {
                        "pid": std::process::id(),
                        "activity": next.as_ref().map(Activity::to_json),
                    },
                    "nonce": nonce.to_string(),
                });
                write(&mut io.out, FRAME, &command).await?;
                shown = next;
                sent = true;
                last = Some(Instant::now());
            } else {
                later = Some(at);
            }
        }
        if leaving {
            if !sent {
                return Ok(());
            }
            // Its answer means that it is gone.
            let id = nonce.to_string();
            let _ = timeout(Duration::from_millis(400), async {
                while let Some((_, v)) = io.frames.recv().await {
                    if v["nonce"] == *id {
                        break;
                    }
                }
            })
            .await;
            return Ok(());
        }
        tokio::select! {
            changed = want.changed() => if changed.is_err() {
                return Ok(());
            },
            () = sleep_until(later.unwrap_or_else(Instant::now)), if later.is_some() => {}
            frame = io.frames.recv() => match frame {
                None => return Err(Fail::Missing),
                Some((PING, v)) => write(&mut io.out, PONG, &v).await?,
                Some((CLOSE, v)) => return Err(Fail::Refused(message(&v))),
                Some((_, v)) if v["evt"] == "ERROR" => {
                    log::warn!("discord refused an activity: code {}", v["data"]["code"]);
                    shared.set(Status::Refused(message(&v)));
                }
                Some((_, v)) if v["cmd"] == "SET_ACTIVITY" => shared.set(Status::Connected),
                Some(_) => {}
            },
        }
    }
}

async fn read(mut rd: ReadHalf<NamedPipeClient>, tx: mpsc::Sender<(u32, Value)>) {
    while let Ok(frame) = receive(&mut rd).await {
        if tx.send(frame).await.is_err() {
            return;
        }
    }
}

async fn receive(rd: &mut (impl AsyncRead + Unpin)) -> io::Result<(u32, Value)> {
    let op = rd.read_u32_le().await?;
    let size = rd.read_u32_le().await?;
    if size > 1 << 20 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; size as usize];
    rd.read_exact(&mut body).await?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

async fn write(out: &mut (impl AsyncWrite + Unpin), op: u32, v: &Value) -> io::Result<()> {
    let body = v.to_string();
    // In one piece, a pipe in message mode would tear it apart.
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend(op.to_le_bytes());
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body.as_bytes());
    out.write_all(&frame).await?;
    out.flush().await
}

// --- From the player to Discord ---

/// What is playing, with everything a template may ask for.
pub struct Playing {
    pub item: Item,
    source: MediaSource,
    position: f64,
    duration: f64,
    paused: bool,
    cover: Option<String>,
    libraries: Option<Vec<String>>,
    server: String,
}

impl Playing {
    pub fn now(&self) -> Now<'_> {
        Now {
            item: &self.item,
            source: Some(&self.source),
            position: self.position,
            duration: self.duration,
            paused: self.paused,
            cover: self.cover.as_deref(),
            libraries: self.libraries.as_deref(),
            server: &self.server,
            clock: chrono::Utc::now().timestamp(),
        }
    }
}

/// For the pages that show how it is going.
static STATE: Mutex<(Status, Option<Arc<Playing>>)> = Mutex::new((Status::Off, None));

pub fn status() -> Status {
    let s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    s.0.clone()
}

pub fn playing() -> Option<Arc<Playing>> {
    let s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    s.1.clone()
}

/// Questions about the item that only the server can answer.
#[derive(Default)]
struct Asked {
    item: String,
    since: Option<Instant>,
    covers: Load<Vec<String>>,
    above: Load<Vec<Item>>,
}

/// Follows playback. Costs nothing while it is turned off.
#[derive(Default)]
pub struct Feed {
    link: Option<Link>,
    cfg: Discord,
    asked: Asked,
    /// Item, paused, and when that was last looked at.
    seen: Option<(String, bool, Instant)>,
}

impl Feed {
    /// Call once per frame, with nothing while nobody is signed in.
    pub fn tick(&mut self, rt: &Rt, cfg: &Discord, player: Option<(&Client, &Playback)>) {
        let changed = self.cfg != *cfg;
        if changed {
            self.cfg = cfg.clone();
        }
        let app = cfg.id().filter(|_| cfg.enabled);
        if app.is_none() && self.link.is_none() {
            return;
        }
        let link = self.link.get_or_insert_with(|| Link::start(rt));
        let current = player.and_then(|(client, pb)| {
            let c = pb.current.as_ref().filter(|c| c.loaded)?;
            Some((client, pb, c))
        });
        let key = current.map(|(_, pb, c)| (c.item.id.clone(), pb.state.paused));
        let old = self.seen.as_ref().map(|(id, p, _)| (id.clone(), *p));
        let mut due = self
            .seen
            .as_ref()
            .is_some_and(|s| s.2.elapsed() >= Duration::from_secs(1));
        // Between two songs there is a moment without either.
        let opening = player.is_some_and(|p| p.1.current.is_some()) && current.is_none();
        due &= !opening;
        if changed || due || (key != old && !opening) {
            self.seen = key.map(|(id, paused)| (id, paused, Instant::now()));
            let playing = current.filter(|_| app.is_some()).map(|(client, pb, c)| {
                let detail = c.detail.ready().filter(|d| d.id == c.item.id);
                let item = detail.unwrap_or(&c.item).clone();
                self.asked.about(rt, client, cfg, &item);
                Playing {
                    cover: self.asked.covers.ready().and_then(|c| public_cover(c)),
                    libraries: self
                        .asked
                        .above
                        .ready()
                        .map(|a| a.iter().map(|i| i.id.clone()).collect()),
                    source: c.stream.source.clone(),
                    position: pb.state.position,
                    duration: pb.duration(),
                    paused: pb.state.paused,
                    server: client.base().to_owned(),
                    item,
                }
            });
            // The picture and the rest come in one update instead of two. Settings never wait,
            // they may be about hiding something.
            let detail = current.map(|c| &c.2.detail);
            if changed || playing.is_none() || self.asked.is_done(detail) {
                let activity = playing.as_ref().and_then(|p| compose(cfg, &p.now()));
                link.set(app, activity);
            }
            let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            s.1 = playing.map(Arc::new);
        }
        let status = link.status();
        let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        s.0 = status;
        if app.is_none() && s.0 == Status::Off {
            self.link = None;
            self.seen = None;
        }
    }

    /// Takes the activity back before the app ends.
    pub async fn close(&self) {
        if let Some(l) = &self.link {
            l.close().await;
        }
    }
}

impl Asked {
    fn about(&mut self, rt: &Rt, client: &Client, cfg: &Discord, item: &Item) {
        if self.item != item.id {
            *self = Self {
                item: item.id.clone(),
                since: Some(Instant::now()),
                ..Self::default()
            };
        }
        self.covers.poll();
        self.above.poll();
        let media = Media::of(item);
        if cfg.hush || cfg.privacy.share[media as usize] != Share::Everything {
            return;
        }
        if !cfg.privacy.libraries.is_empty() && self.above.is_idle() {
            let (client, id) = (client.clone(), item.id.clone());
            self.above = rt.fetch(async move { client.ancestors(&id).await });
        }
        // Whoever has the cover knows the film.
        let owner = match media {
            Media::Episode => &item.series_id,
            Media::Music if !item.album_id.is_empty() => &item.album_id,
            Media::Live => return,
            _ => &item.id,
        };
        let wanted = !cfg.privacy.hidden.contains(&Field::Picture) && !owner.is_empty();
        if wanted && self.covers.is_idle() {
            let (client, id) = (client.clone(), owner.clone());
            self.covers = rt.fetch(async move { client.public_covers(&id).await });
        }
    }

    fn is_done(&self, detail: Option<&Load<Item>>) -> bool {
        let open = self.covers.is_pending()
            || self.above.is_pending()
            || detail.is_some_and(Load::is_pending);
        !open
            || self
                .since
                .is_none_or(|s| s.elapsed() > Duration::from_secs(6))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    const APP: &str = "123456789012345678";

    fn activity(title: &str) -> Activity {
        Activity {
            details: title.into(),
            ..Default::default()
        }
    }

    async fn accept(name: &str) -> NamedPipeServer {
        let s = ServerOptions::new().create(format!("{name}0")).unwrap();
        s.connect().await.unwrap();
        s
    }

    async fn until(link: &Link, s: &Status) {
        timeout(Duration::from_secs(5), async {
            while link.status() != *s {
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{:?} instead of {s:?}", link.status()));
    }

    fn start(name: &str) -> (Rt, Link, String) {
        let rt = Rt::new(Context::default()).unwrap();
        let pipe = format!(r"\\.\pipe\gstream-test-{name}-{}-", std::process::id());
        let link = Link::at(&rt, pipe.clone());
        (rt, link, pipe)
    }

    #[test]
    fn shows_changes_and_hides_at_once() {
        let (rt, link, pipe) = start("talk");
        rt.block(async {
            link.set(Some(APP), Some(activity("one")));
            until(&link, &Status::Missing).await;
            // Discord starts later. A new title doesn't look for it before its time, so off and
            // on again does.
            link.set(None, None);
            until(&link, &Status::Off).await;
            // There before anybody looks for it, so the first try finds it.
            let mut s = ServerOptions::new().create(format!("{pipe}0")).unwrap();
            link.set(Some(APP), Some(activity("one")));
            s.connect().await.unwrap();
            let (op, v) = receive(&mut s).await.unwrap();
            assert_eq!((op, v["client_id"].as_str()), (HANDSHAKE, Some(APP)));
            assert_eq!(link.status(), Status::Connecting);
            let ready = json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}});
            write(&mut s, FRAME, &ready).await.unwrap();
            let (_, v) = receive(&mut s).await.unwrap();
            assert_eq!(v["cmd"], "SET_ACTIVITY");
            assert_eq!(v["args"]["pid"], std::process::id());
            assert_eq!(v["args"]["activity"]["details"], "one");
            until(&link, &Status::Connected).await;

            // Two quick changes become one, after a pause.
            let t = Instant::now();
            link.set(Some(APP), Some(activity("two")));
            sleep(Duration::from_millis(50)).await;
            link.set(Some(APP), Some(activity("three")));
            write(&mut s, PING, &json!({"n": 7})).await.unwrap();
            assert_eq!(receive(&mut s).await.unwrap(), (PONG, json!({"n": 7})));
            let (_, v) = receive(&mut s).await.unwrap();
            assert_eq!(v["args"]["activity"]["details"], "three");
            assert!(t.elapsed() > PACE - Duration::from_millis(500));
            // The same again isn't worth a message, hiding is and doesn't wait.
            link.set(Some(APP), Some(activity("three")));
            sleep(Duration::from_millis(50)).await;
            let t = Instant::now();
            link.set(None, None);
            let (_, v) = receive(&mut s).await.unwrap();
            assert_eq!(v["args"]["activity"], Value::Null);
            assert!(t.elapsed() < Duration::from_millis(200));
            let answer = json!({"cmd": "SET_ACTIVITY", "nonce": v["nonce"]});
            write(&mut s, FRAME, &answer).await.unwrap();
            until(&link, &Status::Off).await;
            assert!(receive(&mut s).await.is_err(), "still connected");
        });
    }

    #[test]
    fn a_wrong_id_is_not_tried_again() {
        let (rt, link, pipe) = start("refuse");
        rt.block(async {
            let server = accept(&pipe);
            link.set(Some(APP), None);
            let mut s = server.await;
            receive(&mut s).await.unwrap();
            let no = json!({"code": 4000, "message": "Invalid Client ID"});
            write(&mut s, CLOSE, &no).await.unwrap();
            until(&link, &Status::Refused("Invalid Client ID".into())).await;
            let next = ServerOptions::new().create(format!("{pipe}1")).unwrap();
            link.set(Some(APP), Some(activity("x")));
            let tried = timeout(Duration::from_millis(300), next.connect()).await;
            assert!(tried.is_err(), "asked again");
            // Ending the app doesn't hang.
            let t = Instant::now();
            link.close().await;
            assert!(t.elapsed() < Duration::from_secs(1));
        });
    }

    #[test]
    fn knows_ids() {
        assert!(is_id(APP));
        assert!(!is_id("") && !is_id("12345") && !is_id("12345678901234567x"));
    }
}
