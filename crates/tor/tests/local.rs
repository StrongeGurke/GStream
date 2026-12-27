//! The route and the entrance to Tor, with small servers on this PC in place of the network.
//! What only Tor itself can show is in `network.rs`.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gstream_api::net::{self, Route};
use gstream_api::{Client, DeviceInfo, Error};
use gstream_tor::{Dialer, Gateway, Stream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

type Log = Arc<Mutex<Vec<String>>>;

/// Answers every request by its path and writes down what arrived.
async fn server(log: Log, answer: fn(&str) -> &'static str) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut got = Vec::new();
                while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                    let mut buf = [0; 2048];
                    match s.read(&mut buf).await {
                        Ok(n) if n > 0 => got.extend(&buf[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8_lossy(&got).to_lowercase();
                let path = text.split(' ').nth(1).unwrap().to_owned();
                log.lock().unwrap().push(text);
                let reply = answer(&path);
                if reply.is_empty() {
                    // Never answers, but notices the end of the connection.
                    let end = s.read(&mut [0; 16]).await;
                    log.lock()
                        .unwrap()
                        .push(format!("ended {}", end.unwrap_or(0)));
                    return;
                }
                let _ = s.write_all(reply.as_bytes()).await;
            });
        }
    });
    port
}

/// Stands in for Tor: knows made-up names, and writes down what it was asked for.
fn dialer(names: HashMap<&'static str, u16>, asked: Log) -> Dialer {
    Arc::new(move |host, port| {
        asked.lock().unwrap().push(format!("{host}:{port}"));
        let to = names.get(host.as_str()).copied();
        Box::pin(async move {
            let to = to.ok_or(io::ErrorKind::HostUnreachable)?;
            Ok(Box::new(TcpStream::connect(("127.0.0.1", to)).await?) as Box<dyn Stream>)
        })
    })
}

fn client(base: &str) -> Client {
    let device = DeviceInfo {
        id: "gstream-test".into(),
        name: "test".into(),
        version: "0",
    };
    Client::new(base, device)
        .unwrap()
        .with_session("secret-token", "user")
}

/// One test for all of it, because the route is there once for the whole program.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_route_leads_outside() {
    let (home, cdn, asked) = (Log::default(), Log::default(), Log::default());
    let at_home = server(home.clone(), |path| match path {
        "/moved" => {
            "HTTP/1.1 302 Found\r\nLocation: http://cdn.test/file\r\nContent-Length: 0\r\n\r\n"
        }
        "/users/authenticatebyname" => {
            "HTTP/1.1 307 Moved\r\nLocation: http://cdn.test/login\r\nContent-Length: 0\r\n\r\n"
        }
        "/slow" => "",
        _ => "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
    })
    .await;
    let elsewhere = server(
        cdn.clone(),
        |_| "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\ncdn",
    )
    .await;
    let names = HashMap::from([("home.test", at_home), ("cdn.test", elsewhere)]);
    let gateway = Gateway::start(dialer(names, asked.clone())).await.unwrap();
    let c = client("http://home.test");

    // Closed: fails at once and nothing arrives anywhere, not even at an address on this PC.
    net::set_route(Route::Closed).unwrap();
    let direct = client(&format!("http://127.0.0.1:{at_home}"));
    let t = Instant::now();
    for c in [&c, &direct] {
        assert!(matches!(c.bytes("/x").await, Err(Error::Blocked)));
    }
    assert!(t.elapsed() < Duration::from_millis(500));
    assert!(home.lock().unwrap().is_empty());

    // Unencrypted servers need the permission for it, local ones can't be reached through Tor.
    net::set_route(Route::Proxy(gateway.proxy(false))).unwrap();
    assert!(matches!(c.bytes("/x").await, Err(Error::Exposed)));
    assert!(matches!(direct.bytes("/x").await, Err(Error::Local)));
    assert!(asked.lock().unwrap().is_empty() && home.lock().unwrap().is_empty());

    // The name goes through as it is. The system doesn't know it and was never asked.
    net::set_route(Route::Proxy(gateway.proxy(true))).unwrap();
    assert_eq!(c.bytes("/x").await.unwrap(), b"ok");
    assert_eq!(*asked.lock().unwrap(), ["home.test:80"]);
    assert!(home.lock().unwrap()[0].contains("secret-token"));

    // A redirect takes the same way and doesn't take the token or the server's address along.
    assert_eq!(c.bytes("/moved").await.unwrap(), b"cdn");
    assert!(asked.lock().unwrap().contains(&"cdn.test:80".into()));
    let there = cdn.lock().unwrap()[0].clone();
    for private in ["secret-token", "authorization", "referer", "home.test"] {
        assert!(!there.contains(private), "{there}");
    }
    // A password isn't sent on to another host at all.
    assert!(c.login("me", "pass-word").await.is_err());
    assert_eq!(cdn.lock().unwrap().len(), 1);

    // Closing ends what is still running, at both ends.
    let waiting = tokio::spawn(async move { c.bytes("/slow").await });
    while !home.lock().unwrap().iter().any(|l| l.contains("/slow")) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let t = Instant::now();
    net::set_route(Route::Closed).unwrap();
    assert!(matches!(waiting.await.unwrap(), Err(Error::Interrupted)));
    while !home.lock().unwrap().iter().any(|l| l.starts_with("ended")) {
        assert!(t.elapsed() < Duration::from_secs(2), "still connected");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // Back to normal.
    net::set_route(Route::Direct).unwrap();
    assert_eq!(direct.bytes("/x").await.unwrap(), b"ok");
}

/// Other programs on the PC find the port, but can't use it.
#[tokio::test]
async fn strangers_dont_get_in() {
    let asked = Log::default();
    let gateway = Gateway::start(dialer(HashMap::new(), asked.clone()))
        .await
        .unwrap();
    let addr = gateway.proxy(true).addr;
    assert!(addr.ip().is_loopback());

    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(&[5, 1, 0]).await.unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, [5, 0xff], "without a password");

    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(b"\x05\x01\x02\x01\x01a\x01b").await.unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, [5, 2, 1, 1], "with a wrong one");
    assert!(asked.lock().unwrap().is_empty());

    drop(gateway);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(TcpStream::connect(addr).await.is_err());
}
