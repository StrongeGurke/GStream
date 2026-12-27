//! SyncPlay: keeps playback aligned with a group. The server decides, we follow its schedule.

use crate::i18n::{tr, tr_with};
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use gstream_api::models::{Item, Session, SyncGroup, SyncQueue};
use gstream_api::{Client, Error, SyncCommand, SyncCommandKind, SyncUpdate, from_ticks};

use crate::config::Config;
use crate::playback::Playback;
use crate::task::{Load, Rt};

/// Differences below this are inaudible enough to not justify a seek.
const TOLERANCE: f64 = 0.4;

/// A group as it is offered for joining.
pub struct GroupCard {
    pub group: SyncGroup,
    /// What a member plays, if the server lets this account see it.
    pub watching: Option<Watching>,
}

pub struct Watching {
    pub item: Item,
    pub position: f64,
    pub paused: bool,
}

/// The groups of the server, those that watch something first.
pub async fn groups(client: Client) -> Result<Vec<GroupCard>, Error> {
    let groups = client.sync_groups().await?;
    // Only nice to have.
    let sessions = if groups.is_empty() {
        Vec::new()
    } else {
        client.playing_sessions().await.unwrap_or_default()
    };
    Ok(cards(groups, &sessions))
}

fn cards(groups: Vec<SyncGroup>, sessions: &[Session]) -> Vec<GroupCard> {
    let mut cards: Vec<GroupCard> = groups
        .into_iter()
        .map(|group| {
            let watching = sessions
                .iter()
                .filter(|s| group.state != "Idle" && group.participants.contains(&s.user_name))
                .find_map(|s| {
                    Some(Watching {
                        item: (**s.now_playing_item.as_ref()?).clone(),
                        position: from_ticks(s.play_state.position_ticks),
                        paused: group.state == "Paused" || s.play_state.is_paused,
                    })
                });
            GroupCard { group, watching }
        })
        .collect();
    cards.sort_by_key(|c| (c.group.state == "Idle", c.watching.is_none()));
    cards
}

/// The titles of the group's queue that this account can open, the current one among them.
async fn queued(client: Client, ids: Vec<String>, current: usize) -> Result<Vec<Item>, Error> {
    let mut items = client.items_by_id(&ids).await?;
    if let Some(id) = ids.get(current)
        && !items.iter().any(|i| i.id == *id)
    {
        // Lists leave out some titles, such as another version of a film.
        let item = client.item(id).await?;
        let at = ids[..current]
            .iter()
            .filter(|id| items.iter().any(|i| i.id == **id))
            .count();
        items.insert(at, item);
    }
    Ok(items)
}

#[derive(Default)]
pub struct Sync {
    pub group: Option<SyncGroup>,
    pub state: String,
    queue: SyncQueue,
    items: Load<Vec<Item>>,
    /// Server clock minus local clock, and round trip.
    clock: Load<(TimeDelta, i64)>,
    offset: TimeDelta,
    clock_at: Option<Instant>,
    pending: Option<(SyncCommand, DateTime<Utc>)>,
    /// We told the group that we are buffering.
    stalled: Option<Instant>,
    waiting: bool,
    /// What the group plays was opened here, and is still open.
    following: bool,
    /// The group was told to go on without us.
    ignoring: bool,
    /// Why this computer doesn't play what the group plays.
    pub problem: Option<String>,
    /// Group to go back into once the connection is there again.
    rejoin: Option<String>,
}

impl Sync {
    pub fn active(&self) -> bool {
        self.group.is_some()
    }

    /// The connection is gone, and with it the membership.
    pub fn lost(&mut self) {
        *self = Self {
            rejoin: self.group.take().map(|g| g.group_id),
            ..Self::default()
        };
    }

    pub fn reconnected(&mut self, rt: &Rt, client: &Client) {
        if let Some(id) = self.rejoin.take() {
            let client = client.clone();
            rt.spawn(async move { drop(client.sync_join(&id).await) });
        }
    }

