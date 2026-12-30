//! Debug builds only: feeds scripted input to the UI, see `scripts/drive.sh`.
//!
//! Commands are lines appended to the file named by `GSTREAM_DRIVE`:
//! `click X Y`, `move X Y`, `down X Y`, `up X Y`, `right X Y`, `wheel DY`, `type TEXT`,
//! `key [ctrl+|alt+|shift+]NAME`, `slow N` for N times slower animations,
//! `focus off` for a window that isn't in front. Coordinates are UI points.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use eframe::egui::{
    Context, Event, Key, Modifiers, MouseWheelUnit, PointerButton, RawInput, TouchPhase, pos2, vec2,
};

/// Drawn frames, written to the file `frames` for `scripts/perf.ps1`.
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// `focus off` shows the window as it really is: behind another one.
static UNFOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static SLOW: AtomicU64 = AtomicU64::new(1);

/// Every symbol on screen with the place it should be centered at, for `scripts/symbols.py`.
/// Written to the file `symbols` whenever they change.
static SYMBOLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn symbol(p: &eframe::egui::Painter, glyph: &str, at: eframe::egui::Pos2, size: f32) {
    if std::env::var_os("GSTREAM_DRIVE").is_none() || !p.clip_rect().contains(at) {
        return;
    }
    let scale = p.ctx().pixels_per_point();
    let code = glyph.chars().next().map_or(0, u32::from);
    let line = format!(
        "{code:x} {} {} {}",
        at.x * scale,
        at.y * scale,
        size * scale
    );
    SYMBOLS.lock().unwrap().push(line);
}

/// Every time a pet is drawn: when, which one, its animation and frame, and where. For
/// `scripts/pet_frames.py`, which looks for jerks. Appended to the file `pet`.
pub fn pet(who: &str, animation: usize, frame: usize, at: eframe::egui::Pos2) {
    use std::io::Write;
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let Some(path) = std::env::var_os("GSTREAM_DRIVE") else {
        return;
    };
    let t = START.get_or_init(std::time::Instant::now).elapsed();
    let file = std::path::Path::new(&path).with_file_name("pet");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let ms = t.as_secs_f64() * 1000.0;
        let _ = writeln!(
            f,
            "{ms:.2} {who} {animation} {frame} {:.2} {:.2}",
            at.x, at.y
        );
    }
}

pub struct Driver {
    events: Option<Receiver<Vec<Event>>>,
    /// Real time and slowed down time of the last frame.
    clock: (f64, f64),
}

impl Driver {
    pub fn new(ctx: &Context) -> Self {
        let Some(path) = std::env::var_os("GSTREAM_DRIVE") else {
            return Self {
                events: None,
                clock: (0.0, 0.0),
            };
        };
        // Lets the script find the right window.
        let _ = std::fs::write(
            std::path::Path::new(&path).with_file_name("pid"),
            std::process::id().to_string(),
        );
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut done = 0;
            let frames = std::path::Path::new(&path).with_file_name("frames");
            loop {
                let _ = std::fs::write(&frames, FRAMES.load(Ordering::Relaxed).to_string());
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for line in text.lines().skip(done) {
                    done += 1;
                    for events in parse(line) {
                        if tx.send(events).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        });
        Self {
            events: Some(rx),
            clock: (0.0, 0.0),
        }
    }

    /// One step per frame, like real input.
    pub fn feed(&mut self, input: &mut RawInput) {
        FRAMES.fetch_add(1, Ordering::Relaxed);
        if let Some(path) = std::env::var_os("GSTREAM_DRIVE") {
            let mut list = std::mem::take(&mut *SYMBOLS.lock().unwrap());
            list.sort();
            list.dedup();
            let file = std::path::Path::new(&path).with_file_name("symbols");
            let _ = std::fs::write(file, list.join("\n"));
        }
        if let Some(events) = self.events.as_ref().and_then(|rx| rx.try_recv().ok()) {
            input.events.extend(events);
        }
        // The driven window stays in the background, but has to behave like the active one.
        input.focused |= self.events.is_some();
        if self.events.is_some() && !UNFOCUSED.load(Ordering::Relaxed) {
            for v in input.viewports.values_mut() {
                v.focused = Some(true);
            }
        }
        if self.events.is_some()
            && let Some(t) = input.time
        {
            let passed = (t - self.clock.0) / SLOW.load(Ordering::Relaxed) as f64;
            self.clock = (t, self.clock.1 + passed);
            input.time = Some(self.clock.1);
            input.predicted_dt /= SLOW.load(Ordering::Relaxed) as f32;
        }
    }
}

fn parse(line: &str) -> Vec<Vec<Event>> {
    let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
    let n: Vec<f32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
    let at = pos2(
        n.first().copied().unwrap_or(0.0),
        n.get(1).copied().unwrap_or(0.0),
    );
    let moved = vec![Event::PointerMoved(at)];
    let button = |button, pressed| {
        vec![Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }]
    };
    match cmd {
        // Tor fails until "outage off".
        "outage" => {
            gstream_tor::OUTAGE.store(rest != "off", std::sync::atomic::Ordering::Relaxed);
            crate::tor::retry();
            vec![]
        }
        "focus" => {
            UNFOCUSED.store(rest == "off", Ordering::Relaxed);
            vec![]
        }
        "move" => vec![moved],
        "down" => vec![moved, button(PointerButton::Primary, true)],
        "up" => vec![moved, button(PointerButton::Primary, false)],
        "click" | "right" => {
            let b = if cmd == "click" {
                PointerButton::Primary
            } else {
                PointerButton::Secondary
            };
            vec![moved, button(b, true), button(b, false)]
        }
        "wheel" => vec![vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, at.x),
            source: eframe::egui::MouseWheelSource::Wheel,
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }]],
        "slow" => {
            SLOW.store(at.x.max(1.0) as u64, Ordering::Relaxed);
            Vec::new()
        }
        "type" => vec![vec![Event::Text(rest.to_owned())]],
        "key" => {
            let (mods, name) = rest.rsplit_once('+').unwrap_or(("", rest));
            let modifiers = Modifiers {
                ctrl: mods.contains("ctrl"),
                command: mods.contains("ctrl"),
                alt: mods.contains("alt"),
                shift: mods.contains("shift"),
                ..Modifiers::NONE
            };
            let Some(key) = Key::from_name(name) else {
                return Vec::new();
            };
            let event = |pressed| {
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                }]
            };
            vec![event(true), event(false)]
        }
        _ => Vec::new(),
    }
}
