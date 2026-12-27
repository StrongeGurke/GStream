//! Tests against the real libmpv. Run with `cargo test -p gstream-player -- --ignored`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use gstream_player::{Equalizer, Event, LoadRequest, Player, PlayerOptions};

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
                p.seek(2.0);
            });
            near("after a seek", level, -9.0);
        });
        s.spawn(|| {
            let level = play_tone("off", &cut, |p| p.apply(&PlayerOptions::default()));
            near("switched off", level, 0.0);
        });
    });
}
