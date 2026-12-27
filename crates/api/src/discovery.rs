use std::time::Duration;

use serde::Deserialize;
use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout_at};

/// A server that answered on the local network.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Discovered {
    pub address: String,
    pub id: String,
    pub name: String,
}

/// Jellyfin's UDP auto-discovery (port 7359).
pub async fn discover(wait: Duration) -> Vec<Discovered> {
    let mut found: Vec<Discovered> = Vec::new();
    // A shout into the local network, which no proxy can carry.
    if crate::net::route() != crate::net::Route::Direct {
        return found;
    }
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await else {
        return found;
    };
    if socket.set_broadcast(true).is_err() {
        return found;
    }
    for target in ["255.255.255.255:7359", "127.0.0.1:7359"] {
        let _ = socket.send_to(b"Who is JellyfinServer?", target).await;
    }
    let deadline = Instant::now() + wait;
    let mut buf = [0; 2048];
    while let Ok(res) = timeout_at(deadline, socket.recv_from(&mut buf)).await {
        // Windows reports ICMP "port unreachable" as a receive error; keep listening.
        let Ok((n, _)) = res else { continue };
        if let Ok(d) = serde_json::from_slice::<Discovered>(&buf[..n])
            && !found.iter().any(|f| f.id == d.id)
        {
            found.push(d);
        }
    }
    found
}
