//! Other sessions (remote control) and SyncPlay.

use reqwest::Method;
use serde_json::{Value, json};

use crate::client::Client;
use crate::error::Result;
use crate::models::*;
use crate::to_ticks;

impl Client {
    /// Announces this client as a remote-control target.
    pub async fn announce(&self) -> Result<()> {
        self.post(
            "/Sessions/Capabilities/Full",
            json!({
                "PlayableMediaTypes": ["Audio", "Video"],
                "SupportedCommands": [
                    "VolumeUp", "VolumeDown", "Mute", "Unmute", "ToggleMute", "SetVolume", "SetAudioStreamIndex",
                    "SetSubtitleStreamIndex", "ToggleFullscreen", "DisplayContent", "DisplayMessage", "GoHome",
                    "GoToSearch", "GoToSettings", "PlayState", "PlayNext", "Play", "ToggleStats"
                ],
                "SupportsMediaControl": true,
                "SupportsPersistentIdentifier": true,
            }),
        )
        .await
    }

    /// Devices of this user that can be controlled, without ourselves.
    pub async fn remote_targets(&self) -> Result<Vec<Session>> {
        let q = [
            ("controllableByUserId", self.user_id().to_owned()),
            ("activeWithinSeconds", "960".into()),
        ];
        let all: Vec<Session> = self.get("/Sessions", &q).await?;
        Ok(all
            .into_iter()
            .filter(|s| s.supports_remote_control && s.device_id != self.device_id())
            .collect())
    }

    pub async fn remote_play(
        &self,
        session: &str,
        items: &[String],
        index: usize,
        start: f64,
    ) -> Result<()> {
        let q = [
            ("playCommand", "PlayNow".to_owned()),
            ("itemIds", items.join(",")),
            ("startIndex", index.to_string()),
            ("startPositionTicks", to_ticks(start).to_string()),
        ];
        self.send(
            Method::POST,
            &format!("/Sessions/{session}/Playing"),
            &q,
            None,
        )
        .await
    }

    /// `command` is a `PlaystateCommand` such as `PlayPause` or `Stop`.
    pub async fn remote_command(&self, session: &str, command: &str) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/Sessions/{session}/Playing/{command}"),
            &[],
            None,
        )
        .await
    }

    // --- SyncPlay ---

    pub async fn sync_groups(&self) -> Result<Vec<SyncGroup>> {
        self.get("/SyncPlay/List", &[]).await
    }

    pub async fn sync_create(&self, name: &str) -> Result<()> {
        self.post("/SyncPlay/New", json!({ "GroupName": name }))
            .await
    }

    pub async fn sync_join(&self, group: &str) -> Result<()> {
        self.post("/SyncPlay/Join", json!({ "GroupId": group }))
            .await
    }

    /// Commands without arguments: `Leave`, `Pause`, `Unpause`, `Stop`.
    pub async fn sync_command(&self, command: &str) -> Result<()> {
        self.send(Method::POST, &format!("/SyncPlay/{command}"), &[], None)
            .await
    }

    /// Lets the group go on without us, or makes it wait for us again.
    pub async fn sync_ignore_wait(&self, ignore: bool) -> Result<()> {
        self.post("/SyncPlay/SetIgnoreWait", json!({ "IgnoreWait": ignore }))
            .await
    }

    /// Sessions that play something right now. The server only shows those of other users to
    /// administrators and to accounts that may control them.
    pub async fn playing_sessions(&self) -> Result<Vec<Session>> {
        let q = [("activeWithinSeconds", "600".to_owned())];
        let all: Vec<Session> = self.get("/Sessions", &q).await?;
        Ok(all
            .into_iter()
            .filter(|s| s.now_playing_item.is_some() && s.device_id != self.device_id())
            .collect())
    }

    pub async fn sync_seek(&self, position: f64) -> Result<()> {
        self.post(
            "/SyncPlay/Seek",
            json!({ "PositionTicks": to_ticks(position) }),
        )
        .await
    }

    pub async fn sync_queue(&self, items: &[String], index: usize, start: f64) -> Result<()> {
        let body = json!({ "PlayingQueue": items, "PlayingItemPosition": index, "StartPositionTicks": to_ticks(start) });
        self.post("/SyncPlay/SetNewQueue", body).await
    }

    /// `entry` is the queue entry that is playing now, so that simultaneous skips count once.
    pub async fn sync_skip(&self, forward: bool, entry: &str) -> Result<()> {
        let path = if forward {
            "/SyncPlay/NextItem"
        } else {
            "/SyncPlay/PreviousItem"
        };
        self.post(path, json!({ "PlaylistItemId": entry })).await
    }

    /// Tells the group whether we are stalled (`ready == false`) or could start.
    /// `when` is the server time in ISO 8601.
    pub async fn sync_state(
        &self,
        ready: bool,
        when: &str,
        position: f64,
        playing: bool,
        entry: &str,
    ) -> Result<()> {
        let body: Value = json!({ "When": when, "PositionTicks": to_ticks(position), "IsPlaying": playing, "PlaylistItemId": entry });
        self.post(
            if ready {
                "/SyncPlay/Ready"
            } else {
                "/SyncPlay/Buffering"
            },
            body,
        )
        .await
    }

    pub async fn sync_ping(&self, millis: i64) -> Result<()> {
        self.post("/SyncPlay/Ping", json!({ "Ping": millis })).await
    }

    pub async fn utc_time(&self) -> Result<UtcTime> {
        self.get("/GetUtcTime", &[]).await
    }
}
