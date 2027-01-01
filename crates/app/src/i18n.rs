//! Languages of the interface. The English text in the code is the key; `lang/*.json` holds the
//! others. A test compares them with the code, so a language is either complete or fails to build
//! a release.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use gstream_api::{Error, Refusal};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// Like Windows, English if that isn't available.
    Auto,
    #[default]
    English,
    German,
    French,
    Spanish,
}

/// Code and file of everything but English, in the order of `Language`.
const FILES: [(&str, &str); 3] = [
    ("de", include_str!("../lang/de.json")),
    ("fr", include_str!("../lang/fr.json")),
    ("es", include_str!("../lang/es.json")),
];

/// English and the others.
pub const LANGUAGES: usize = FILES.len() + 1;

type Table = HashMap<String, String>;

static TABLES: [OnceLock<Table>; FILES.len()] = [const { OnceLock::new() }; FILES.len()];
/// 0 is English, others are one more than their place in `FILES`.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

impl Language {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::English,
        Self::German,
        Self::French,
        Self::Spanish,
    ];

    /// In the language itself, so that everyone finds their own.
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto if crate::ui::TOUCH => tr("Same as the device"),
            Self::Auto => tr("Same as Windows"),
            Self::English => "English",
            Self::German => "Deutsch",
            Self::French => "Français",
            Self::Spanish => "Español",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Auto => matching(&crate::system::language()),
            Self::English => 0,
            Self::German => 1,
            Self::French => 2,
            Self::Spanish => 3,
        }
    }
}

/// For a tag like `de-AT`.
fn matching(tag: &str) -> usize {
    let code = tag.split(['-', '_']).next().unwrap_or_default();
    FILES
        .iter()
        .position(|(c, _)| code.eq_ignore_ascii_case(c))
        .map_or(0, |i| i + 1)
}

pub fn set(language: Language) {
    CURRENT.store(language.index(), Ordering::Relaxed);
}

fn table(n: usize) -> &'static Table {
    TABLES[n].get_or_init(|| {
        serde_json::from_str(FILES[n].1)
            .inspect_err(|e| log::error!("language {}: {e}", FILES[n].0))
            .unwrap_or_default()
    })
}

/// The place of the current language: 0 is English, others are one more than their place in `FILES`.
pub fn current() -> usize {
    CURRENT.load(Ordering::Relaxed)
}

pub fn in_language(n: usize, text: &str) -> &str {
    match n {
        0 => text,
        n => table(n - 1).get(text).map_or(text, String::as_str),
    }
}

/// Where a text speaks of Windows, and Android needs other words.
const ON_ANDROID: [(&str, &str); 21] = [
    (mark("Made for this PC"), mark("Made for this device")),
    (
        mark("GStream asks your graphics driver which formats it can decode and picks a profile."),
        mark("GStream asks Android which formats your device can decode and picks a profile."),
    ),
    (
        mark("Least power and memory. For laptops and older PCs."),
        mark("Least power and memory. For older devices."),
    ),
    (
        mark("Connect  ·  Optimize for this PC  ·  Make it yours"),
        mark("Connect  ·  Optimize for this device  ·  Make it yours"),
    ),
    (
        mark("Less movement, for comfort or on slow PCs."),
        mark("Less movement, for comfort or on slow devices."),
    ),
    (mark("Stored on this PC"), mark("Stored on this device")),
    (
        mark(
            "“Original” plays files untouched and decodes them on this PC. Lower limits ask the server to convert.",
        ),
        mark(
            "“Original” plays files untouched and decodes them on this device. Lower limits ask the server to convert.",
        ),
    ),
    (
        mark(
            "This server doesn't convert video for your account, so everything plays untouched and is decoded on this PC.",
        ),
        mark(
            "This server doesn't convert video for your account, so everything plays untouched and is decoded on this device.",
        ),
    ),
    (
        mark(
            "Automatic uses D3D11VA, which is zero-copy on NVIDIA, AMD and Intel, and falls back to the CPU for formats the GPU can't decode.",
        ),
        mark(
            "Automatic uses MediaCodec, the video hardware of the device, and falls back to the CPU for formats it can't decode.",
        ),
    ),
    (mark("Same as Windows"), mark("Same as Android")),
    (mark("Windows default"), mark("System default")),
    (
        mark("Your Jellyfin library, as it should feel on Windows."),
        mark("Your Jellyfin library, as it should feel on Android."),
    ),
    (
        mark("Your server lists devices by name. Off shows “Windows PC” from the next start on."),
        mark("Your server lists devices by name. Off shows “Android” from the next start on."),
    ),
    (
        mark("Windows didn't keep the sign-in."),
        mark("Android didn't keep the sign-in."),
    ),
    (
        mark("Stored in the Windows Credential Manager for this address."),
        mark("Stored encrypted with the Android Keystore for this address."),
    ),
    (
        mark("Only if the service needs one. Stored in the Windows Credential Manager."),
        mark("Only if the service needs one. Stored encrypted with the Android Keystore."),
    ),
    (
        mark("Windows offers no working audio output."),
        mark("Android offers no working audio output."),
    ),
    (
        mark("Sound now goes through the standard Windows output."),
        mark("Sound now goes through the standard Android output."),
    ),
    (
        mark(
            "Uses HDR on displays that have it switched on in Windows. Otherwise HDR is tone mapped.",
        ),
        mark("Uses HDR on displays that can show it. Otherwise HDR is tone mapped."),
    ),
    (
        mark("Tell the server this PC's name"),
        mark("Tell the server this device's name"),
    ),
    (
        mark("GStream closes and Windows finishes the removal."),
        mark("GStream closes and Android finishes the removal."),
    ),
];

