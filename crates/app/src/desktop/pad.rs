//! Game controllers, turned into the keys and wheel GStream knows already, so that everything the
//! keyboard reaches can be reached from the sofa.
//!
//! Windows tells when a controller comes or goes, but not when a button is pressed. So a thread
//! reads the state, and only while a controller is there and GStream is in front. Otherwise it
//! sleeps until one of that changes, and costs nothing.

#[cfg(windows)]
use std::sync::mpsc::{Receiver, channel};
#[cfg(windows)]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Foundation::EventHandler;
#[cfg(windows)]
use windows::Gaming::Input::{
    GameControllerSwitchPosition as Switch, Gamepad, GamepadButtons, RawGameController,
};
#[cfg(windows)]
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use eframe::egui::{Event, Key, Modifiers, MouseWheelUnit, TouchPhase, vec2};

#[cfg(windows)]
const TICK: Duration = Duration::from_millis(16);
#[cfg(windows)]
/// Holding a direction repeats it like a key.
const FIRST: Duration = Duration::from_millis(380);
#[cfg(windows)]
const AGAIN: Duration = Duration::from_millis(110);
#[cfg(windows)]
/// Sticks rarely rest at exactly zero.
const DEAD: f64 = 0.45;

// Only Windows reads controllers yet, the rest of the app still says what each button does.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    /// A, or cross.
    Accept,
    /// B, or circle.
    Back,
    /// X, or square.
    Play,
    /// Y, or triangle.
    Search,
    Previous,
    Next,
    Quieter,
    Louder,
    /// Menu, or options.
    Menu,
    /// View, or create.
    Home,
}

#[cfg(windows)]
impl Button {
    const ALL: [Self; 14] = [
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Accept,
        Self::Back,
        Self::Play,
        Self::Search,
        Self::Previous,
        Self::Next,
        Self::Quieter,
        Self::Louder,
        Self::Menu,
        Self::Home,
    ];

    fn repeats(self) -> bool {
        matches!(
            self,
            Self::Up | Self::Down | Self::Left | Self::Right | Self::Quieter | Self::Louder
        )
    }
}

#[cfg(windows)]
/// What a controller does right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Reading {
    /// One bit per entry of `Button::ALL`.
    down: u16,
    /// The right stick, up and down.
    scroll: f64,
}

#[cfg(windows)]
impl Reading {
    fn set(&mut self, b: Button, on: bool) {
        if on {
            self.down |= 1 << b as u16;
        }
    }

    fn has(self, b: Button) -> bool {
        self.down & (1 << b as u16) != 0
    }

    fn stick(&mut self, x: f64, y: f64) {
        // Only the stronger direction, or menus would jump sideways.
        if x.abs() > y.abs() {
            self.set(Button::Left, x < -DEAD);
            self.set(Button::Right, x > DEAD);
        } else {
            self.set(Button::Down, y < -DEAD);
            self.set(Button::Up, y > DEAD);
        }
    }

    fn join(&mut self, other: Self) {
        self.down |= other.down;
        if other.scroll.abs() > self.scroll.abs() {
            self.scroll = other.scroll;
        }
    }
}

#[cfg(windows)]
fn read_gamepad(pad: &Gamepad) -> Option<Reading> {
    let r = pad.GetCurrentReading().ok()?;
    let mut out = Reading::default();
    for (flag, button) in [
        (GamepadButtons::DPadUp, Button::Up),
        (GamepadButtons::DPadDown, Button::Down),
        (GamepadButtons::DPadLeft, Button::Left),
        (GamepadButtons::DPadRight, Button::Right),
        (GamepadButtons::A, Button::Accept),
        (GamepadButtons::B, Button::Back),
        (GamepadButtons::X, Button::Play),
        (GamepadButtons::Y, Button::Search),
        (GamepadButtons::LeftShoulder, Button::Previous),
        (GamepadButtons::RightShoulder, Button::Next),
        (GamepadButtons::Menu, Button::Menu),
        (GamepadButtons::View, Button::Home),
    ] {
        out.set(button, r.Buttons.contains(flag));
    }
    out.set(Button::Quieter, r.LeftTrigger > DEAD);
    out.set(Button::Louder, r.RightTrigger > DEAD);
    out.stick(r.LeftThumbstickX, r.LeftThumbstickY);
    out.scroll = dead(r.RightThumbstickY);
    Some(out)
}

#[cfg(windows)]
fn dead(v: f64) -> f64 {
    if v.abs() < 0.2 { 0.0 } else { v }
}

#[cfg(windows)]
const SONY: u16 = 0x054C;

