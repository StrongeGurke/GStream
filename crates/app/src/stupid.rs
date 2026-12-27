//! Stupid Mode: a second, very silly explanation for texts the interface shows anyway. All of it
//! is written down in `lang/stupid.json`; nothing is generated or sent anywhere. The keys are the
//! same English texts as in `i18n`, so the normal explanation is always at hand.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, OnceLock};

use crate::i18n::{self, mark};

/// About access, privacy, safety or losing data: the plain text stays on screen, above the joke.
const SERIOUS: &[&str] = &[
    "Your account isn't allowed to do this.",
    "Your account isn't allowed to play this.",
    "Your account isn't allowed to use SyncPlay on this server.",
    "This server isn't encrypted. Over Tor, strangers could read your password and everything else.",
    "Risky: the last relay could read your sign-in and everything you watch. Onion addresses never need this.",
    "Tor hides where you connect from. Your server knows who signs in, what you watch and the name of this device.",
    "Your provider can see that you use Tor. Somebody who watches both ends at once can match the timing.",
    "Tor didn't work, so Tor mode is off now and GStream connects directly.",
    "Titles, times and ratings go from the server to trakt.tv, with every player you use. Tor mode doesn't cover that.",
    "The plugin keeps it in its settings, which administrators of the server can read. GStream never shows, logs or saves it.",
    "Encrypted by the Windows Credential Manager. Passwords are never stored. Sign out in Account to remove one.",
    "Version, hardware, settings and the log, with names, addresses and ids removed. You see it before you share it.",
    "This download isn't signed by GStream's developer, so it was thrown away. Nothing was changed.",
    "GStream and everything it has stored on this PC.",
    "Removes titles from your history on Trakt.",
];

/// Words worth knowing, shown with the preview.
pub const WORDS: &[&str] = &[
    mark(
        "Direct play: the file arrives exactly as it is on the server, and this PC does the decoding.",
    ),
    mark(
        "Remux: the server puts the same picture and sound into another container, without changing them.",
    ),
    mark(
        "Transcoding: the server converts the video while it plays, which needs a lot of computing power.",
    ),
    mark("Codec: the method that packs picture or sound, and that the player has to understand."),
    mark("Bitrate: how much data per second the video needs."),
    mark("HDR: a picture with a wider range of brightness and colors."),
    mark("Hardware decoding: the graphics card unpacks the video instead of the processor."),
    mark(
        "Tor: a network that passes your connection through three relays, so the server doesn't see your address.",
    ),
    mark("SyncPlay: Jellyfin keeps playback on several devices at the same place."),
    mark("Signature: proof that an update really comes from the developer and wasn't changed."),
];

/// English, German, French and Spanish, in the order of `i18n`.
static TEXTS: LazyLock<HashMap<String, [String; 4]>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../lang/stupid.json"))
        .inspect_err(|e| log::error!("stupid.json: {e}"))
        .unwrap_or_default()
});

static ON: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// The silly version of a text on screen.
pub struct Silly {
    pub text: String,
    /// The plain text has to stay visible.
    pub serious: bool,
}

/// For a text as it is shown, if Stupid Mode is on and there is something to say.
pub fn explain(shown: &str) -> Option<Silly> {
    ON.load(Ordering::Relaxed)
        .then(|| look_up(i18n::current(), shown))
        .flatten()
}

/// The silly version no matter whether the mode is on, for the preview.
pub fn sample(shown: &str) -> Option<String> {
    look_up(i18n::current(), shown).map(|s| s.text)
}

/// Both versions in one, for places that hold a single text such as tooltips and messages.
pub fn both(shown: &str) -> Option<String> {
    explain(shown).map(|s| match s.serious {
        true => format!("{shown}\n{}", s.text),
        false => format!("{}\n({shown})", s.text),
    })
}

struct Template {
    /// The text between the `{names}`, one more than there are names.
    between: Vec<&'static str>,
    names: Vec<&'static str>,
    key: &'static str,
}