    /// Something is queued, but not open here.
    pub fn can_catch_up(&self) -> bool {
        !self.following && !self.queue.playlist.is_empty()
    }

    fn ignore_wait(&mut self, rt: &Rt, client: &Client, ignore: bool) {
        if self.ignoring != ignore {
            self.ignoring = ignore;
            let client = client.clone();
            rt.spawn(async move { drop(client.sync_ignore_wait(ignore).await) });
        }
    }

    pub fn entry(&self) -> String {
        usize::try_from(self.queue.playing_item_index)
            .ok()
            .and_then(|i| self.queue.playlist.get(i))
            .map(|e| e.playlist_item_id.clone())
            .unwrap_or_default()
    }

    fn server_now(&self) -> DateTime<Utc> {
        Utc::now() + self.offset
    }

    /// Returns a message for the user.
    pub fn on_update(
        &mut self,
        u: SyncUpdate,
        rt: &Rt,
        client: &Client,
        pb: &mut Playback,
    ) -> Option<String> {
        match u {
            SyncUpdate::Joined(g) => {
                let msg = tr_with("Joined {group_name}", &[("group_name", &g.group_name)]);
                self.group = Some(g);
                self.clock_at = None;
                pb.group = Some(client.clone());
                Some(msg)
            }
            SyncUpdate::Left => {
                let was = self.group.is_some();
                *self = Self::default();
                pb.playlist_item = None;
                pb.group = None;
                pb.hold = false;
                was.then(|| tr("Left the group").into())
            }
            SyncUpdate::UserJoined(name) => {
                if let Some(g) = self
                    .group
                    .as_mut()
                    .filter(|g| !g.participants.contains(&name))
                {
                    g.participants.push(name.clone());
                }
                Some(tr_with("{name} joined", &[("name", &name)]))
            }
            SyncUpdate::UserLeft(name) => {
                if let Some(g) = &mut self.group {
                    g.participants.retain(|p| *p != name);
                }
                Some(tr_with("{name} left", &[("name", &name)]))
            }
            SyncUpdate::State(s) => {
                self.state = s;
                None
            }
            SyncUpdate::Denied(why) => Some(why.into()),
            SyncUpdate::Queue(q) => {
                let ids: Vec<String> = q.playlist.iter().map(|e| e.item_id.clone()).collect();
                let current = usize::try_from(q.playing_item_index).unwrap_or(usize::MAX);
                self.queue = q;
                self.problem = None;
                self.items = rt.load(queued(client.clone(), ids, current));
                None
            }
        }
    }

    pub fn on_command(&mut self, c: SyncCommand) {
        let when = DateTime::parse_from_rfc3339(&c.when)
            .map_or_else(|_| self.server_now(), |t| t.with_timezone(&Utc));
        self.pending = Some((c, when));
    }

    /// The engine has the file open and paused at the right spot.
    pub fn on_loaded(&mut self, rt: &Rt, client: &Client, pb: &Playback) {
        if self.active() {
            self.waiting = false;
            self.problem = None;
            self.ignore_wait(rt, client, false);
            self.tell(rt, client, pb, true);
        }
    }

    fn tell(&self, rt: &Rt, client: &Client, pb: &Playback, ready: bool) {
        let (client, entry) = (client.clone(), self.entry());
        let when = self
            .server_now()
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        let (position, playing) = (pb.state.position, !pb.state.paused);
        rt.spawn(async move {
            drop(
                client
                    .sync_state(ready, &when, position, playing, &entry)
                    .await,
            )
        });
    }

