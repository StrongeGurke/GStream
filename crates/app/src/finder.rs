//! Search without the screen: when to ask, what to ask first, and what to show meanwhile.
//!
//! Films and shows are asked for first and on their own. Everything else follows once they have
//! arrived, so slow extras never delay what people look for most. A new term drops the running
//! requests, which closes their connections.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gstream_api::models::Item;
use gstream_api::{Client, Error, ItemQuery};

use crate::task::{Load, Rt};

/// Enough to skip the letters in the middle of a word, too short to be felt.
const PAUSE: Duration = Duration::from_millis(110);
/// One letter matches nearly everything and is usually followed by another.
const PAUSE_SHORT: Duration = Duration::from_millis(260);
/// Extras start this long after the main request, even if it's still on its way.
const HEAD_START: Duration = Duration::from_millis(250);
/// Answers of recent terms, for going back and forth between them.
const REMEMBER: usize = 12;
const FRESH: Duration = Duration::from_secs(120);

/// Requests in the order they are sent.
const PARTS: usize = 6;
const LIMITS: [usize; PARTS] = [60, 24, 60, 20, 20, 60];

type Answers = [Option<Vec<Item>>; PARTS];

#[derive(Default)]
pub struct Finder {
    term: String,
    typed: Option<Instant>,
    started: Option<Instant>,
    requests: [Load<Vec<Item>>; PARTS],
    answers: Answers,
    recent: VecDeque<(String, Instant, Answers)>,
    pub error: Option<Error>,
    /// Goes up whenever `items` would return something else.
    pub version: u64,
    preview: Vec<Item>,
    pub timing: Timing,
}

/// Measured from the last key press.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    pub first: Option<Duration>,
    pub complete: Option<Duration>,
}

impl Finder {
    /// Call once per frame. Returns when to call again even if nothing happens.
    pub fn update(
        &mut self,
        client: &Client,
        rt: &Rt,
        term: &str,
        now: Instant,
    ) -> Option<Duration> {
        let term = term.trim();
        if term != self.term {
            self.change(term, now);
        }
        if term.is_empty() || self.error.is_some() {
            return None;
        }
        let typed = self.typed?;
        if self.started.is_none() {
            let pause = if term.chars().count() == 1 {
                PAUSE_SHORT
            } else {
                PAUSE
            };
            let passed = now.saturating_duration_since(typed);
            if passed < pause {
                return Some(pause - passed);
            }
            self.started = Some(now);
            self.requests[0] = ask(client, rt, term, 0);
        }
        self.collect(now, typed);
        // --- Extras ---
        let begun = now.saturating_duration_since(self.started?);
        let wait = self.requests[1].is_idle() && self.answers[1].is_none();
        if wait && self.error.is_none() {
            if self.answers[0].is_none() && begun < HEAD_START {
                return Some(HEAD_START - begun);
            }
            for (part, request) in self.requests.iter_mut().enumerate().skip(1) {
                *request = ask(client, rt, term, part);
            }
        }
        None
    }

    fn change(&mut self, term: &str, now: Instant) {
        // Known titles that still match appear at once, until the server has answered.
        let known: Vec<Item> = self.items().cloned().collect();
        self.requests = Default::default();
        self.answers = Default::default();
        self.error = None;
        self.started = None;
        self.typed = Some(now);
        self.timing = Timing::default();
        self.version += 1;
        term.clone_into(&mut self.term);
        self.preview.clear();
        if term.is_empty() {
            return;
        }
        self.recent
            .retain(|(_, at, _)| now.saturating_duration_since(*at) < FRESH);
        if let Some((_, _, a)) = self.recent.iter().find(|(t, ..)| same(t, term)) {
            self.answers.clone_from(a);
            self.started = Some(now);
            self.timing = Timing {
                first: Some(Duration::ZERO),
                complete: Some(Duration::ZERO),
            };
            return;
        }
        let word = term.to_lowercase();
        self.preview = known;
        self.preview
            .retain(|i| i.name.to_lowercase().contains(&word));
        if !self.preview.is_empty() {
            self.timing.first = Some(Duration::ZERO);
        }
    }