fn worded(text: &str) -> &str {
    if cfg!(target_os = "android") {
        ON_ANDROID
            .iter()
            .find(|(windows, _)| *windows == text)
            .map_or(text, |(_, android)| android)
    } else {
        text
    }
}

/// The text in the current language, or unchanged when it isn't one of ours.
pub fn tr(text: &str) -> &str {
    in_language(current(), worded(text))
}

/// Like `tr`, with every `{name}` replaced.
pub fn tr_with(text: &str, values: &[(&str, &dyn Display)]) -> String {
    fill(tr(text), values)
}

/// Singular or plural, `{n}` is the number.
pub fn tr_count(one: &str, many: &str, n: usize) -> String {
    fill(tr(if n == 1 { one } else { many }), &[("n", &n)])
}

fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    // One pass, so that a title with braces in it stays as it is.
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('}') else { break };
        match values.iter().find(|(k, _)| *k == &rest[1..end]) {
            Some((_, v)) => out.push_str(&v.to_string()),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

/// What an error means. The `api` crate only speaks English, for the log.
pub fn error(e: &Error) -> String {
    let mbit = |b: &i64| format!("{:.1}", *b as f64 / 1e6);
    match e {
        Error::Unreachable => tr("Can't reach the server. Check the address and your connection."),
        Error::Timeout => tr("The server took too long to respond."),
        Error::Unauthorized => tr("Your session has expired or the credentials are wrong."),
        Error::Forbidden => tr("Your account isn't allowed to do this."),
        Error::NotFound => tr("This item no longer exists on the server."),
        Error::Server(code) => {
            return tr_with("The server reported an error ({code}).", &[("code", code)]);
        }
        Error::Decode(what) => {
            return tr_with(
                "The server sent an unexpected response ({what}).",
                &[("what", what)],
            );
        }
        Error::NotJellyfin => tr("No Jellyfin server found at this address."),
        Error::TooLarge => tr("This file is too large to open here."),
        Error::Blocked => tr("Blocked until Tor is connected."),
        Error::Interrupted => tr("The connection was changed. Try again."),
        Error::Insecure => {
            tr("This server isn't encrypted, and only encrypted connections are allowed.")
        }
        Error::Exposed => tr(
            "This server isn't encrypted. Over Tor, strangers could read your password and everything else.",
        ),
        Error::Local => tr("This server is in your home network, which Tor can't reach."),
        // Made by the app itself, in the right language.
        Error::Playback(why) => return why.clone(),
        Error::Refused(why) => match why {
            Refusal::NotAllowed => tr("Your account isn't allowed to play this."),
            Refusal::TooManyStreams => tr("Too many active streams. Try again later."),
            Refusal::Nothing => tr("The server has no playable file for this."),
            Refusal::LocalBitrate(b) => {
                return tr_with(
                    "The file is above the limit of {mbit} Mbit/s set in GStream, and the server doesn't convert it.",
                    &[("mbit", &mbit(b))],
                );
            }
            Refusal::ServerBitrate(Some(b)) => {
                return tr_with(
                    "The server limits your connection to {mbit} Mbit/s, which this file exceeds.",
                    &[("mbit", &mbit(b))],
                );
            }
            Refusal::ServerBitrate(None) => tr(
                "The server doesn't offer the original file, most likely because of its bitrate limit for connections from outside.",
            ),
            Refusal::ForcedConversion => tr(
                "The server only plays remote files converted for your account, but conversion isn't available.",
            ),
            Refusal::Disc => tr(
                "This is a DVD or Blu-ray folder, which only plays after repackaging on the server.",
            ),
            Refusal::Manifest => tr(
                "This stream consists of segments and only plays after repackaging on the server.",
            ),
            Refusal::Codec(c) => {
                return tr_with(
                    "GStream has no decoder for {codec}.",
                    &[("codec", &c.to_uppercase())],
                );
            }
            Refusal::Other => tr("The server refused to play this."),
        },
    }
    .to_owned()
}

/// How dates are written.
#[derive(Clone, Copy)]
pub enum Date {
    /// Dec 27, 2026
    Day,
    /// Sun Dec 27
    Short,
    /// Sunday, Dec 27
    Weekday,
}

pub fn date<T: chrono::TimeZone>(t: &chrono::DateTime<T>, style: Date) -> String
where
    T::Offset: Display,
{
    use chrono::Locale;
    let n = CURRENT.load(Ordering::Relaxed);
    let locale = [Locale::en_US, Locale::de_DE, Locale::fr_FR, Locale::es_ES][n];
    let format = match (style, n) {
        (Date::Day, 0) => "%b %-d, %Y",
        (Date::Short, 0) => "%a %b %-d",
        (Date::Weekday, 0) => "%A, %b %-d",
        (Date::Day, 1) => "%-d. %b %Y",
        (Date::Short, 1) => "%a, %-d. %b",
        (Date::Weekday, 1) => "%A, %-d. %b",
        (Date::Day, _) => "%-d %b %Y",
        (Date::Short, _) => "%a %-d %b",
        (Date::Weekday, _) => "%A %-d %b",
    };
    t.format_localized(format, locale).to_string()
}

/// A day without a time, in full.
pub fn day(day: chrono::NaiveDate) -> String {
    let noon = day.and_time(chrono::NaiveTime::MIN).and_utc();
    date(&noon, Date::Day)
}

/// Marks a text in a constant that is translated where it is shown.
pub const fn mark(text: &'static str) -> &'static str {
    text
}

/// The names a text has places for, which every translation of it needs.
#[cfg(test)]
pub(crate) fn placeholders(text: &str) -> std::collections::BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|p| p.split_once('}').map(|(name, _)| name))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    /// Every string literal handed to `tr` and friends.
    fn used(dir: &Path, out: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                used(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let code = std::fs::read_to_string(&path).unwrap();
                let code = code.split("#[cfg(test)]").next().unwrap();
                // What the server expects stays as it is.
                for call in ["sync_command(", "streams(", "add_to(ui, cx, "] {
                    assert!(!code.contains(&format!("{call}tr(")), "{call} in {path:?}");
                }
                collect(code, out);
            }
        }
    }

    fn collect(code: &str, out: &mut BTreeSet<String>) {
        for call in ["tr(", "tr_with(", "tr_count(", "mark("] {
            for (at, _) in code.match_indices(call) {
                let before = code[..at].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                    continue;
                }
                let mut rest = code[at + call.len()..].trim_start();
                for _ in 0..if call == "tr_count(" { 2 } else { 1 } {
                    let Some(text) = literal(&mut rest) else {
                        break;
                    };
                    out.insert(text);
                    rest = rest.trim_start_matches(',').trim_start();
                }
            }
        }
    }

    fn literal(rest: &mut &str) -> Option<String> {
        let body = rest.strip_prefix('"')?;
        let mut out = String::new();
        let mut chars = body.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    *rest = &body[i + 1..];
                    return Some(out);
                }
                '\\' => match chars.next()?.1 {
                    'n' => out.push('\n'),
                    '\n' => {
                        let left = chars.as_str();
                        let skip = left.len() - left.trim_start().len();
                        for _ in 0..left[..skip].chars().count() {
                            chars.next();
                        }
                    }
                    other => out.push(other),
                },
                _ => out.push(c),
            }
        }
        None
    }

    #[test]
    fn every_language_is_complete() {
        let mut texts = BTreeSet::new();
        used(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut texts,
        );
        assert!(texts.len() > 10);
        let mut problems = Vec::new();
        for (n, (code, _)) in FILES.iter().enumerate() {
            let table = table(n);
            for t in &texts {
                match table.get(t) {
                    None => problems.push(format!("{code} misses {t:?}")),
                    Some(x) if x.trim().is_empty() => problems.push(format!("{code} empty {t:?}")),
                    Some(x) if placeholders(x) != placeholders(t) => {
                        problems.push(format!("{code} has other values in {t:?}"));
                    }
                    Some(_) => {}
                }
            }
            for t in table.keys().filter(|t| !texts.contains(*t)) {
                problems.push(format!("{code} has unused {t:?}"));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn values_are_filled_in_once() {
        let all = [("a", &"{b}" as &dyn Display), ("b", &2)];
        assert_eq!(fill("{a} and {b}, {c} {", &all), "{b} and 2, {c} {");
    }

    #[test]
    fn windows_languages_are_recognized() {
        assert_eq!(matching("de-AT"), 1);
        assert_eq!(matching("es"), 3);
        assert_eq!(matching("ja-JP"), 0);
        assert_eq!(matching(""), 0);
    }
}