    /// Returns a message for the user.
    pub fn tick(
        &mut self,
        rt: &Rt,
        client: &Client,
        cfg: &Config,
        pb: &mut Playback,
    ) -> Option<String> {
        if !self.active() {
            return None;
        }
        let mut message = None;
        if self
            .clock_at
            .is_none_or(|t| t.elapsed() > Duration::from_secs(60))
        {
            self.clock_at = Some(Instant::now());
            let client = client.clone();
            self.clock = rt.load(async move { measure_clock(&client).await });
        }
        if let Some(Ok((offset, _))) = self.clock.take() {
            self.offset = offset;
        }
        match self.items.take() {
            Some(Ok(items)) => self.follow_queue(rt, client, cfg, pb, items),
            Some(Err(e)) => {
                let why = match e {
                    Error::NotFound | Error::Forbidden => tr(
                        "What the group is watching isn't in your library, or your account isn't allowed to see it.",
                    )
                    .to_owned(),
                    e => tr_with(
                        "Couldn't load what the group is watching: {why}",
                        &[("why", &crate::i18n::error(&e))],
                    ),
                };
                // Nobody else should wait for a title that never opens here.
                self.ignore_wait(rt, client, true);
                self.following = false;
                self.problem = Some(why.clone());
                message = Some(why);
            }
            None => {}
        }
        // Stopped here, or it doesn't play here: the others go on.
        if self.following && (pb.current.is_none() || pb.failure.is_some()) {
            self.following = pb.current.is_some();
            self.ignore_wait(rt, client, true);
        }
        self.run_command(rt, client, pb);
        self.watch_buffering(rt, client, pb);
        message
    }

    fn follow_queue(
        &mut self,
        rt: &Rt,
        client: &Client,
        cfg: &Config,
        pb: &mut Playback,
        items: Vec<Item>,
    ) {
        let entry = self.entry();
        let playing = usize::try_from(self.queue.playing_item_index)
            .ok()
            .and_then(|i| self.queue.playlist.get(i));
        let index = playing.and_then(|e| items.iter().position(|i| i.id == e.item_id));
        // A new group has nothing to play yet, what runs here can still be shared with it.
        let Some(index) = index else { return };
        pb.queue = items;
        self.following = true;
        if pb.playlist_item.as_deref() == Some(entry.as_str()) && pb.current.is_some() {
            pb.index = index;
            return;
        }
        pb.hold = true;
        self.waiting = true;
        self.ignore_wait(rt, client, false);
        pb.open(
            client,
            cfg,
            index,
            from_ticks(self.queue.start_position_ticks),
        );
        pb.playlist_item = Some(entry);
    }

    fn run_command(&mut self, rt: &Rt, client: &Client, pb: &mut Playback) {
        let Some((cmd, when)) = &self.pending else {
            return;
        };
        // Joining an idle group comes with a stop, which must not hit what is played next.
        if cmd.kind == SyncCommandKind::Stop && pb.current.is_none() {
            self.pending = None;
            return;
        }
        let wait = *when - self.server_now();
        if !pb.current.as_ref().is_some_and(|c| c.loaded) {
            return;
        }
        if wait > TimeDelta::milliseconds(4) {
            rt.ctx
                .request_repaint_after(wait.to_std().unwrap_or_default());
            return;
        }
        let Some((cmd, _)) = self.pending.take() else {
            return;
        };
        match cmd.kind {
            SyncCommandKind::Unpause => {
                // We may be late: aim for where the group is by now.
                let target = cmd.position - wait.num_milliseconds() as f64 / 1000.0;
                if (pb.state.position - target).abs() > TOLERANCE {
                    pb.seek_now(target);
                }
                pb.hold = false;
                pb.pause_now(false);
            }
            SyncCommandKind::Pause => {
                pb.pause_now(true);
                if (pb.state.position - cmd.position).abs() > TOLERANCE {
                    pb.seek_now(cmd.position);
                }
            }
            SyncCommandKind::Seek => {
                pb.pause_now(true);
                pb.seek_now(cmd.position);
                // Report ready as soon as the seek is through, see `watch_buffering`.
                self.waiting = true;
                self.stalled = Some(Instant::now());
            }
            SyncCommandKind::Stop => pb.stop(client),
        }
    }