#[cfg(windows)]
/// DualShock 4 and DualSense, which Windows only offers as buttons with numbers. Their order is
/// that of their USB reports: square, cross, circle, triangle, L1, R1, L2, R2, create, options.
fn sony(buttons: &[bool], hat: Switch, axes: &[f64]) -> Reading {
    let mut out = Reading::default();
    let pressed = |n: usize| buttons.get(n).copied().unwrap_or(false);
    for (n, button) in [
        (0, Button::Play),
        (1, Button::Accept),
        (2, Button::Back),
        (3, Button::Search),
        (4, Button::Previous),
        (5, Button::Next),
        (6, Button::Quieter),
        (7, Button::Louder),
        (8, Button::Home),
        (9, Button::Menu),
    ] {
        out.set(button, pressed(n));
    }
    let up = [Switch::Up, Switch::UpLeft, Switch::UpRight].contains(&hat);
    let down = [Switch::Down, Switch::DownLeft, Switch::DownRight].contains(&hat);
    out.set(Button::Up, up);
    out.set(Button::Down, down);
    out.set(Button::Left, hat == Switch::Left);
    out.set(Button::Right, hat == Switch::Right);
    // Axes go from 0 to 1 with the rest in the middle, and down is more.
    let axis = |n: usize| axes.get(n).map_or(0.0, |v| (v - 0.5) * 2.0);
    out.stick(axis(0), -axis(1));
    out.scroll = dead(-axis(3).clamp(-1.0, 1.0));
    out
}

#[cfg(windows)]
fn read_sony(pad: &RawGameController) -> Option<Reading> {
    let count = |n: windows::core::Result<i32>| n.unwrap_or(0).clamp(0, 64) as usize;
    let mut buttons = vec![false; count(pad.ButtonCount())];
    let mut switches = vec![Switch::Center; count(pad.SwitchCount())];
    let mut axes = vec![0.5; count(pad.AxisCount())];
    pad.GetCurrentReading(&mut buttons, &mut switches, &mut axes)
        .ok()?;
    let hat = switches.first().copied().unwrap_or(Switch::Center);
    Some(sony(&buttons, hat, &axes))
}

#[cfg(windows)]
/// Everything that is pressed on any controller.
fn read_all() -> (usize, Reading) {
    let (mut pads, mut out) = (0, Reading::default());
    for pad in Gamepad::Gamepads().into_iter().flatten() {
        pads += 1;
        if let Some(r) = read_gamepad(&pad) {
            out.join(r);
        }
    }
    for pad in RawGameController::RawGameControllers()
        .into_iter()
        .flatten()
    {
        // Tools like Steam make a gamepad of it, which counts already.
        if pad.HardwareVendorId().ok() != Some(SONY) || Gamepad::FromGameController(&pad).is_ok() {
            continue;
        }
        pads += 1;
        if let Some(r) = read_sony(&pad) {
            out.join(r);
        }
    }
    (pads, out)
}

#[cfg(windows)]
/// Turns readings into presses, with repeats.
#[derive(Default)]
struct Holder {
    before: Reading,
    since: Option<(Button, Instant, bool)>,
}

#[cfg(windows)]
impl Holder {
    fn step(&mut self, now: Instant, r: Reading) -> Vec<Button> {
        let mut out = Vec::new();
        for b in Button::ALL {
            if r.has(b) && !self.before.has(b) {
                out.push(b);
                if b.repeats() {
                    self.since = Some((b, now, false));
                }
            }
        }
        if let Some((b, at, again)) = self.since {
            if !r.has(b) {
                self.since = None;
            } else if now.saturating_duration_since(at) >= if again { AGAIN } else { FIRST } {
                self.since = Some((b, now, true));
                out.push(b);
            }
        }
        self.before = r;
        out
    }
}

// Only Windows reads controllers yet, the rest of the app still says what each button does.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Press(Button),
    /// Points to scroll by, positive is up.
    Scroll(f32),
}

#[cfg(windows)]
#[derive(Default)]
struct Shared {
    /// Wanted, and GStream is in front.
    active: bool,
    /// Controllers came or went.
    changed: bool,
    quit: bool,
}

#[cfg(windows)]
type Signal = Arc<(Mutex<Shared>, Condvar)>;

#[cfg(windows)]
fn lock(s: &Signal) -> std::sync::MutexGuard<'_, Shared> {
    s.0.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(windows)]
#[derive(Default)]
pub struct Pads {
    signal: Signal,
    acts: Option<Receiver<Act>>,
}

