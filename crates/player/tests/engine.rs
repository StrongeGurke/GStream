//! Tests against the real libmpv. Run with `cargo test -p gstream-player -- --ignored`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use gstream_player::{LoadRequest, Player, PlayerOptions};

/// The header holds commas, which separate entries in mpv's lists.
#[test]
#[ignore = "needs libmpv-2.dll"]
fn sends_the_authorization_header_unchanged() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let auth = r#"MediaBrowser Client="GStream", Device="My PC", DeviceId="d1", Token="secret""#;
    let player = Player::new(None, &PlayerOptions::default(), "GStream/test", || {}).unwrap();
    player.load(&LoadRequest {
        url: format!("http://127.0.0.1:{port}/x"),
        authorization: Some(auth.into()),
        ..Default::default()
    });
    let (mut s, _) = listener.accept().unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut buf = vec![0; 8192];
    let n = s.read(&mut buf).unwrap();
    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    let request = String::from_utf8_lossy(&buf[..n]).into_owned();
    println!("{request}");
    assert!(
        request.contains(&format!("Authorization: {auth}\r\n")),
        "{request}"
    );
}
