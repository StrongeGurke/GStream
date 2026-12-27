//! Tests against the real libmpv. Run with `cargo test -p gstream-player -- --ignored`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use gstream_player::{Equalizer, Event, Fault, LoadRequest, Player, PlayerOptions, TrackKind};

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

/// Loudness in dB of the samples in the second half of a 32-bit or 16-bit WAV file.
fn loudness(file: &std::path::Path) -> f64 {
    let bytes = std::fs::read(file).unwrap();
    let bits = u16::from_le_bytes([bytes[34], bytes[35]]);
    let start = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
    let samples: Vec<f64> = match bits {
        16 => bytes[start..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f64::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect(),
        32 => bytes[start..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f64::from(f32::from_le_bytes(*b)))
            .collect(),
        other => panic!("{other} bits"),
    };
    let half = &samples[samples.len() / 2..];
    10.0 * (half.iter().map(|v| v * v).sum::<f64>() / half.len() as f64).log10()
}

/// Plays a tone of 1 kHz into a file. `change` gets the paused player.
fn play_tone(name: &str, options: &PlayerOptions, change: impl FnOnce(&mut Player)) -> f64 {
    let file = std::env::temp_dir().join(format!("gstream-{}-{name}.wav", std::process::id()));
    let mut player = Player::new(None, options, "GStream/test", || {}).unwrap();
    player.set("ao", "pcm");
    player.set("ao-pcm-file", file.to_str().unwrap());
    player.load(&LoadRequest {
        url: "av://lavfi:sine=frequency=1000:duration=8:sample_rate=48000".into(),
        audio_only: true,
        paused: true,
        ..Default::default()
    });
    let wait = |player: &Player, done: fn(&Event) -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !player.poll().is_some_and(|e| done(&e)) {
            assert!(std::time::Instant::now() < end, "{name}: no answer");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&player, |e| matches!(e, Event::Loaded));
    std::thread::sleep(Duration::from_millis(200));
    change(&mut player);
    player.set_paused(false);
    wait(&player, |e| matches!(e, Event::Ended(_)));
    drop(player);
    // The engine shuts down on its own thread.
    std::thread::sleep(Duration::from_millis(300));
    let level = loudness(&file);
    let _ = std::fs::remove_file(&file);
    level
}

#[test]
#[ignore = "needs libmpv-2.dll"]
fn equalizer_changes_the_sound_by_what_it_says() {
    let with = |band: usize, gain: f32, headroom| {
        let mut o = PlayerOptions {
            equalizer: Equalizer {
                on: true,
                headroom,
                ..Default::default()
            },
            ..Default::default()
        };
        o.equalizer.bands[band] = gain;
        o
    };
    let plain = play_tone("plain", &PlayerOptions::default(), |_| {});
    let near = |name: &str, level: f64, change: f64| {
        let got = level - plain;
        println!("{name}: {got:+.2} dB");
        assert!((got - change).abs() < 0.3, "{name}: {got:+.2} dB");
    };
    let flat = with(5, 0.0, false);
    let cut = with(5, -9.0, false);
    std::thread::scope(|s| {
        s.spawn(|| near("flat", play_tone("flat", &flat, |_| {}), 0.0));
        s.spawn(|| near("cut", play_tone("cut", &cut, |_| {}), -9.0));
        // The boost itself costs no headroom, everything else gets quieter.
        s.spawn(|| {
            let o = with(5, 9.0, true);
            near("boost", play_tone("boost", &o, |_| {}), 0.0);
        });
        s.spawn(|| {
            let o = with(1, 9.0, true);
            near("others", play_tone("others", &o, |_| {}), -9.0);
        });
        s.spawn(|| near("live", play_tone("live", &flat, |p| p.apply(&cut)), -9.0));
        s.spawn(|| {
            let level = play_tone("seek", &flat, |p| {
                p.apply(&cut);
                p.seek(2.0, true);
            });
            near("after a seek", level, -9.0);
        });
        s.spawn(|| {
            let level = play_tone("off", &cut, |p| p.apply(&PlayerOptions::default()));
            near("switched off", level, 0.0);
        });
    });
}

/// Serves one subtitle under `/good` after a moment and nothing else.
fn subtitle_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut s = s;
                let mut buf = [0; 8192];
                let n = s.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let answer = if request.contains("/good") {
                    let body = "1\n00:00:00,000 --> 00:01:00,000\nHello\n";
                    if request.contains("slow") {
                        std::thread::sleep(Duration::from_millis(700));
                    }
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/x-subrip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .into()
                };
                let _ = s.write_all(answer.as_bytes());
            });
        }
    });
    port
}