    fn collect(&mut self, now: Instant, typed: Instant) {
        let mut arrived = false;
        for (part, request) in self.requests.iter_mut().enumerate() {
            match request.take() {
                Some(Ok(items)) => {
                    arrived = true;
                    self.answers[part] = Some(items);
                }
                // Only the main search may fail the page; the rest is a bonus.
                Some(Err(e)) if part == 0 => self.error = Some(e),
                Some(Err(e)) => {
                    log::warn!("partial search result: {e}");
                    self.answers[part] = Some(Vec::new());
                    arrived = true;
                }
                None => {}
            }
        }
        if !arrived {
            return;
        }
        self.version += 1;
        let passed = now.saturating_duration_since(typed);
        if self.answers.iter().flatten().any(|a| !a.is_empty()) {
            self.timing.first.get_or_insert(passed);
        }
        if self.answers.iter().all(Option::is_some) {
            self.timing.complete = Some(passed);
            // The term itself is private.
            log::debug!("search: {:?}", self.timing);
            self.recent.retain(|(t, ..)| !same(t, &self.term));
            self.recent.truncate(REMEMBER - 1);
            self.recent
                .push_front((self.term.clone(), now, self.answers.clone()));
        }
    }

    pub fn retry(&mut self) {
        self.error = None;
        self.started = None;
    }

    /// More may still arrive.
    pub fn busy(&self) -> bool {
        !self.term.is_empty() && self.error.is_none() && self.answers.iter().any(Option::is_none)
    }