    fn watch_buffering(&mut self, rt: &Rt, client: &Client, pb: &Playback) {
        if !pb.current.as_ref().is_some_and(|c| c.loaded) {
            return;
        }
        let busy = pb.state.buffering || pb.state.seeking;
        match (busy, self.stalled) {
            (true, None) => self.stalled = Some(Instant::now()),
            (true, Some(t)) if !self.waiting && t.elapsed() > Duration::from_secs(1) => {
                self.waiting = true;
                self.tell(rt, client, pb, false);
            }
            (false, Some(_)) => {
                self.stalled = None;
                if std::mem::take(&mut self.waiting) {
                    self.tell(rt, client, pb, true);
                }
            }
            _ => {}
        }
    }
}

/// NTP-style estimate, using the fastest of a few samples.
async fn measure_clock(client: &Client) -> Result<(TimeDelta, i64), Error> {
    let mut best: Option<(TimeDelta, i64)> = None;
    for _ in 0..4 {
        let sent = Utc::now();
        let t = client.utc_time().await?;
        let received = Utc::now();
        let parse = |s: &str| DateTime::parse_from_rfc3339(s).map(|t| t.with_timezone(&Utc));
        let (Ok(a), Ok(b)) = (
            parse(&t.request_reception_time),
            parse(&t.response_transmission_time),
        ) else {
            return Err(Error::Decode("time".into()));
        };
        let sample = clock_sample(sent, a, b, received);
        if best.is_none_or(|b| sample.1 < b.1) {
            best = Some(sample);
        }
    }
    let best = best.ok_or(Error::Timeout)?;
    let _ = client.sync_ping(best.1 / 2).await;
    Ok(best)
}

