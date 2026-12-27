//! What Discord gets to see: templates, placeholders and everything that keeps private things
//! private. Pure text work, the connection is in `discord.rs`.

use std::collections::{BTreeMap, BTreeSet};

use gstream_api::models::{Item, Kind, MediaSource};
use gstream_api::net;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::i18n::{mark, tr};
use crate::ui::widgets::runtime;

/// Part of the project itself, so Discord can always load it.
pub const LOGO: &str =
    "https://raw.githubusercontent.com/StrongeGurke/GStream/main/assets/icon-256.png";

/// An application id given at build time. The project has none of its own.
pub const BUILT_IN: Option<&str> = option_env!("GSTREAM_DISCORD_APP");

// --- Settings ---

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Discord {
    pub enabled: bool,
    /// Application id of the user.
    pub app: String,
    /// Name of the template in use, one of the user's or built in.
    pub template: String,
    pub templates: Vec<Template>,
    pub privacy: Privacy,
    /// "Keep this private", until GStream ends.
    #[serde(skip)]
    pub hush: bool,
}

impl Default for Discord {
    fn default() -> Self {
        Self {
            enabled: false,
            app: String::new(),
            template: STANDARD.into(),
            templates: Vec::new(),
            privacy: Privacy::default(),
            hush: false,
        }
    }
}

impl Discord {
    pub fn id(&self) -> Option<&str> {
        let own = Some(self.app.trim()).filter(|id| !id.is_empty());
        own.or(BUILT_IN).filter(|id| crate::discord::is_id(id))
    }

    pub fn current(&self) -> Template {
        let own = self.templates.iter().find(|t| t.name == self.template);
        own.cloned().unwrap_or_else(|| built_in(&self.template))
    }

    pub fn is_built_in(&self) -> bool {
        !self.templates.iter().any(|t| t.name == self.template)
    }

    /// Stores a changed template. The built-in ones stay as they are, a copy takes their place.
    pub fn keep(&mut self, mut t: Template) {
        if let Some(old) = self.templates.iter_mut().find(|o| o.name == t.name) {
            *old = t;
            return;
        }
        t.name = self.free_name(tr("My template"));
        self.template.clone_from(&t.name);
        self.templates.push(t);
    }

    /// The name itself, or with a number if it is taken.
    pub fn free_name(&self, wanted: &str) -> String {
        let taken = |n: &str| {
            let own = self.templates.iter().any(|t| t.name == n);
            own || BUILT_IN_TEMPLATES.contains(&n) || BUILT_IN_TEMPLATES.iter().any(|b| tr(b) == n)
        };
        let wanted: String = wanted.trim().chars().take(40).collect();
        let base = if wanted.is_empty() {
            tr("My template").to_owned()
        } else {
            wanted
        };
        if !taken(&base) {
            return base;
        }
        let mut names = (2..).map(|n| format!("{base} {n}"));
        names.find(|n| !taken(n)).unwrap_or(base)
    }
}

/// What is told about one kind of media.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Share {
    #[default]
    Everything,
    /// That something is playing, but not what.
    Kind,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    pub hidden: BTreeSet<Field>,
    pub share: [Share; 4],
    pub while_paused: bool,
    /// Titles for adults only are never named.
    pub no_adult: bool,
    /// Ids of libraries whose content is never named.
    pub libraries: BTreeSet<String>,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            hidden: BTreeSet::new(),
            share: Default::default(),
            while_paused: true,
            no_adult: true,
            libraries: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Field {
    Title,
    Series,
    Episode,
    Artist,
    Album,
    Facts,
    Quality,
    Time,
    Picture,
    Links,
}

pub const FIELDS: [(Field, &str); 10] = [
    (Field::Title, mark("Title")),
    (Field::Series, mark("Name of the series")),
    (Field::Episode, mark("Season and episode")),
    (Field::Artist, mark("Artist")),
    (Field::Album, mark("Album")),
    (Field::Facts, mark("Year, genre and rating")),
    (Field::Quality, mark("Quality")),
    (Field::Time, mark("Position and length")),
    (Field::Picture, mark("Cover")),
    (Field::Links, mark("Links")),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Movie,
    Episode,
    Music,
    Live,
}

impl Media {
    pub const ALL: [Self; 4] = [Self::Movie, Self::Episode, Self::Music, Self::Live];