    /// What is known by now, without duplicates between a preview and the real answers.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        let preview = self
            .preview
            .iter()
            .filter(|i| self.answers[part_of(i)].is_none());
        self.answers.iter().flatten().flatten().chain(preview)
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Which request brings items like this one.
fn part_of(item: &Item) -> usize {
    use gstream_api::models::Kind::*;
    match item.kind {
        Movie | Series => 0,
        Episode => 1,
        MusicAlbum | Audio => 2,
        Person => 3,
        MusicArtist => 4,
        _ => 5,
    }
}

fn ask(client: &Client, rt: &Rt, term: &str, part: usize) -> Load<Vec<Item>> {
    let (client, term) = (client.clone(), term.to_owned());
    let kinds = match part {
        0 => "Movie,Series",
        1 => "Episode",
        2 => "MusicAlbum,Audio",
        3 => return rt.fetch(async move { client.search_people(&term).await }),
        4 => return rt.fetch(async move { client.search_artists(&term).await }),
        _ => "BoxSet,Video,MusicVideo,Playlist,TvChannel,Book,AudioBook,Photo,PhotoAlbum",
    };
    let q = ItemQuery {
        search: term,
        kinds,
        limit: LIMITS[part],
        fields: "PrimaryImageAspectRatio,ProviderIds",
        count: false,
        ..Default::default()
    };
    rt.fetch(async move { Ok(client.items(&q).await?.items) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Debug, PartialEq)]
    enum Seen {
        Asked(String, usize),
        /// The client hung up before the answer was ready.
        Dropped(String, usize),
    }

    /// Answers searches after `delay(part)` with one title that names term and part.
    fn server(rt: &Rt, delay: fn(usize) -> u64) -> (Client, Arc<Mutex<Vec<Seen>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let base = rt
            .finish(async move {
                let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let base = format!("http://{}", l.local_addr().unwrap());
                tokio::spawn(async move {
                    while let Ok((s, _)) = l.accept().await {
                        tokio::spawn(answer(s, delay, log.clone()));
                    }
                });
                base
            })
            .unwrap();
        let device = gstream_api::DeviceInfo {
            name: "t".into(),
            id: "t".into(),
            version: "0",
        };
        let client = Client::new(&base, device).unwrap().with_session("t", "u");
        (client, seen)
    }

    async fn answer(
        mut s: tokio::net::TcpStream,
        delay: fn(usize) -> u64,
        log: Arc<Mutex<Vec<Seen>>>,
    ) {
        let mut buf = vec![0; 8192];
        loop {
            let n = s.read(&mut buf).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let line = head.lines().next().unwrap_or_default();
            let term: String = line
                .split("searchTerm=")
                .nth(1)
                .unwrap_or_default()
                .chars()
                .take_while(|c| *c != '&' && *c != ' ')
                .collect();
            let (part, kind) = match line {
                l if l.contains("/Persons") => (3, "Person"),
                l if l.contains("/Artists") => (4, "MusicArtist"),
                l if l.contains("Movie%2CSeries") => (0, "Movie"),
                l if l.contains("Episode") => (1, "Episode"),
                l if l.contains("MusicAlbum") => (2, "Audio"),
                _ => (5, "BoxSet"),
            };
            log.lock().unwrap().push(Seen::Asked(term.clone(), part));
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(delay(part))) => {}
                _ = s.read(&mut buf) => {
                    log.lock().unwrap().push(Seen::Dropped(term, part));
                    return;
                }
            }
            let body = format!(
                r#"{{"Items":[{{"Id":"{term}{part}","Name":"{term} {part}","Type":"{kind}"}}]}}"#
            );
            let msg = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            if s.write_all(msg.as_bytes()).await.is_err() {
                return;
            }
        }
    }

    fn setup() -> Rt {
        Rt::new(eframe::egui::Context::default()).unwrap()
    }

    /// Runs frames for a while and returns the names shown at the end.
    fn frames(f: &mut Finder, c: &Client, rt: &Rt, term: &str, millis: u64) -> Vec<String> {
        let end = Instant::now() + Duration::from_millis(millis);
        while Instant::now() < end {
            f.update(c, rt, term, Instant::now());
            for i in f.items() {
                let name = i.name.to_lowercase();
                assert!(name.contains(&term.to_lowercase()), "{name} for {term}");
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        f.items().map(|i| i.name.clone()).collect()
    }

    #[test]
    fn slow_extras_dont_hold_back_films() {
        let rt = setup();
        let (c, seen) = server(&rt, |part| if part == 0 { 50 } else { 600 });
        let mut f = Finder::default();
        assert_eq!(frames(&mut f, &c, &rt, "dune", 450), ["dune 0"]);
        assert!(f.busy());
        let first = f.timing.first.unwrap();
        assert!(first < Duration::from_millis(330), "{first:?}");
        assert_eq!(frames(&mut f, &c, &rt, "dune", 600).len(), PARTS);
        assert!(!f.busy());
        // Nothing is asked for twice.
        assert_eq!(seen.lock().unwrap().len(), PARTS);
        println!("extras 600 ms, films 50 ms: {:?}", f.timing);
    }

    #[test]
    fn fast_typing_asks_once() {
        let rt = setup();
        let (c, seen) = server(&rt, |_| 20);
        let mut f = Finder::default();
        for n in 1..=6 {
            frames(&mut f, &c, &rt, &"matrix"[..n], 40);
        }
        assert_eq!(frames(&mut f, &c, &rt, "matrix", 500).len(), PARTS);
        let seen = seen.lock().unwrap();
        assert!(
            seen.iter()
                .all(|s| matches!(s, Seen::Asked(t, _) if t == "matrix")),
            "{seen:?}"
        );
        println!("typing 6 letters at 40 ms, server 20 ms: {:?}", f.timing);
    }

    #[test]
    fn new_terms_and_closing_cancel_requests() {
        let rt = setup();
        let (c, seen) = server(&rt, |_| 2000);
        let mut f = Finder::default();
        frames(&mut f, &c, &rt, "alien", 250);
        frames(&mut f, &c, &rt, "heat", 500);
        drop(f);
        std::thread::sleep(Duration::from_millis(150));
        let seen = seen.lock().unwrap();
        assert!(seen.contains(&Seen::Dropped("alien".into(), 0)), "{seen:?}");
        let count = |asked: bool| {
            seen.iter()
                .filter(|s| matches!(s, Seen::Asked(..)) == asked)
                .count()
        };
        // The main request of the first term, all six of the second, and not one left running.
        assert_eq!((count(true), count(false)), (7, 7), "{seen:?}");
    }

    #[test]
    fn going_back_is_instant_and_longer_terms_preview() {
        let rt = setup();
        let (c, seen) = server(&rt, |_| 60);
        let mut f = Finder::default();
        frames(&mut f, &c, &rt, "star", 700);
        // Known titles are filtered, wrong ones vanish at once.
        f.update(&c, &rt, "star 0", Instant::now());
        assert_eq!(f.items().count(), 1);
        assert_eq!(f.timing.first, Some(Duration::ZERO));
        let asked = seen.lock().unwrap().len();
        f.update(&c, &rt, "Star", Instant::now());
        assert_eq!((f.items().count(), f.busy()), (PARTS, false));
        assert_eq!(seen.lock().unwrap().len(), asked);
    }

    /// `cargo test -p gstream measures_search -- --ignored --nocapture`, against
    /// `scripts/test_server.py --many`.
    #[test]
    #[ignore = "needs scripts/test_server.py --many"]
    fn measures_search_on_a_real_server() {
        let rt = setup();
        let device = gstream_api::DeviceInfo {
            name: "t".into(),
            id: "search-test".into(),
            version: "0",
        };
        let guest = Client::new("http://127.0.0.1:8098", device).unwrap();
        let a = rt.finish(guest.login("direct", "test")).unwrap().unwrap();
        let c = guest.with_session(&a.access_token, &a.user.id);
        for term in ["river", "golden", "signal", "harbor", "night", "light"] {
            let mut f = Finder::default();
            let begin = Instant::now();
            while (f.busy() || f.version == 0) && begin.elapsed() < Duration::from_secs(5) {
                f.update(&c, &rt, term, Instant::now());
                std::thread::sleep(Duration::from_millis(2));
            }
            println!("{term:8} {:3} titles {:?}", f.items().count(), f.timing);
            assert!(f.timing.complete.is_some());
        }
    }
}
