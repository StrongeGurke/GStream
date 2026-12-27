//! Against the real Tor network and Jellyfin's public demo server:
//! `cargo test -p gstream-tor --test network -- --ignored --nocapture`

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::process::Command;
use std::time::{Duration, Instant};

use gstream_api::net::{self, Route};
use gstream_api::{Client, DeviceInfo, Error, ItemQuery, ServerEvent};
use gstream_tor::{Options, Status, Tor};

fn device() -> DeviceInfo {
    DeviceInfo {
        name: "Test".into(),
        id: "gstream-tor-test".into(),
        version: "0.0.0",
    }
}

/// Everything this process is connected to outside of the PC.
fn connections() -> BTreeSet<IpAddr> {
    let out = Command::new("netstat")
        .args(["-ano", "-p", "TCP"])
        .output()
        .unwrap();
    let pid = std::process::id().to_string();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            (p.last() == Some(&pid.as_str())).then(|| p.get(2)?.rsplit_once(':')?.0.parse().ok())?
        })
        .filter(|ip: &IpAddr| !ip.is_loopback() && !ip.is_unspecified())
        .collect()
}

async fn connected(tor: &Tor) -> IpAddr {
    let start = Instant::now();
    let mut last = Status::Off;
    loop {
        let s = tor.status();
        if s != last {
            // The address is Tor's, but it doesn't belong into logs either.
            let name = format!("{s:?}");
            println!(
                "{:5.1} s {}",
                start.elapsed().as_secs_f32(),
                name.split("(V").next().unwrap()
            );
            last = s;
        }
        if let Status::Connected(ip) = s {
            return ip;
        }
        assert!(
            start.elapsed() < Duration::from_secs(170),
            "no connection: {s:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet"]
async fn everything_goes_through_tor() {
    let check = "https://check.torproject.org/api/ip";
    let own = net::ask(Route::Direct, check).await.unwrap();
    let own = String::from_utf8(own).unwrap();
    assert!(own.contains("false"), "this PC already uses Tor");
    let demo = "https://demo.jellyfin.org/stable";
    let host: BTreeSet<IpAddr> = tokio::net::lookup_host("demo.jellyfin.org:443")
        .await
        .unwrap()
        .map(|a| a.ip())
        .collect();

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tor");
    let options = Options {
        kill_switch: true,
        plain: false,
    };
    let tor = Tor::on(dir, options, || {});
    // Closed from the first moment.
    let e = gstream_api::probe(demo, device()).await.unwrap_err();
    assert_eq!(e, Error::Blocked);
    let exit = connected(&tor).await;
    assert!(!own.contains(&exit.to_string()));

    let (base, info) = gstream_api::probe(demo, device()).await.unwrap();
    println!("server {} {}", info.server_name, info.version);
    let client = Client::new(&base, device()).unwrap();
    let auth = client.login("demo", "").await.unwrap();
    let client = client.with_session(&auth.access_token, &auth.user.id);
    let query = ItemQuery {
        recursive: true,
        limit: 5,
        ..Default::default()
    };
    let films = client.items(&query).await.unwrap();
    println!("{} items", films.items.len());
    assert!(!films.items.is_empty());

    // The event socket has its own way to connect.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let events = tokio::spawn(gstream_api::listen(client.clone(), move |e| {
        tx.send(e).is_ok()
    }));
    let first = tokio::time::timeout(Duration::from_secs(60), rx.recv())
        .await
        .unwrap();
    assert!(matches!(first, Some(ServerEvent::Connected)), "{first:?}");
    println!("socket connected");

    // Only relays are connected, neither the server nor the check.
    let open = connections();
    println!("{} connections to the outside", open.len());
    assert!(!open.is_empty() && open.is_disjoint(&host));

    // Unencrypted and local servers.
    let e = Client::new("http://example.com", device())
        .unwrap()
        .me()
        .await
        .unwrap_err();
    assert_eq!(e, Error::Exposed);
    let e = Client::new("https://127.0.0.1:8098", device())
        .unwrap()
        .me()
        .await
        .unwrap_err();
    assert_eq!(e, Error::Local);

    // Leaving Tor ends its sockets and goes back to direct connections.
    tor.off();
    let next = tokio::time::timeout(Duration::from_secs(3), async {
        while !matches!(rx.recv().await, Some(ServerEvent::Disconnected)) {}
    });
    next.await
        .expect("the socket through Tor should have ended");
    events.abort();
    client.me().await.unwrap();
    assert_eq!(
        String::from_utf8(net::ask(Route::Direct, check).await.unwrap()).unwrap(),
        own
    );
    client.logout().await.unwrap();
}