    pub fn of(item: &Item) -> Self {
        match item.kind {
            Kind::Episode => Self::Episode,
            Kind::TvChannel | Kind::Program => Self::Live,
            _ if item.is_audio() => Self::Music,
            _ => Self::Movie,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Movie => mark("Movies"),
            Self::Episode => mark("Series"),
            Self::Music => mark("Music"),
            Self::Live => mark("Live TV"),
        }
    }

    fn vague(self) -> &'static str {
        match self {
            Self::Movie => tr("A movie"),
            Self::Episode => tr("A series"),
            Self::Music => tr("Music"),
            Self::Live => tr("Live TV"),
        }
    }
}

// --- Templates ---

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub name: String,
    /// One look for everything, the first one, instead of one per kind of media.
    pub uniform: bool,
    pub looks: [Look; 4],
}

impl Template {
    pub fn slot(&self, m: Media) -> usize {
        if self.uniform { 0 } else { m as usize }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verb {
    Playing,
    #[default]
    Watching,
    Listening,
    Competing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Picture {
    #[default]
    Cover,
    Logo,
    Nothing,
    /// A public address, or the name of a picture uploaded to the application.
    Own(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Time {
    /// A bar from start to end.
    #[default]
    Progress,
    Elapsed,
    Nothing,
}

/// What the member list shows after the verb.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Headline {
    App,
    #[default]
    First,
    Second,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Link {
    /// The page about the title in a public database.
    #[default]
    Info,
    Trailer,
    Own(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    pub label: String,
    pub link: Link,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub verb: Verb,
    /// Replaces the name of the application, if Discord goes along.
    pub name: String,
    pub first: String,
    pub second: String,
    pub large: Picture,
    pub large_text: String,
    pub small: Picture,
    pub small_text: String,
    pub time: Time,
    pub headline: Headline,
    /// At most two.
    pub buttons: Vec<Button>,
}

pub const STANDARD: &str = mark("Standard");
const MINIMAL: &str = mark("Minimal");
const DETAILED: &str = mark("Detailed");
pub const BUILT_IN_TEMPLATES: [&str; 3] = [STANDARD, MINIMAL, DETAILED];

/// Unknown names give the standard one.
pub fn built_in(name: &str) -> Template {
    let look = |verb, first: &str, second: &str, large_text: &str| Look {
        verb,
        first: first.into(),
        second: second.into(),
        large_text: large_text.into(),
        small: Picture::Logo,
        small_text: "GStream".into(),
        ..Look::default()
    };
    let (watch, listen) = (Verb::Watching, Verb::Listening);
    match name {
        MINIMAL => {
            let plain = |verb, first: &str| Look {
                large: Picture::Logo,
                small: Picture::Nothing,
                small_text: String::new(),
                time: Time::Nothing,
                ..look(verb, first, "", "")
            };
            Template {
                name: MINIMAL.into(),
                uniform: false,
                looks: [
                    plain(watch, "{title}"),
                    plain(watch, "{series}"),
                    plain(listen, "{title}"),
                    plain(watch, "{channel}"),
                ],
            }
        }
        DETAILED => {
            let more = |l: Look, label: &str| Look {
                small_text: "{status}[ · {quality}]".into(),
                buttons: vec![Button {
                    label: label.into(),
                    link: Link::Info,
                }],
                ..l
            };
            let about = tr("About this title");
            Template {
                name: DETAILED.into(),
                uniform: false,
                looks: [
                    more(
                        look(
                            watch,
                            "{title}[ ({year})]",
                            "[{paused}][ · {genre}][ · {quality}]",
                            "{title}[ · {duration}][ · {rating}]",
                        ),
                        about,
                    ),
                    more(
                        look(
                            watch,
                            "{series}",
                            "[{paused}][ · {code}][ · {title}]",
                            "{season}[ · {quality}]",
                        ),
                        about,
                    ),
                    more(
                        look(
                            listen,
                            "{title}",
                            "{artist}",
                            "{album}[ ({year})][ · {quality}]",
                        ),
                        about,
                    ),
                    look(watch, "{title}", "{channel}[ · {quality}]", "{channel}"),
                ],
            }
        }
        _ => Template {
            name: STANDARD.into(),
            uniform: false,
            looks: [
                look(
                    watch,
                    "{title}[ ({year})]",
                    "[{paused}][ · {genre}]",
                    "{title}",
                ),
                look(
                    watch,
                    "{series}",
                    "[{paused}][ · {code}][ · {title}]",
                    "{series}",
                ),
                look(listen, "{title}", "{artist}", "{album}"),
                look(watch, "{title}", "{channel}", "{channel}"),
            ],
        },
    }
}

/// Name, what hides it, and what it stands for.
pub const PLACEHOLDERS: [(&str, Field, &str); 21] = [
    ("title", Field::Title, mark("Title")),
    ("original", Field::Title, mark("Original title")),
    ("series", Field::Series, mark("Name of the series")),
    ("season", Field::Episode, mark("Season")),
    ("episode", Field::Episode, mark("Number of the episode")),
    ("code", Field::Episode, mark("Short, like S1 E4")),
    ("artist", Field::Artist, mark("Artist")),
    ("album", Field::Album, mark("Album")),
    ("channel", Field::Title, mark("Channel")),
    ("year", Field::Facts, mark("Year")),
    ("genre", Field::Facts, mark("Genre")),
    ("rating", Field::Facts, mark("Rating")),
    ("type", Field::Facts, mark("Kind of media")),
    ("quality", Field::Quality, mark("Quality")),
    ("codec", Field::Quality, mark("Codec")),
    ("position", Field::Time, mark("Position")),
    ("duration", Field::Time, mark("Length")),
    ("remaining", Field::Time, mark("Time left")),
    ("percent", Field::Time, mark("Progress in percent")),
    ("status", Field::Facts, mark("Playing or paused")),
    ("paused", Field::Facts, mark("“Paused”, only while paused")),
];

pub fn unknown(text: &str) -> Option<&str> {
    let names = text.split('{').skip(1).filter_map(|p| p.split_once('}'));
    names
        .map(|(n, _)| n)
        .find(|n| !PLACEHOLDERS.iter().any(|(k, ..)| k == n))
}

// --- What is playing ---

pub struct Now<'a> {
    pub item: &'a Item,
    pub source: Option<&'a MediaSource>,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    /// Public address of the cover.
    pub cover: Option<&'a str>,
    /// Libraries the item is in. `None` if that isn't known.
    pub libraries: Option<&'a [String]>,
    /// Address of the Jellyfin server, which must not show up anywhere.
    pub server: &'a str,
    /// Unix time in seconds.
    pub clock: i64,
}

type Facts = BTreeMap<&'static str, String>;

fn facts(now: &Now, hidden: &BTreeSet<Field>) -> Facts {
    let i = now.item;
    let media = Media::of(i);
    let on_air = i.current_program.as_deref();
    let video = now.source.and_then(|s| s.streams("Video").next());
    let audio = now.source.and_then(|s| s.streams("Audio").next());
    let codec = if media == Media::Music { audio } else { video };
    let quality = match media {
        Media::Music => audio
            .and_then(|a| a.bit_rate)
            .map(|b| format!("{} kbps", b / 1000)),
        _ => video.and_then(|v| {
            let parts = [v.resolution(), v.range()];
            let text: Vec<_> = parts.into_iter().flatten().collect();
            (!text.is_empty()).then(|| text.join(" "))
        }),
    };
    let number = |n: Option<i32>| n.map(|n| n.to_string());
    let time = |known: bool, s: f64| (known && media != Media::Live).then(|| runtime(s));
    let known = now.duration > 0.0;
    let all = [
        (
            "title",
            Some(match (media, on_air) {
                (Media::Live, Some(p)) => p.name.clone(),
                _ => i.name.clone(),
            }),
        ),
        ("original", Some(i.original_title.clone())),
        ("series", Some(i.series_name.clone())),
        ("season", Some(i.season_name.clone())),
        ("episode", number(i.index_number)),
        ("code", Some(i.episode_code())),
        ("artist", Some(i.artist_line())),
        ("album", Some(i.album.clone())),
        (
            "channel",
            Some(if i.kind == Kind::TvChannel {
                i.name.clone()
            } else {
                i.channel_name.clone()
            }),
        ),
        ("year", number(i.production_year)),
        ("genre", i.genres.first().cloned()),
        ("rating", i.community_rating.map(|r| format!("★ {r:.1}"))),
        ("type", Some(tr(media.name()).into())),
        ("quality", quality),
        ("codec", codec.map(|s| s.codec.to_uppercase())),
        ("position", time(true, now.position)),
        ("duration", time(known, now.duration)),
        ("remaining", time(known, now.duration - now.position)),
        (
            "percent",
            known.then(|| format!("{:.0} %", now.position / now.duration * 100.0)),
        ),
        (
            "status",
            Some(tr(if now.paused { "Paused" } else { "Playing" }).into()),
        ),
        ("paused", now.paused.then(|| tr("Paused").into())),
    ];
    let field = |name| PLACEHOLDERS.iter().find(|(n, ..)| *n == name).map(|p| p.1);
    all.into_iter()
        .filter(|(name, _)| {
            matches!(*name, "status" | "paused")
                || field(*name).is_none_or(|f| !hidden.contains(&f))
        })
        .filter_map(|(name, v)| Some((name, v?)))
        .filter(|(_, v)| !v.trim().is_empty() && is_harmless(v, now.server))
        .collect()
}

/// Titles of unidentified files can be paths, and the name of the server isn't for strangers.
fn is_harmless(text: &str, server: &str) -> bool {
    let low = text.to_lowercase();
    let host = server.split("://").nth(1).unwrap_or(server);
    let host = host.split(['/', '?']).next().unwrap_or(host).to_lowercase();
    let name = host.rsplit_once(':').map_or(host.as_str(), |(h, _)| h);
    let drive = low
        .as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && matches!(w[2], b'\\' | b'/'));
    !drive
        && !low.contains(r"\\")
        && !low.starts_with('/')
        && !low.contains("://")
        && (name.len() < 4 || !low.contains(name))
}

/// Fills in the placeholders. A part in square brackets disappears as a whole if one of its
/// placeholders has no value, and separators that end up at an edge do as well.
fn fill(text: &str, facts: &Facts) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('[') {
        let Some((inner, after)) = tail.split_once(']') else {
            break;
        };
        out += &replace(before, facts).0;
        let (part, complete) = replace(inner, facts);
        if complete {
            out += &part;
        }
        rest = after;
    }
    out += &replace(rest, facts).0;
    let edge = |c: char| c.is_whitespace() || "·-–—|,:/".contains(c);
    out.trim_matches(edge).to_owned()
}

fn replace(text: &str, facts: &Facts) -> (String, bool) {
    let mut out = String::new();
    let mut complete = true;
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('{') {
        out += before;
        let Some((name, after)) = tail.split_once('}') else {
            out.push('{');
            rest = tail;
            continue;
        };
        match facts.get(name) {
            Some(v) => out += v,
            None => complete = false,
        }
        rest = after;
    }
    (out + rest, complete)
}

/// Discord takes 2 to 128 characters and counts like JavaScript.
fn fit(text: String, max: usize) -> String {
    let len = |s: &str| s.encode_utf16().count();
    match len(&text) {
        0 => text,
        1 => format!("“{text}”"),
        n if n <= max => text,
        _ => {
            let mut out = String::new();
            for c in text.chars() {
                if len(&out) + c.len_utf16() >= max {
                    break;
                }
                out.push(c);
            }
            out.truncate(out.trim_end().len());
            out + "…"
        }
    }
}

// --- The result ---

#[derive(Clone, Debug, Default)]
pub struct Activity {
    pub verb: Verb,
    pub name: String,
    pub details: String,
    pub state: String,
    pub large: String,
    pub large_text: String,
    pub small: String,
    pub small_text: String,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub headline: Headline,
    pub buttons: Vec<(String, String)>,
}

impl PartialEq for Activity {
    /// Times are worked out anew every time and swing a little.
    fn eq(&self, o: &Self) -> bool {
        let close = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() <= 3,
            _ => a == b,
        };
        let texts = |a: &Self| {
            [
                &a.name,
                &a.details,
                &a.state,
                &a.large,
                &a.large_text,
                &a.small,
                &a.small_text,
            ]
            .map(Clone::clone)
        };
        close(self.start, o.start)
            && close(self.end, o.end)
            && self.verb == o.verb
            && self.headline == o.headline
            && self.buttons == o.buttons
            && texts(self) == texts(o)
    }
}

impl Activity {
    pub fn to_json(&self) -> Value {
        let mut a = json!({
            "type": match self.verb {
                Verb::Playing => 0,
                Verb::Listening => 2,
                Verb::Watching => 3,
                Verb::Competing => 5,
            },
            "status_display_type": match self.headline {
                Headline::App => 0,
                Headline::Second => 1,
                Headline::First => 2,
            },
        });
        let mut put = |path: [&str; 2], text: &str| {
            if !text.is_empty() {
                if path[0].is_empty() {
                    a[path[1]] = text.into();
                } else {
                    a[path[0]][path[1]] = text.into();
                }
            }
        };
        put(["", "name"], &self.name);
        put(["", "details"], &self.details);
        put(["", "state"], &self.state);
        put(["assets", "large_image"], &self.large);
        put(["assets", "large_text"], &self.large_text);
        put(["assets", "small_image"], &self.small);
        put(["assets", "small_text"], &self.small_text);
        if let Some(t) = self.start {
            a["timestamps"]["start"] = t.into();
        }
        if let Some(t) = self.end {
            a["timestamps"]["end"] = t.into();
        }
        if !self.buttons.is_empty() {
            let button = |(label, url): &(String, String)| json!({"label": label, "url": url});
            a["buttons"] = self.buttons.iter().map(button).collect();
        }
        a
    }
}

/// Marks of film boards for adults only, from 18 years on.
fn is_adult(rating: &str) -> bool {
    let r = rating.to_uppercase();
    let mark = r.rsplit(['-', ' ', ':', '/']).next().unwrap_or(&r);
    r.contains("18") || r.contains("NC-17") || matches!(mark, "X" | "XXX")
}

/// Why nothing or little is shown, for the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Full,
    Vague,
    Nothing,
}

pub fn level(cfg: &Discord, now: &Now) -> Level {
    let p = &cfg.privacy;
    if cfg.hush || (now.paused && !p.while_paused) {
        return Level::Nothing;
    }
    match p.share[Media::of(now.item) as usize] {
        Share::Nothing => Level::Nothing,
        Share::Kind => Level::Vague,
        Share::Everything => {
            let private = !p.libraries.is_empty()
                // Better too careful than too late.
                && now.libraries.is_none_or(|l| l.iter().any(|id| p.libraries.contains(id)));
            let on_air = now.item.current_program.as_deref();
            let adult = is_adult(&now.item.official_rating)
                || on_air.is_some_and(|p| is_adult(&p.official_rating));
            if private || (p.no_adult && adult) {
                Level::Vague
            } else {
                Level::Full
            }
        }
    }
}

/// What to show for what is playing, `None` for nothing. The switch itself isn't looked at, so
/// the settings can show a preview.
pub fn compose(cfg: &Discord, now: &Now) -> Option<Activity> {
    let media = Media::of(now.item);
    let template = cfg.current();
    let look = &template.looks[template.slot(media)];
    match level(cfg, now) {
        Level::Nothing => return None,
        Level::Vague => {
            return Some(Activity {
                verb: look.verb,
                details: media.vague().into(),
                large: LOGO.into(),
                headline: Headline::App,
                ..Activity::default()
            });
        }
        Level::Full => {}
    }
    let hidden = &cfg.privacy.hidden;
    let facts = facts(now, hidden);
    // Texts typed by the user are checked as well, a pasted address is quickly overlooked.
    let text = |t: &str| {
        let t = fit(fill(t, &facts), 128);
        if is_harmless(&t, now.server) {
            t
        } else {
            String::new()
        }
    };
    let picture = |p: &Picture| match p {
        Picture::Nothing => String::new(),
        Picture::Logo => LOGO.into(),
        Picture::Cover => now
            .cover
            .filter(|c| !hidden.contains(&Field::Picture) && net::is_public(c, now.server))
            .unwrap_or(LOGO)
            .into(),
        Picture::Own(p) if net::is_public(p, now.server) => p.clone(),
        Picture::Own(p) if is_asset(p) => p.clone(),
        Picture::Own(_) => String::new(),
    };
    let large = picture(&look.large);
    // Twice the same looks like a mistake.
    let small = Some(picture(&look.small)).filter(|s| *s != large);
    let small = small.unwrap_or_default();
    let words = |shown: &str, t: &str| {
        if shown.is_empty() {
            String::new()
        } else {
            text(t)
        }
    };
    let (large_text, small_text) = (
        words(&large, &look.large_text),
        words(&small, &look.small_text),
    );
    let timed = !now.paused && !hidden.contains(&Field::Time) && look.time != Time::Nothing;
    let start = now.clock - now.position as i64;
    let ends = look.time == Time::Progress && media != Media::Live && now.duration > 0.0;
    let mut details = text(&look.first);
    let mut state = text(&look.second);
    if details.is_empty() {
        details = std::mem::take(&mut state);
    }
    if details.is_empty() {
        details = media.vague().into();
    }
    Some(Activity {
        verb: look.verb,
        name: text(&look.name),
        details,
        state,
        large,
        large_text,
        small,
        small_text,
        start: timed.then_some(start),
        end: (timed && ends).then_some(start + now.duration as i64),
        headline: look.headline,
        buttons: buttons(look, now, hidden, &text),
    })
}

pub fn is_asset(name: &str) -> bool {
    let ok = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    !name.is_empty() && name.len() <= 64 && name.bytes().all(ok)
}

fn buttons(
    look: &Look,
    now: &Now,
    hidden: &BTreeSet<Field>,
    text: &dyn Fn(&str) -> String,
) -> Vec<(String, String)> {
    let one = |b: &Button| {
        let url = match &b.link {
            Link::Own(url) => Some(url.as_str()),
            _ if hidden.contains(&Field::Links) => None,
            Link::Info => info(now.item),
            Link::Trailer => trailer(now.item),
        }?;
        let label = fit(text(&b.label), 32);
        (!label.is_empty() && url.len() <= 512 && net::is_public(url, now.server))
            .then(|| (label, url.to_owned()))
    };
    look.buttons.iter().take(2).filter_map(one).collect()
}

fn host_is(url: &str, hosts: &[&str]) -> bool {
    let host = url.split("://").nth(1).and_then(|r| r.split('/').next());
    host.is_some_and(|h| {
        let h = h.trim_start_matches("www.");
        hosts.contains(&h)
    })
}

/// Pages of databases everybody knows. Other links of the server could lead anywhere.
fn info(item: &Item) -> Option<&str> {
    let known = [
        "themoviedb.org",
        "imdb.com",
        "musicbrainz.org",
        "thetvdb.com",
        "tvmaze.com",
        "trakt.tv",
        "theaudiodb.com",
    ];
    let mut urls = item.external_urls.iter().map(|l| l.url.as_str());
    urls.find(|u| host_is(u, &known))
}

fn trailer(item: &Item) -> Option<&str> {
    let known = ["youtube.com", "youtu.be", "vimeo.com"];
    let mut urls = item.remote_trailers.iter().map(|l| l.url.as_str());
    urls.find(|u| host_is(u, &known))
}

/// The first cover from a database everybody knows, in a sensible size.
pub fn public_cover(found: &[String]) -> Option<String> {
    let known = [
        "image.tmdb.org",
        "artworks.thetvdb.com",
        "assets.fanart.tv",
        "coverartarchive.org",
        "r2.theaudiodb.com",
        "theaudiodb.com",
        "static.tvmaze.com",
    ];
    let url = found.iter().find(|u| host_is(u, &known))?;
    let url = url.replace("image.tmdb.org/t/p/original/", "image.tmdb.org/t/p/w500/");
    (url.len() <= 256).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::Link as Page;

    const SERVER: &str = "https://jellyfin.example.com:8920/jf";
    const COVER: &str = "https://image.tmdb.org/t/p/w500/a.jpg";

    fn item(kind: Kind) -> Item {
        let page = |url: &str| Page {
            name: "x".into(),
            url: url.into(),
        };
        Item {
            name: "Pilot".into(),
            kind,
            series_name: "The Show".into(),
            season_name: "Season 1".into(),
            parent_index_number: Some(1),
            index_number: Some(4),
            artists: vec!["Somebody".into()],
            album: "Record".into(),
            channel_name: "News".into(),
            production_year: Some(1968),
            genres: vec!["Drama".into()],
            external_urls: vec![
                page("https://jellyfin.example.com/x"),
                page("https://www.imdb.com/title/tt1"),
            ],
            ..Item::default()
        }
    }

    fn now(item: &Item) -> Now<'_> {
        Now {
            item,
            source: None,
            position: 600.0,
            duration: 3600.0,
            paused: false,
            cover: Some(COVER),
            libraries: None,
            server: SERVER,
            clock: 1_000_000,
        }
    }