#[derive(Default)]
struct Index {
    exact: HashMap<&'static str, &'static str>,
    templates: Vec<Template>,
}

fn index(language: usize) -> &'static Index {
    static INDEX: [OnceLock<Index>; 4] = [const { OnceLock::new() }; 4];
    INDEX[language].get_or_init(|| {
        let mut index = Index::default();
        for key in TEXTS.keys() {
            let plain = i18n::in_language(language, key);
            if plain.contains('{') {
                index.templates.extend(template(plain, key));
            } else {
                index.exact.insert(plain, key);
            }
        }
        // The most specific one first.
        index
            .templates
            .sort_by_key(|t| std::cmp::Reverse(t.between.iter().map(|s| s.len()).sum::<usize>()));
        index
    })
}

fn template(plain: &'static str, key: &'static str) -> Option<Template> {
    let (mut between, mut names, mut rest) = (Vec::new(), Vec::new(), plain);
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}')?;
        between.push(before);
        names.push(name);
        rest = after;
    }
    between.push(rest);
    Some(Template {
        between,
        names,
        key,
    })
}

/// What stands where the names are, if the text was made from this template.
fn values<'a>(t: &Template, shown: &'a str) -> Option<Vec<&'a str>> {
    let mut rest = shown.strip_prefix(t.between[0])?;
    let mut out = Vec::with_capacity(t.names.len());
    for (i, next) in t.between.iter().enumerate().skip(1) {
        let end = if i == t.names.len() {
            rest.strip_suffix(next)?.len()
        } else {
            rest.find(next)?
        };
        out.push(&rest[..end]);
        rest = &rest[end + next.len()..];
    }
    Some(out)
}

fn look_up(language: usize, shown: &str) -> Option<Silly> {
    let index = index(language);
    let (key, found) = match index.exact.get(shown) {
        Some(key) => (*key, Vec::new()),
        None => index.templates.iter().find_map(|t| {
            let values = values(t, shown)?;
            Some((t.key, t.names.iter().copied().zip(values).collect()))
        })?,
    };
    let mut text = TEXTS.get(key)?[language].clone();
    for (name, value) in found {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    Some(Silly {
        text,
        serious: SERIOUS.contains(&key),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn names(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(name, _)| name))
            .collect()
    }

    #[test]
    fn every_entry_belongs_to_a_text_and_speaks_all_languages() {
        assert!(TEXTS.len() > 100);
        let german: HashMap<String, String> =
            serde_json::from_str(include_str!("../lang/de.json")).unwrap();
        for (key, texts) in TEXTS.iter() {
            // The language test makes sure that the table has exactly the texts of the code.
            assert!(
                german.contains_key(key),
                "not a text of the interface: {key}"
            );
            for (language, text) in texts.iter().enumerate() {
                assert!(!text.trim().is_empty(), "{key}");
                assert_eq!(names(text), names(key), "{language}: {key}");
                let plain = i18n::in_language(language, key);
                let shown = plain.replace('{', "<").replace('}', ">");
                let found = look_up(language, &shown).map(|s| s.text);
                assert!(found.is_some() || !plain.contains('{'), "{language}: {key}");
                if !plain.contains('{') {
                    assert_eq!(look_up(language, plain).unwrap().text, *text);
                }
            }
        }
        for key in SERIOUS.iter().chain(WORDS) {
            assert!(TEXTS.contains_key(*key), "{key}");
        }
    }

    #[test]
    fn filled_in_values_return_in_the_silly_text() {
        let plain = i18n::in_language(1, "GStream has no decoder for {codec}.");
        let silly = look_up(1, &plain.replace("{codec}", "AV1")).unwrap().text;
        assert!(silly.contains("AV1") && !silly.contains('{'), "{silly}");
        assert!(look_up(0, "A film with a title of its own").is_none());
    }
}
