//! SyncPlay: keeps playback aligned with a group. The server decides, we follow its schedule.

use crate::i18n::{tr, tr_with};
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use gstream_api::models::{Item, SyncGroup, SyncQueue};
use gstream_api::{Client, Error, SyncCommand, SyncCommandKind, SyncUpdate, from_ticks};

use crate::config::Config;
use crate::playback::Playback;
use crate::task::{Load, Rt};

/// Differences below this are inaudible enough to not justify a seek.
const TOLERANCE: f64 = 0.4;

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
}

impl Sync {
    pub fn active(&self) -> bool {
        self.group.is_some()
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
                self.queue = q;
                let client = client.clone();
                self.items = rt.load(async move { client.items_by_id(&ids).await });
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

    pub fn tick(&mut self, rt: &Rt, client: &Client, cfg: &Config, pb: &mut Playback) {
        if !self.active() {
            return;
        }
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
        if let Some(Ok(items)) = self.items.take() {
            self.follow_queue(client, cfg, pb, items);
        }
        self.run_command(rt, client, pb);
        self.watch_buffering(rt, client, pb);
    }

    fn follow_queue(&mut self, client: &Client, cfg: &Config, pb: &mut Playback, items: Vec<Item>) {
        let entry = self.entry();
        let playing = usize::try_from(self.queue.playing_item_index)
            .ok()
            .and_then(|i| self.queue.playlist.get(i));
        let index = playing.and_then(|e| items.iter().position(|i| i.id == e.item_id));
        // A new group has nothing to play yet, what runs here can still be shared with it.
        let Some(index) = index else { return };
        pb.queue = items;
        if pb.playlist_item.as_deref() == Some(entry.as_str()) && pb.current.is_some() {
            pb.index = index;
            return;
        }
        pb.hold = true;
        self.waiting = true;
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

    #[test]
    fn clock_offset_ignores_symmetric_latency() {
        let t = |ms: i64| DateTime::from_timestamp_millis(1_700_000_000_000 + ms).unwrap();
        // Server is 5 s ahead, 40 ms each way, 10 ms processing.
        let (offset, rtt) = clock_sample(t(0), t(5040), t(5050), t(90));
        assert_eq!((offset.num_milliseconds(), rtt), (5000, 80));
    }
}