    #[test]
    fn every_kind_has_its_own_look() {
        let cfg = Discord::default();
        for (kind, verb, details, state, end) in [
            (Kind::Movie, Verb::Watching, "Pilot (1968)", "Drama", true),
            (
                Kind::Episode,
                Verb::Watching,
                "The Show",
                "S1 E4 · Pilot",
                true,
            ),
            (Kind::Audio, Verb::Listening, "Pilot", "Somebody", true),
            (Kind::Program, Verb::Watching, "Pilot", "News", false),
        ] {
            let i = item(kind);
            let a = compose(&cfg, &now(&i)).unwrap();
            assert_eq!((a.verb, &*a.details, &*a.state), (verb, details, state));
            assert_eq!(a.start, Some(999_400));
            assert_eq!(a.end, end.then_some(1_003_000));
            assert_eq!((&*a.large, &*a.small), (COVER, LOGO));
        }
        let i = item(Kind::Movie);
        let paused = Now {
            paused: true,
            ..now(&i)
        };
        let a = compose(&cfg, &paused).unwrap();
        assert_eq!((&*a.state, a.start, a.end), ("Paused · Drama", None, None));
    }

    #[test]
    fn placeholders_leave_no_gaps() {
        let facts = Facts::from([("title", "A".into()), ("year", "1968".into())]);
        for (text, want) in [
            ("{title}[ ({year})]", "A (1968)"),
            ("{title}[ ({genre})]", "A"),
            ("[{paused}][ · {year}]", "1968"),
            ("{genre} · {title} – ", "A"),
            ("{title", "{title"),
            ("a [b", "a [b"),
            ("{nonsense}", ""),
            ("Just text!", "Just text!"),
        ] {
            assert_eq!(fill(text, &facts), want, "{text}");
        }
        assert_eq!(unknown("{title} {foo}"), Some("foo"));
        assert_eq!(unknown("{title} {"), None);
        for name in BUILT_IN_TEMPLATES {
            for l in &built_in(name).looks {
                for t in [&l.first, &l.second, &l.large_text, &l.small_text] {
                    assert_eq!(unknown(t), None, "{t}");
                }
            }
        }
    }