/// A broken second subtitle is reported as such, and the main one stays on.
#[test]
#[ignore = "needs libmpv-2.dll"]
fn a_broken_second_subtitle_leaves_the_main_one_alone() {
    let base = format!("http://127.0.0.1:{}", subtitle_server());
    let player = Player::new(None, &PlayerOptions::default(), "GStream/test", || {}).unwrap();
    player.set("ao", "null");
    player.load(&LoadRequest {
        url: "av://lavfi:testsrc=duration=60:size=320x240:rate=25".into(),
        paused: true,
        ..Default::default()
    });
    // Everything that arrives until nothing has for a while.
    let events = || {
        let mut out = Vec::new();
        let mut quiet = 0;
        while quiet < 100 {
            match player.poll() {
                Some(e) => {
                    out.push(e);
                    quiet = 0;
                }
                None => quiet += 1,
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        out
    };
    let selected = || {
        player
            .state()
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Sub && t.selected)
            .count()
    };
    assert!(events().contains(&Event::Loaded));

    player.add_subtitle(&format!("{base}/good.srt"));
    player.add_second_subtitle(&format!("{base}/missing.srt"));
    assert_eq!(events(), [Event::Trouble(Fault::SecondSubtitle)]);
    assert_eq!(selected(), 1, "the main subtitle must stay on");

    // Both at once, the main one arriving last: each gets its own place.
    player.add_subtitle(&format!("{base}/good-slow.srt"));
    player.add_second_subtitle(&format!("{base}/good2.srt"));
    assert_eq!(events(), []);
    assert_eq!(selected(), 2);

    // Turned off before the file arrived: it must not come back.
    player.add_second_subtitle(&format!("{base}/good-slow3.srt"));
    player.select_second(None);
    // An outdated failure isn't worth a message.
    player.add_second_subtitle(&format!("{base}/missing2.srt"));
    player.select_second(None);
    assert_eq!(events(), []);
    assert_eq!(selected(), 1);

    player.add_subtitle(&format!("{base}/missing.srt"));
    assert_eq!(events(), [Event::Trouble(Fault::Subtitle)]);
}

/// In Tor mode the proxy is the only way out, whatever address a file refers to.
#[test]
#[ignore = "needs libmpv-2.dll"]
fn nothing_gets_past_the_proxy() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", target.local_addr().unwrap());
    let player = Player::new(None, &PlayerOptions::default(), "GStream/test", || {}).unwrap();
    let (tx, asked) = std::sync::mpsc::channel();
    let address = format!("http://{}", proxy.local_addr().unwrap());
    let direct = url.clone();
    // Hands out a playlist whose parts are elsewhere, and refuses those.
    std::thread::spawn(move || {
        for s in proxy.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let line = String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap_or("")
                .to_owned();
            let body = format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\n{direct}/part.ts\n#EXT-X-ENDLIST\n"
            );
            let answer = if line.contains("list.m3u8") {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            } else {
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            };
            let _ = s.write_all(answer.as_bytes());
            let _ = tx.send(line);
        }
    });
    for file in ["list.m3u8", "film.mkv"] {
        player.load(&LoadRequest {
            url: format!("{url}/{file}"),
            proxy: Some(address.clone()),
            ..Default::default()
        });
        std::thread::sleep(Duration::from_secs(2));
    }
    player.add_subtitle(&format!("{url}/sub.srt"));
    std::thread::sleep(Duration::from_secs(1));
    let lines: Vec<String> = asked.try_iter().collect();
    println!("{lines:#?}");
    for part in ["list.m3u8", "part.ts", "film.mkv"] {
        assert!(lines.iter().any(|l| l.contains(part)), "{part}");
    }
    assert!(
        target.accept().is_err(),
        "a connection went around the proxy"
    );
}