fn clock_sample(
    sent: DateTime<Utc>,
    a: DateTime<Utc>,
    b: DateTime<Utc>,
    received: DateTime<Utc>,
) -> (TimeDelta, i64) {
    (
        ((a - sent) + (b - received)) / 2,
        ((received - sent) - (b - a)).num_milliseconds(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::Notice;
    use gstream_api::{ItemQuery, ServerEvent, listen};

    #[test]
    fn cards_show_what_members_play() {
        let group = |id: &str, state: &str, who: &str| SyncGroup {
            group_id: id.into(),
            state: state.into(),
            participants: vec![who.into()],
            ..Default::default()
        };
        let session = Session {
            user_name: "ann".into(),
            now_playing_item: Some(Box::new(Item {
                name: "Film".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        let groups = vec![group("idle", "Idle", "ann"), group("on", "Playing", "ann")];
        let cards = cards(groups, &[session]);
        assert_eq!(cards[0].group.group_id, "on");
        assert_eq!(cards[0].watching.as_ref().unwrap().item.name, "Film");
        assert!(cards[1].watching.is_none());
    }

    #[test]
    fn clock_offset_ignores_symmetric_latency() {
        let t = |ms: i64| DateTime::from_timestamp_millis(1_700_000_000_000 + ms).unwrap();
        // Server is 5 s ahead, 40 ms each way, 10 ms processing.
        let (offset, rtt) = clock_sample(t(0), t(5040), t(5050), t(90));
        assert_eq!((offset.num_milliseconds(), rtt), (5000, 80));
    }

    /// One signed-in client with its player, fed like `App::tick` does it.
    struct Member {
        rt: Rt,
        client: Client,
        cfg: Config,
        sync: Sync,
        pb: Playback,
        events: std::sync::mpsc::Receiver<ServerEvent>,
        connected: bool,
        messages: Vec<String>,
    }

    impl Member {
        fn new(rt: &Rt, name: &str) -> Self {
            let cfg = Config::default();
            let device = gstream_api::DeviceInfo {
                id: format!("gstream-sync-{name}-{}", std::process::id()),
                ..cfg.device()
            };
            let guest = Client::new("http://127.0.0.1:8098", device).unwrap();
            let auth = rt.finish(guest.login(name, "test")).unwrap().unwrap();
            let client = guest.with_session(&auth.access_token, &auth.user.id);
            let (tx, events) = std::sync::mpsc::channel();
            let listening = client.clone();
            rt.spawn(async move { listen(listening, move |e| tx.send(e).is_ok()).await });
            let mut pb = Playback::new(rt.clone(), std::ptr::null_mut());
            pb.policy = auth.user.policy;
            Self {
                rt: rt.clone(),
                client,
                cfg,
                sync: Sync::default(),
                pb,
                events,
                connected: false,
                messages: Vec::new(),
            }
        }

        fn pump(&mut self) {
            let (rt, client) = (&self.rt, &self.client);
            while let Ok(e) = self.events.try_recv() {
                match e {
                    ServerEvent::Connected => self.connected = true,
                    ServerEvent::Sync(u) => {
                        self.messages
                            .extend(self.sync.on_update(u, rt, client, &mut self.pb));
                    }
                    ServerEvent::SyncCommand(c) => self.sync.on_command(c),
                    _ => {}
                }
            }
            for n in self.pb.tick(client, &mut self.cfg) {
                match n {
                    Notice::Loaded => self.sync.on_loaded(rt, client, &self.pb),
                    Notice::Error(e) => self.messages.push(e),
                    _ => {}
                }
            }
            self.messages
                .extend(self.sync.tick(rt, client, &self.cfg, &mut self.pb));
        }

        fn playing(&self, id: &str) -> bool {
            let loaded = self
                .pb
                .current
                .as_ref()
                .is_some_and(|c| c.loaded && c.item.id == id);
            loaded && !self.pb.state.paused && !self.pb.state.buffering
        }

        fn request<T: Send + 'static>(
            &self,
            f: impl Future<Output = Result<T, Error>> + Send + 'static,
        ) -> T {
            self.rt.finish(f).unwrap().unwrap()
        }
    }

    #[track_caller]
    fn until(what: &str, a: &mut Member, b: &mut Member, ok: impl Fn(&Member, &Member) -> bool) {
        let start = Instant::now();
        // Only what stays true for a moment counts: the group pauses and resumes on the way.
        let mut since: Option<Instant> = None;
        while since.is_none_or(|t| t.elapsed() < Duration::from_millis(700)) {
            a.pump();
            b.pump();
            if ok(a, b) {
                since.get_or_insert_with(Instant::now);
            } else {
                since = None;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "{what}: host {:?} at {:.1} {:?}, guest {:?} at {:.1} {:?}",
                a.pb.current.as_ref().map(|c| &c.item.name),
                a.pb.state.position,
                a.messages,
                b.pb.current.as_ref().map(|c| &c.item.name),
                b.pb.state.position,
                b.messages,
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("ok  {what}  ({:.1} s)", start.elapsed().as_secs_f32());
    }

    /// Two accounts watch together: joining, films, episodes, pause, seek and leaving playback.
    #[test]
    #[ignore = "needs scripts/test_server.py and libmpv-2.dll"]
    fn two_accounts_watch_together() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let mut host = Member::new(&rt, "full");
        let mut guest = Member::new(&rt, "direct");
        let find = |m: &Member, kinds: &'static str| {
            let c = m.client.clone();
            let query = ItemQuery {
                kinds,
                ..Default::default()
            };
            m.request(async move { c.items(&query).await }).items
        };
        let movie = find(&host, "Movie")
            .into_iter()
            .find(|i| i.name.starts_with("H264 AAC"))
            .unwrap()
            .id;
        let mut episodes = find(&host, "Episode");
        episodes.sort_by_key(|e| (e.parent_index_number, e.index_number));
        let episodes: Vec<String> = episodes.into_iter().map(|e| e.id).collect();
        assert!(episodes.len() >= 3, "test library incomplete");
        let together =
            |a: &Member, b: &Member| (a.pb.state.position - b.pb.state.position).abs() < 1.5;

        until("both listen", &mut host, &mut guest, |a, b| {
            a.connected && b.connected
        });
        let name = format!("Test {}", std::process::id());
        let (c, n) = (host.client.clone(), name.clone());
        host.request(async move { c.sync_create(&n).await });
        until("the group exists", &mut host, &mut guest, |a, _| {
            a.sync.active()
        });

        let cards = guest.request(groups(guest.client.clone()));
        let card = cards.iter().find(|c| c.group.group_name == name).unwrap();
        assert_eq!(card.group.state, "Idle");
        let id = card.group.group_id.clone();
        let join = |m: &Member| {
            let (c, id) = (m.client.clone(), id.clone());
            m.request(async move { c.sync_join(&id).await });
        };
        join(&guest);
        until("waits in an idle group", &mut host, &mut guest, |_, b| {
            b.sync.active() && b.pb.current.is_none() && b.sync.problem.is_none()
        });

        let queue = |m: &Member, ids: Vec<String>, index: usize| {
            let c = m.client.clone();
            m.request(async move { c.sync_queue(&ids, index, 0.0).await });
        };
        queue(&host, vec![movie.clone()], 0);
        until("the film opens on both", &mut host, &mut guest, |a, b| {
            a.playing(&movie) && b.playing(&movie) && together(a, b)
        });

        host.pb.set_paused(true);
        until("pause", &mut host, &mut guest, |a, b| {
            a.pb.state.paused && b.pb.state.paused && together(a, b)
        });
        host.pb.set_paused(false);
        until("resume", &mut host, &mut guest, |a, b| {
            a.playing(&movie) && b.playing(&movie)
        });
        host.pb.seek(30.0);
        until("seek", &mut host, &mut guest, |a, b| {
            a.playing(&movie) && b.playing(&movie) && together(a, b) && b.pb.state.position >= 30.0
        });

        let c = guest.client.clone();
        guest.request(async move { c.sync_command("Leave").await });
        guest.pb.stop(&guest.client.clone());
        until("left", &mut host, &mut guest, |_, b| !b.sync.active());
        join(&guest);
        until(
            "joins in the middle of a film",
            &mut host,
            &mut guest,
            |a, b| {
                a.playing(&movie)
                    && b.playing(&movie)
                    && together(a, b)
                    && b.pb.state.position > 30.0
            },
        );

        queue(&host, episodes.clone(), 1);
        until(
            "an episode in the middle of its season",
            &mut host,
            &mut guest,
            |a, b| a.playing(&episodes[1]) && b.playing(&episodes[1]),
        );
        host.pb.next(&host.client.clone(), &host.cfg);
        until("next episode", &mut host, &mut guest, |a, b| {
            a.playing(&episodes[2]) && b.playing(&episodes[2])
        });

        guest.pb.stop(&guest.client.clone());
        until("guest closed the player", &mut host, &mut guest, |_, b| {
            b.sync.can_catch_up()
        });
        host.pb.seek(10.0);
        until("the host goes on alone", &mut host, &mut guest, |a, b| {
            a.playing(&episodes[2]) && a.pb.state.position >= 10.0 && b.pb.current.is_none()
        });
        join(&guest);
        until("watch along again", &mut host, &mut guest, |a, b| {
            a.playing(&episodes[2]) && b.playing(&episodes[2]) && together(a, b)
        });
        host.pb.set_paused(true);
        until("and waited for again", &mut host, &mut guest, |a, b| {
            a.pb.state.paused && b.pb.state.paused
        });

        for m in [&guest, &host] {
            let c = m.client.clone();
            m.request(async move { c.sync_command("Leave").await });
        }
    }
}