    #[test]
    fn texts_have_the_length_discord_takes() {
        assert_eq!(fit("M".into(), 128), "“M”");
        assert_eq!(fit(String::new(), 128), "");
        let long = fit("🎬".repeat(100), 128);
        assert!(long.encode_utf16().count() <= 128 && long.ends_with('…'));
    }

    /// Whatever the server and the user put in, none of it gets out.
    #[test]
    fn nothing_private_gets_out() {
        let mut i = item(Kind::Movie);
        i.genres = vec!["on jellyfin.example.com".into()];
        i.official_rating = r"D:\films\secret".into();
        let mut cfg = Discord::default();
        let mut t = built_in(DETAILED);
        t.looks[0].name = "http://192.168.1.2:8096".into();
        t.looks[0].large_text = r"C:\Users\me\film.mkv".into();
        t.looks[0].small =
            Picture::Own("https://jellyfin.example.com/Items/1/Images/Primary".into());
        t.looks[0].buttons = vec![
            Button {
                label: "Info".into(),
                link: Link::Info,
            },
            Button {
                label: "Mine".into(),
                link: Link::Own("https://jellyfin.example.com/web?api_key=abc".into()),
            },
        ];
        cfg.keep(t);
        let mut n = now(&i);
        n.cover = Some("https://jellyfin.example.com/Items/1/Images/Primary?tag=1");
        let a = compose(&cfg, &n).unwrap();
        let text = a.to_json().to_string();
        for private in [
            "example.com",
            "192.168",
            "films",
            "Users",
            "api_key",
            "jellyfin",
        ] {
            assert!(!text.contains(private), "{private} in {text}");
        }
        assert_eq!(a.large, LOGO);
        let imdb = "https://www.imdb.com/title/tt1".to_owned();
        assert_eq!(a.buttons, [("Info".to_owned(), imdb)]);
        // A file nobody identified.
        i.name = r"\\nas\films\x.mkv".into();
        i.genres.clear();
        i.production_year = None;
        cfg.template = STANDARD.into();
        assert_eq!(compose(&cfg, &now(&i)).unwrap().details, "A movie");
    }

