//! The server's event WebSocket: remote control, library changes and SyncPlay.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::Value;
use tokio::time::{Instant, sleep, sleep_until};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest, http::HeaderValue};

use crate::client::{Client, strip_nulls};
use crate::from_ticks;
use crate::models::{SyncGroup, SyncQueue, UserData};
use crate::net;

#[derive(Clone, Debug, PartialEq)]
pub enum ServerEvent {
    Connected,
    Disconnected,
    /// Another client asks us to play.
    Play {
        items: Vec<String>,
        index: usize,
        start: f64,
        command: String,
    },
    /// `Pause`, `Unpause`, `PlayPause`, `Stop`, `Seek`, `NextTrack`, …
    Playstate {
        command: String,
        position: f64,
    },
    General {
        name: String,
        args: std::collections::HashMap<String, String>,
    },
    LibraryChanged,
    UserData(Vec<UserData>),
    Sync(SyncUpdate),
    SyncCommand(SyncCommand),
    TimersChanged,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncUpdate {
    Joined(SyncGroup),
    Left,
    UserJoined(String),
    UserLeft(String),
    Queue(SyncQueue),
    State(String),
    Denied(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncCommandKind {
    Unpause,
    Pause,
    Seek,
    Stop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncCommand {
    pub kind: SyncCommandKind,
    /// Server time (ISO 8601) at which to execute.
    pub when: String,
    pub position: f64,
    pub entry: String,
}

/// Runs until `on_event` returns false, reconnecting with backoff.
pub async fn listen(client: Client, on_event: impl Fn(ServerEvent) -> bool + Send) {
    let mut backoff = 2;
    loop {
        let started = Instant::now();
        if let Err(Closed) = connection(&client, &on_event).await {
            return;
        }
        if !on_event(ServerEvent::Disconnected) {
            return;
        }
        backoff = if started.elapsed() > Duration::from_secs(60) {
            2
        } else {
            (backoff * 2).min(60)
        };
        // A new route is worth trying at once.
        tokio::select! {
            () = sleep(Duration::from_secs(backoff)) => {}
            () = net::changed(net::epoch()) => backoff = 2,
        }
    }
}

/// The receiver is gone.
struct Closed;

async fn connection(
    client: &Client,
    on_event: &(impl Fn(ServerEvent) -> bool + Send),
) -> Result<(), Closed> {
    // "http" -> "ws", "https" -> "wss"
    let url = format!(
        "{}/socket?deviceId={}",
        client.base().replacen("http", "ws", 1),
        client.device_id()
    );
    let address = url.clone();
    let Ok(mut req) = url.into_client_request() else {
        return Ok(());
    };
    let Ok(auth) = HeaderValue::from_str(&client.authorization()) else {
        return Ok(());
    };
    req.headers_mut().insert("Authorization", auth);
    let epoch = net::epoch();
    let open = async {
        let url = reqwest::Url::parse(&address).ok()?;
        let (tcp, tls) = net::connect(&url).await.ok()?;
        let _ = tcp.set_nodelay(true);
        tokio_tungstenite::client_async_tls_with_config(req, tcp, None, tls)
            .await
            .ok()
    };
    let opened = tokio::select! {
        biased;
        () = net::changed(epoch) => None,
        ws = open => ws,
    };
    let Some((mut ws, _)) = opened else {
        log::info!("event socket unavailable");
        return Ok(());
    };
    if !on_event(ServerEvent::Connected) {
        return Err(Closed);
    }
    let mut interval = Duration::from_secs(30);
    let mut next_ping = Instant::now() + interval;
    let changed = net::changed(epoch);
    tokio::pin!(changed);
    loop {
        tokio::select! {
            biased;
            // Belongs to a route that isn't used any more.
            () = &mut changed => return Ok(()),
            () = sleep_until(next_ping) => {
                next_ping = Instant::now() + interval;
                if ws.send(Message::text(r#"{"MessageType":"KeepAlive"}"#)).await.is_err() {
                    return Ok(());
                }
            }
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    let Ok(mut v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                    strip_nulls(&mut v);
                    // Types only, never contents.
                    log::debug!("event {} {}", v["MessageType"], v["Data"]["Type"].as_str().or(v["Data"]["Command"].as_str()).unwrap_or_default());
                    if v["MessageType"] == "ForceKeepAlive" {
                        interval = Duration::from_secs(v["Data"].as_u64().unwrap_or(60).max(10) / 2);
                        next_ping = Instant::now();
                    } else if let Some(ev) = parse(v)
                        && !on_event(ev) {
                            return Err(Closed);
                        }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(()),
                Some(Ok(_)) => {}
            }
        }
    }
}

fn de<T: for<'a> Deserialize<'a> + Default>(v: &Value) -> T {
    T::deserialize(v).unwrap_or_default()
}

fn parse(v: Value) -> Option<ServerEvent> {
    let d = &v["Data"];
    let text = |k: &str| d[k].as_str().unwrap_or_default().to_owned();
    let ticks = |k: &str| from_ticks(d[k].as_i64().unwrap_or(0));
    Some(match v["MessageType"].as_str()? {
        "Play" => ServerEvent::Play {
            items: de(&d["ItemIds"]),
            index: d["StartIndex"].as_u64().unwrap_or(0) as usize,
            start: ticks("StartPositionTicks"),
            command: text("PlayCommand"),
        },
        "Playstate" => ServerEvent::Playstate {
            command: text("Command"),
            position: ticks("SeekPositionTicks"),
        },
        "GeneralCommand" => ServerEvent::General {
            name: text("Name"),
            args: de(&d["Arguments"]),
        },
        "LibraryChanged" => ServerEvent::LibraryChanged,
        "UserDataChanged" => ServerEvent::UserData(de(&d["UserDataList"])),
        "TimerCreated" | "TimerCancelled" | "SeriesTimerCreated" | "SeriesTimerCancelled" => {
            ServerEvent::TimersChanged
        }
        "SyncPlayCommand" => ServerEvent::SyncCommand(SyncCommand {
            kind: match d["Command"].as_str()? {
                "Unpause" => SyncCommandKind::Unpause,
                "Pause" => SyncCommandKind::Pause,
                "Seek" => SyncCommandKind::Seek,
                "Stop" => SyncCommandKind::Stop,
                _ => return None,
            },
            when: text("When"),
            position: ticks("PositionTicks"),
            entry: text("PlaylistItemId"),
        }),
        "SyncPlayGroupUpdate" => {
            let inner = &d["Data"];
            let name = || inner.as_str().unwrap_or_default().to_owned();
            ServerEvent::Sync(match d["Type"].as_str()? {
                "GroupJoined" => SyncUpdate::Joined(de(inner)),
                "GroupLeft" | "NotInGroup" => SyncUpdate::Left,
                "UserJoined" => SyncUpdate::UserJoined(name()),
                "UserLeft" => SyncUpdate::UserLeft(name()),
                "PlayQueue" => SyncUpdate::Queue(de(inner)),
                "StateUpdate" => {
                    SyncUpdate::State(inner["State"].as_str().unwrap_or_default().to_owned())
                }
                "GroupDoesNotExist" => SyncUpdate::Denied("This group no longer exists."),
                "LibraryAccessDenied" => {
                    SyncUpdate::Denied("You don't have access to what this group is watching.")
                }
                _ => return None,
            })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_remote_control() {
        let ev = parse(
            json!({"MessageType":"Play","Data":{"ItemIds":["a","b"],"StartIndex":1,"StartPositionTicks":20000000,"PlayCommand":"PlayNow"}}),
        );
        assert_eq!(
            ev,
            Some(ServerEvent::Play {
                items: vec!["a".into(), "b".into()],
                index: 1,
                start: 2.0,
                command: "PlayNow".into()
            })
        );
        assert_eq!(parse(json!({"MessageType":"Unheard"})), None);
        assert_eq!(parse(json!({})), None);
    }

    #[test]
    fn parses_syncplay() {
        let q = parse(
            json!({"MessageType":"SyncPlayGroupUpdate","Data":{"GroupId":"g","Type":"PlayQueue","Data":{
            "Reason":"NewPlaylist","Playlist":[{"ItemId":"i","PlaylistItemId":"p"}],"PlayingItemIndex":0,"StartPositionTicks":0,"IsPlaying":true}}}),
        );
        let Some(ServerEvent::Sync(SyncUpdate::Queue(q))) = q else {
            panic!()
        };
        assert_eq!(
            (q.playlist[0].playlist_item_id.as_str(), q.is_playing),
            ("p", true)
        );
        let c = parse(
            json!({"MessageType":"SyncPlayCommand","Data":{"Command":"Unpause","When":"2026-01-01T00:00:00Z","PositionTicks":10000000}}),
        );
        assert!(matches!(
            c,
            Some(ServerEvent::SyncCommand(SyncCommand {
                kind: SyncCommandKind::Unpause,
                position: 1.0,
                ..
            }))
        ));
    }
}