#[cfg(windows)]
impl Pads {
    /// Call once per frame. Starts nothing before the first time it is wanted.
    pub fn set_active(&mut self, on: bool, ctx: &eframe::egui::Context) {
        if on && self.acts.is_none() {
            let (tx, rx) = channel();
            self.acts = Some(rx);
            let (signal, ctx) = (self.signal.clone(), ctx.clone());
            let _ = std::thread::Builder::new()
                .name("controllers".into())
                .spawn(move || {
                    let send = |a| {
                        let sent = tx.send(a).is_ok();
                        ctx.request_repaint();
                        sent
                    };
                    run(&signal, &send);
                });
        }
        let mut s = lock(&self.signal);
        if s.active != on {
            s.active = on;
            self.signal.1.notify_all();
        }
    }

    pub fn take(&self) -> Vec<Act> {
        self.acts.iter().flat_map(Receiver::try_iter).collect()
    }
}

#[cfg(windows)]
impl Drop for Pads {
    fn drop(&mut self) {
        lock(&self.signal).quit = true;
        self.signal.1.notify_all();
    }
}

#[cfg(windows)]
fn run(signal: &Signal, send: &dyn Fn(Act) -> bool) {
    // SAFETY: balanced with the call at the end, on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let changed = {
        let signal = signal.clone();
        move || {
            lock(&signal).changed = true;
            signal.1.notify_all();
        }
    };
    let (c1, c2) = (changed.clone(), changed.clone());
    let added = Gamepad::GamepadAdded(&EventHandler::new(move |_, _| {
        c1();
        Ok(())
    }));
    let raw = RawGameController::RawGameControllerAdded(&EventHandler::new(move |_, _| {
        c2();
        Ok(())
    }));
    let mut holder = Holder::default();
    // The first look only makes Windows search; what it finds arrives as added.
    let (mut pads, _) = read_all();
    loop {
        let mut s = lock(signal);
        // Nothing to read: sleep until a controller comes or GStream is in front.
        while !s.quit && !(s.active && (pads > 0 || s.changed)) {
            holder = Holder::default();
            s = signal.1.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        if s.quit {
            break;
        }
        s.changed = false;
        drop(s);
        let reading;
        (pads, reading) = read_all();
        let mut open = true;
        for b in holder.step(Instant::now(), reading) {
            open &= send(Act::Press(b));
        }
        if reading.scroll != 0.0 {
            open &= send(Act::Scroll((reading.scroll * 22.0) as f32));
        }
        if !open {
            break;
        }
        std::thread::sleep(TICK);
    }
    if let Ok(token) = added {
        let _ = Gamepad::RemoveGamepadAdded(token);
    }
    if let Ok(token) = raw {
        let _ = RawGameController::RemoveRawGameControllerAdded(token);
    }
    // SAFETY: see above.
    unsafe { CoUninitialize() };
}

/// Where GStream is, as far as it changes what a button does.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    /// A film fills the window.
    pub video: bool,
    /// Something has the keyboard's focus.
    pub focused: bool,
}

/// The keys that do the same.
pub fn events(act: Act, at: Place) -> Vec<Event> {
    let key = |key, modifiers| {
        [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
    };
    let plain = |k| key(k, Modifiers::NONE).to_vec();
    let command = |k| key(k, Modifiers::COMMAND | Modifiers::CTRL).to_vec();
    // Without a focus there is nothing to move from. Films keep their arrows for seeking and volume.
    let direction = |k| {
        if at.focused || at.video {
            plain(k)
        } else {
            plain(Key::Tab)
        }
    };
    match act {
        Act::Scroll(by) => vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, by),
            source: eframe::egui::MouseWheelSource::Wheel,
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }],
        Act::Press(b) => match b {
            Button::Up => direction(Key::ArrowUp),
            Button::Down => direction(Key::ArrowDown),
            Button::Left => direction(Key::ArrowLeft),
            Button::Right => direction(Key::ArrowRight),
            Button::Accept if at.video && !at.focused => plain(Key::K),
            Button::Accept => plain(Key::Enter),
            Button::Back => plain(Key::Escape),
            Button::Play if at.video => plain(Key::K),
            // Only heard while nothing has the focus, so it is handled by the app.
            Button::Play | Button::Quieter | Button::Louder => Vec::new(),
            Button::Search if at.video => plain(Key::C),
            Button::Search => command(Key::F),
            Button::Previous if at.video => plain(Key::B),
            Button::Next if at.video => plain(Key::N),
            Button::Previous => key(Key::Tab, Modifiers::SHIFT).to_vec(),
            Button::Next => plain(Key::Tab),
            // In a film: into its controls, where the arrows then move around.
            Button::Menu if at.video => plain(Key::Tab),
            Button::Menu => command(Key::Comma),
            Button::Home => command(Key::H),
        },
    }
}

