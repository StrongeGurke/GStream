//! Security choices and the app lock. The PIN itself is never stored: the Windows Credential
//! Manager holds a salted PBKDF2-HMAC-SHA256 of it. Whether the app is locked depends on that entry
//! alone, so editing the settings file doesn't open it.

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::secrets;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Security {
    /// Lock after this many minutes without input, 0 for never.
    pub idle_minutes: u32,
    /// Lock when the window is minimized or hidden.
    pub lock_hidden: bool,
    /// Screenshots, recordings and screen sharing don't see the window.
    pub hide_from_capture: bool,
    /// Refuse connections without encryption outside of the home network.
    pub https_only: bool,
    /// Forget the access tokens when GStream closes.
    pub sign_out_on_exit: bool,
    /// Delete artwork and log when GStream closes.
    pub clear_on_exit: bool,
}

/// As OWASP's password storage cheat sheet asks for with SHA-256.
const ITERATIONS: u32 = 600_000;
/// Wrong tries before there is a wait.
const FREE_TRIES: u32 = 4;
pub const PIN_LENGTH: std::ops::RangeInclusive<usize> = 4..=32;

fn entry() -> String {
    // Development profiles must never lock the installed app.
    match std::env::var_os("GSTREAM_PROFILE") {
        Some(p) => format!("lock-{}", p.to_string_lossy()),
        None => "lock".into(),
    }
}

/// PBKDF2 with one block, which is all 32 bytes need.
fn derive(pin: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let key = Hmac::<Sha256>::new_from_slice(pin).expect("HMAC takes keys of any length");
    let mut mac = key.clone();
    mac.update(salt);
    mac.update(&1u32.to_be_bytes());
    let mut u: [u8; 32] = mac.finalize().into_bytes().into();
    let mut out = u;
    for _ in 1..iterations {
        let mut mac = key.clone();
        mac.update(&u);
        u = mac.finalize().into_bytes().into();
        for (o, x) in out.iter_mut().zip(u) {
            *o ^= x;
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[derive(Debug, PartialEq)]
struct Stored {
    iterations: u32,
    salt: Vec<u8>,
    hash: Vec<u8>,
    fails: u32,
    /// No tries before this time, in seconds since 1970.
    until: u64,
}

impl Stored {
    fn new(pin: &str, iterations: u32) -> Option<Self> {
        let mut salt = vec![0; 16];
        getrandom::fill(&mut salt).ok()?;
        let hash = derive(pin.as_bytes(), &salt, iterations).to_vec();
        Some(Self {
            iterations,
            salt,
            hash,
            fails: 0,
            until: 0,
        })
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('$');
        (parts.next()? == "v1").then_some(())?;
        Some(Self {
            iterations: parts.next()?.parse().ok()?,
            salt: unhex(parts.next()?)?,
            hash: unhex(parts.next()?)?,
            fails: parts.next()?.parse().ok()?,
            until: parts.next()?.parse().ok()?,
        })
    }

    fn text(&self) -> String {
        format!(
            "v1${}${}${}${}${}",
            self.iterations,
            hex(&self.salt),
            hex(&self.hash),
            self.fails,
            self.until
        )
    }

    /// Checks a PIN and counts the tries. `now` in seconds since 1970.
    fn attempt(&mut self, pin: &str, now: u64) -> Attempt {
        if now < self.until {
            return Attempt::Wait(self.until - now);
        }
        let got = derive(pin.as_bytes(), &self.salt, self.iterations);
        // Takes the same time wherever the first difference is.
        let differences = got
            .iter()
            .zip(&self.hash)
            .fold(got.len() ^ self.hash.len(), |all, (a, b)| {
                all | usize::from(a ^ b)
            });
        if differences == 0 {
            (self.fails, self.until) = (0, 0);
            return Attempt::Right;
        }
        self.fails = self.fails.saturating_add(1);
        if self.fails <= FREE_TRIES {
            return Attempt::Wrong;
        }
        let wait = 30u64 << (self.fails - FREE_TRIES - 1).min(5);
        self.until = now + wait;
        Attempt::Wait(wait)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    Right,
    Wrong,
    /// Too many wrong tries: seconds until the next one.
    Wait(u64),
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether there is a PIN. A damaged entry counts, so that it can't open the app.
pub fn has_pin() -> bool {
    secrets::load(&entry()).is_some()
}

/// Takes a moment, so not for the UI thread.
pub fn set_pin(pin: &str) -> bool {
    PIN_LENGTH.contains(&pin.chars().count())
        && Stored::new(pin, ITERATIONS).is_some_and(|s| secrets::store(&entry(), &s.text()))
}

/// Takes a moment, so not for the UI thread.
pub fn check(pin: &str) -> Attempt {
    let Some(mut stored) = secrets::load(&entry()).and_then(|t| Stored::parse(&t)) else {
        return Attempt::Wrong;
    };
    let result = stored.attempt(pin, now());
    secrets::store(&entry(), &stored.text());
    result
}

pub fn remove() {
    secrets::delete(&entry());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PIN that differs from run to run.
    fn random_pin() -> String {
        let mut bytes = [0; 4];
        getrandom::fill(&mut bytes).unwrap();
        hex(&bytes)
    }

    #[test]
    fn matches_the_published_vectors() {
        let vectors = include_str!("../testdata/pbkdf2.txt");
        let mut checked = 0;
        for line in vectors.lines().filter(|l| !l.starts_with('#')) {
            let mut field = line.split(' ');
            let mut next = || field.next().unwrap();
            let (pin, salt, rounds, hash) = (next(), next(), next(), next());
            let got = derive(pin.as_bytes(), salt.as_bytes(), rounds.parse().unwrap());
            assert_eq!(hex(&got), hash, "{line}");
            checked += 1;
        }
        assert_eq!(checked, 2);
    }

    #[test]
    fn wrong_tries_cost_more_and_more_time() {
        let pin = random_pin();
        let wrong = format!("{pin}x");
        let mut s = Stored::new(&pin, 10).unwrap();
        assert_eq!(s.attempt(&pin, 100), Attempt::Right);
        for _ in 0..FREE_TRIES {
            assert_eq!(s.attempt(&wrong, 100), Attempt::Wrong);
        }
        assert_eq!(s.attempt(&wrong, 100), Attempt::Wait(30));
        // Not even the right one counts while waiting.
        assert_eq!(s.attempt(&pin, 110), Attempt::Wait(20));
        assert_eq!(s.attempt(&wrong, 130), Attempt::Wait(60));
        let again = Stored::parse(&s.text()).unwrap();
        assert_eq!(again, s);
        assert_eq!(s.attempt(&pin, 190), Attempt::Right);
        assert_eq!((s.fails, s.until), (0, 0));
    }

    #[test]
    fn the_stored_text_holds_no_pin_and_damage_opens_nothing() {
        let pin = random_pin();
        let s = Stored::new(&pin, 10).unwrap();
        assert!(!s.text().contains(&pin));
        assert_ne!(s.salt, Stored::new(&pin, 10).unwrap().salt);
        for bad in ["", "v1$10$zz$00$0$0", "v2$10$00$00$0$0", "v1$10$00"] {
            assert_eq!(Stored::parse(bad), None, "{bad}");
        }
    }
}