    #[test]
    fn hides_what_the_user_wants_hidden() {
        let i = item(Kind::Episode);
        let mut cfg = Discord {
            template: DETAILED.into(),
            ..Discord::default()
        };
        cfg.privacy.hidden = FIELDS.iter().map(|f| f.0).collect();
        let json = compose(&cfg, &now(&i)).unwrap().to_json().to_string();
        for word in [
            "Pilot",
            "Show",
            "S1",
            "Season",
            "1968",
            "tmdb",
            "imdb",
            "timestamps",
        ] {
            assert!(!json.contains(word), "{word} in {json}");
        }

        cfg.privacy = Privacy::default();
        cfg.privacy.share[Media::Episode as usize] = Share::Kind;
        let a = compose(&cfg, &now(&i)).unwrap();
        let json = a.to_json().to_string();
        assert_eq!((&*a.details, a.start), ("A series", None));
        assert!(!json.contains("Show") && !json.contains("tmdb"));
        cfg.privacy.share[Media::Episode as usize] = Share::Nothing;
        assert!(compose(&cfg, &now(&i)).is_none());
        let film = item(Kind::Movie);
        assert_eq!(level(&cfg, &now(&film)), Level::Full);

        // Private libraries count as long as nobody knows better.
        cfg.privacy.libraries.insert("secret".into());
        let mut n = now(&film);
        assert_eq!(level(&cfg, &n), Level::Vague);
        let (open, secret) = (["films".to_owned()], ["secret".to_owned()]);
        n.libraries = Some(&open);
        assert_eq!(level(&cfg, &n), Level::Full);
        n.libraries = Some(&secret);
        assert_eq!(level(&cfg, &n), Level::Vague);
        n.libraries = Some(&open);
        n.paused = true;
        cfg.privacy.while_paused = false;
        assert_eq!(level(&cfg, &n), Level::Nothing);
        n.paused = false;
        cfg.hush = true;
        assert_eq!(level(&cfg, &n), Level::Nothing);
    }