/// Controllers are read through Windows. Android hands their buttons to the app as keys, which
/// covers the directions and confirming.
#[cfg(not(windows))]
#[derive(Default)]
pub struct Pads;

#[cfg(not(windows))]
impl Pads {
    pub fn set_active(&mut self, _on: bool, _ctx: &eframe::egui::Context) {}

    pub fn take(&self) -> Vec<Act> {
        Vec::new()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn pressed(buttons: &[Button]) -> Reading {
        let mut r = Reading::default();
        for b in buttons {
            r.set(*b, true);
        }
        r
    }

    #[test]
    fn holding_a_direction_repeats_and_a_button_doesnt() {
        let start = Instant::now();
        let mut h = Holder::default();
        let count = |h: &mut Holder, r: Reading| {
            let presses = (0..=100).map(|n| h.step(start + TICK * n, r).len());
            presses.sum::<usize>()
        };
        assert_eq!(count(&mut h, pressed(&[Button::Accept])), 1);
        let mut h = Holder::default();
        // 1.6 seconds: once, after 380 ms, and then every 110 ms or a little more.
        let n = count(&mut h, pressed(&[Button::Down]));
        assert!((10..=13).contains(&n), "{n}");
        assert!(h.step(start + TICK * 101, Reading::default()).is_empty());
        assert_eq!(
            h.step(start + TICK * 102, pressed(&[Button::Down])).len(),
            1
        );
    }

    #[test]
    fn sticks_have_a_dead_zone_and_one_direction() {
        let at = |x: f64, y: f64| {
            let mut r = Reading::default();
            r.stick(x, y);
            Button::ALL
                .into_iter()
                .filter(|b| r.has(*b))
                .collect::<Vec<_>>()
        };
        assert!(at(0.2, -0.3).is_empty());
        assert_eq!(at(0.9, 0.6), [Button::Right]);
        assert_eq!(at(-0.1, -1.0), [Button::Down]);
    }

    #[test]
    fn playstation_controllers_are_understood() {
        let mut buttons = [false; 15];
        buttons[1] = true;
        buttons[9] = true;
        let axes = [0.5, 0.5, 0.5, 0.0, 0.0, 0.0];
        let r = sony(&buttons, Switch::Left, &axes);
        assert!(r.has(Button::Accept) && r.has(Button::Menu) && r.has(Button::Left));
        assert!(!r.has(Button::Back) && !r.has(Button::Up));
        // The right stick pushed up scrolls up.
        assert!(r.scroll > 0.9);
        // Fewer buttons than expected are no reason to fall over.
        assert_eq!(sony(&[], Switch::Center, &[]), Reading::default());
    }

    fn keys(b: Button, at: Place) -> Vec<Key> {
        events(Act::Press(b), at)
            .into_iter()
            .filter_map(|e| match e {
                Event::Key {
                    key, pressed: true, ..
                } => Some(key),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn buttons_mean_what_fits_the_place() {
        let page = Place::default();
        let focused = Place {
            focused: true,
            ..page
        };
        let video = Place {
            video: true,
            ..page
        };
        // The first push only finds something to start from.
        assert_eq!(keys(Button::Down, page), [Key::Tab]);
        assert_eq!(keys(Button::Down, focused), [Key::ArrowDown]);
        assert_eq!(keys(Button::Right, video), [Key::ArrowRight]);
        assert_eq!(keys(Button::Accept, focused), [Key::Enter]);
        assert_eq!(keys(Button::Accept, video), [Key::K]);
        let controls = Place {
            focused: true,
            ..video
        };
        assert_eq!(keys(Button::Accept, controls), [Key::Enter]);
        assert_eq!(keys(Button::Back, video), [Key::Escape]);
        // Every button does something somewhere.
        for b in Button::ALL {
            let handled = matches!(b, Button::Play | Button::Quieter | Button::Louder);
            assert!(handled || !keys(b, focused).is_empty(), "{b:?}");
        }
    }

    /// Without a controller the thread sleeps, and it ends with its owner.
    #[test]
    fn the_thread_ends() {
        let ctx = eframe::egui::Context::default();
        let mut pads = Pads::default();
        pads.set_active(true, &ctx);
        std::thread::sleep(Duration::from_millis(150));
        assert!(pads.take().is_empty() || Gamepad::Gamepads().is_ok());
        let signal = Arc::downgrade(&pads.signal);
        drop(pads);
        let end = Instant::now() + Duration::from_secs(5);
        while signal.strong_count() > 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(signal.strong_count(), 0);
    }
}