    #[test]
    fn knows_ratings_for_adults() {
        for r in ["FSK-18", "DE-18", "R18+", "NC-17", "X", "US-XXX", "18"] {
            assert!(is_adult(r), "{r}");
        }
        for r in ["", "PG-13", "FSK-16", "TV-MA", "R", "TV-14"] {
            assert!(!is_adult(r), "{r}");
        }
    }

    #[test]
    fn templates_survive_saving() {
        let mut cfg = Discord::default();
        let mut t = cfg.current();
        t.looks[2].first = "♪ {title}".into();
        t.looks[1].buttons.push(Button {
            label: "Trailer".into(),
            link: Link::Trailer,
        });
        t.looks[0].large = Picture::Own("poster".into());
        cfg.keep(t);
        assert_eq!(cfg.template, "My template");
        assert!(!cfg.is_built_in());
        // The built-in one is still as it was, and a second copy gets another name.
        assert_eq!(built_in(STANDARD).looks[2].first, "{title}");
        cfg.template = STANDARD.into();
        cfg.keep(built_in(STANDARD));
        assert_eq!(cfg.template, "My template 2");
        cfg.hush = true;
        let json = serde_json::to_string(&cfg).unwrap();
        let mut back: Discord = serde_json::from_str(&json).unwrap();
        assert!(!back.hush, "only until the app ends");
        back.hush = true;
        assert_eq!(back, cfg);
    }

    #[test]
    fn small_steps_of_the_clock_are_no_change() {
        let i = item(Kind::Movie);
        let cfg = Discord::default();
        let a = compose(&cfg, &now(&i)).unwrap();
        let mut n = now(&i);
        n.clock += 61;
        n.position += 60.0;
        assert!(compose(&cfg, &n).unwrap() == a, "still playing");
        n.position += 30.0;
        assert!(compose(&cfg, &n).unwrap() != a, "jumped");
    }

    #[test]
    fn covers_only_come_from_known_places() {
        let found = [
            "https://jellyfin.example.com/a.jpg".to_owned(),
            "https://image.tmdb.org/t/p/original/a.jpg".to_owned(),
        ];
        assert_eq!(public_cover(&found).as_deref(), Some(COVER));
        assert_eq!(public_cover(&found[..1]), None);
    }
}
