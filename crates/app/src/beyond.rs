//! The part of the search that looks beyond the server: Seerr, and the public catalogue for those
//! who allowed it. Every source answers when it can, one that fails leaves the others, and a new
//! term closes the connections of the one before.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gstream_api::Error;
use gstream_api::discover::{self, Seerr, Title};
use gstream_api::taste::plain;

use crate::discover::merge;
use crate::i18n::mark;
use crate::task::{Load, Rt};

/// Longer than for the server itself: these are other people's services, and half a word is no use
/// to them.
const PAUSE: Duration = Duration::from_millis(450);
const REMEMBER: usize = 12;
const FRESH: Duration = Duration::from_secs(300);
/// Shorter terms match everything.
const SHORTEST: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Seerr,
    Films,
    Shows,
}

const SOURCES: [Source; 3] = [Source::Seerr, Source::Films, Source::Shows];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Asking,
    Answered,
    SignedOut,
    Failed,
}

type Answers = [Option<Result<Vec<Title>, State>>; SOURCES.len()];

/// Who may be asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Allowed {
    pub seerr: Option<Seerr>,
    /// Address of the public catalogue.
    pub catalogue: Option<String>,
}

impl Allowed {
    fn has(&self, source: Source) -> bool {
        match source {
            Source::Seerr => self.seerr.is_some(),
            Source::Films | Source::Shows => self.catalogue.is_some(),
        }
    }

    fn any(&self) -> bool {
        SOURCES.into_iter().any(|s| self.has(s))
    }
}

#[derive(Default)]
pub struct Beyond {
    term: String,
    allowed: Allowed,
    typed: Option<Instant>,
    started: bool,
    requests: [Load<Vec<Title>>; SOURCES.len()],
    answers: Answers,
    recent: VecDeque<(String, Instant, Answers)>,
    /// Everything that arrived, each title once.
    pub titles: Vec<Title>,
    /// Goes up whenever `titles` changed.
    pub version: u64,
}

impl Beyond {
    /// Call once per frame. Returns when to call again even if nothing happens.
    pub fn update(
        &mut self,
        rt: &Rt,
        term: &str,
        allowed: Allowed,
        now: Instant,
    ) -> Option<Duration> {
        let term = term.trim().to_lowercase();
        if term != self.term || allowed != self.allowed {
            if allowed != self.allowed {
                // Signed in, signed out or changed one's mind: old answers are about something else.
                self.recent.clear();
            }
            self.change(term, allowed, now);
        }
        if self.term.chars().count() < SHORTEST || !self.allowed.any() {
            return None;
        }
        if !self.started {
            let passed = now.saturating_duration_since(self.typed?);
            if passed < PAUSE {
                return Some(PAUSE - passed);
            }
            self.started = true;
            for (source, request) in SOURCES.into_iter().zip(&mut self.requests) {
                *request = ask(rt, &self.allowed, source, &self.term);
            }
        }
        self.collect(now);
        None
    }

    fn change(&mut self, term: String, allowed: Allowed, now: Instant) {
        self.requests = Default::default();
        self.answers = Default::default();
        self.titles.clear();
        self.version += 1;
        (self.term, self.allowed) = (term, allowed);
        (self.typed, self.started) = (Some(now), false);
        self.recent
            .retain(|(_, at, _)| now.saturating_duration_since(*at) < FRESH);
        if let Some((_, _, a)) = self.recent.iter().find(|(t, ..)| *t == self.term) {
            self.answers.clone_from(a);
            self.started = true;
            self.sort();
        }
    }

    fn collect(&mut self, now: Instant) {
        let mut arrived = false;
        for (request, answer) in self.requests.iter_mut().zip(&mut self.answers) {
            let Some(done) = request.take() else {
                continue;
            };
            arrived = true;
            *answer = Some(done.map_err(|e| {
                log::warn!("a source beyond the server didn't answer: {e}");
                match e {
                    Error::Unauthorized => State::SignedOut,
                    _ => State::Failed,
                }
            }));
        }
        if !arrived {
            return;
        }
        self.sort();
        // Failures are tried again the next time.
        if !self.busy() && self.answers.iter().flatten().all(Result::is_ok) {
            self.recent.truncate(REMEMBER - 1);
            self.recent
                .push_front((self.term.clone(), now, self.answers.clone()));
        }
    }

    fn sort(&mut self) {
        let lists = self.answers.iter().flatten().flatten().cloned();
        self.titles = merge(lists);
        // The catalogue also answers with what only sounds a little like it.
        self.titles.sort_by_key(|t| relevance(&t.name, &self.term));
        self.version += 1;
    }

    pub fn busy(&self) -> bool {
        self.sources().iter().any(|(_, s, _)| *s == State::Asking)
    }

    /// Asks the sources that failed again.
    pub fn retry(&mut self, rt: &Rt) {
        for (n, source) in SOURCES.into_iter().enumerate() {
            if matches!(self.answers[n], Some(Err(_))) {
                self.answers[n] = None;
                self.requests[n] = ask(rt, &self.allowed, source, &self.term);
            }
        }
    }

    /// How many titles a source answered with, before the same ones of others are put together.
    fn count(&self, source: Source) -> usize {
        match &self.answers[source as usize] {
            Some(Ok(list)) => list.len(),
            _ => 0,
        }
    }

    /// The sources that take part, by the name people know, how far each is and how much it found.
    pub fn sources(&self) -> Vec<(&'static str, State, usize)> {
        if self.term.chars().count() < SHORTEST {
            return Vec::new();
        }
        let state = |source: Source| {
            self.allowed
                .has(source)
                .then(|| match &self.answers[source as usize] {
                    None => State::Asking,
                    Some(Ok(_)) => State::Answered,
                    Some(Err(s)) => *s,
                })
        };
        let public = [state(Source::Films), state(Source::Shows)];
        let public = public.into_iter().flatten().max_by_key(|s| match s {
            State::Answered => 0,
            State::Asking => 1,
            _ => 2,
        });
        [
            (
                mark("Seerr"),
                state(Source::Seerr),
                self.count(Source::Seerr),
            ),
            (
                mark("Public catalogue"),
                public,
                self.count(Source::Films) + self.count(Source::Shows),
            ),
        ]
        .into_iter()
        .filter_map(|(name, s, count)| Some((name, s?, count)))
        .collect()
    }
}

/// 0 is exactly what was typed, 3 has nothing of it in its name, for example a translated title.
fn relevance(name: &str, term: &str) -> u8 {
    let (name, term) = (plain(name), plain(term));
    if name == term {
        0
    } else if name.starts_with(&term) {
        1
    } else if term.split(' ').all(|w| name.contains(w)) {
        2
    } else {
        3
    }
}

fn ask(rt: &Rt, allowed: &Allowed, source: Source, term: &str) -> Load<Vec<Title>> {
    let term = term.to_owned();
    match (source, allowed.seerr.clone(), allowed.catalogue.clone()) {
        (Source::Seerr, Some(s), _) => rt.fetch(async move { s.search(&term).await }),
        (Source::Films, _, Some(at)) => {
            rt.fetch(async move { discover::search(&at, &term, false).await })
        }
        (Source::Shows, _, Some(at)) => {
            rt.fetch(async move { discover::search(&at, &term, true).await })
        }
        _ => Load::Idle,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// Answers like Seerr and the catalogue at once. `slow` holds back what contains it.
    fn server(rt: &Rt, slow: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let base = rt
            .finish(async move {
                let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let base = format!("http://{}", l.local_addr().unwrap());
                tokio::spawn(async move {
                    while let Ok((mut s, _)) = l.accept().await {
                        let log = log.clone();
                        tokio::spawn(async move {
                            let mut buf = vec![0; 8192];
                            let n = s.read(&mut buf).await.unwrap_or(0);
                            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                            let line = head.lines().next().unwrap_or_default().to_owned();
                            log.lock().unwrap().push(line.clone());
                            if !slow.is_empty() && line.contains(slow) {
                                tokio::select! {
                                    () = tokio::time::sleep(Duration::from_secs(5)) => {}
                                    _ = s.read(&mut buf) => {
                                        log.lock().unwrap().push(format!("dropped {line}"));
                                        return;
                                    }
                                }
                            }
                            let (status, body) = if line.contains("/api/v1/search") {
                                (
                                    "200 OK",
                                    r#"{"results":[{"id":7,"mediaType":"movie","title":"Dune","releaseDate":"2021-01-01","mediaInfo":{"status":2}}]}"#,
                                )
                            } else if line.contains("/movie/") {
                                (
                                    "200 OK",
                                    r#"{"metas":[{"id":"tt1","name":"Dune","releaseInfo":"2021"},{"id":"tt2","name":"Dune Drifter","releaseInfo":"2020"}]}"#,
                                )
                            } else {
                                ("503 Service Unavailable", "")
                            };
                            let msg = format!(
                                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = s.write_all(msg.as_bytes()).await;
                        });
                    }
                });
                base
            })
            .unwrap();
        (base, seen)
    }

    fn all(base: &str) -> Allowed {
        Allowed {
            seerr: Some(Seerr::resume(base, "connect.sid=x")),
            catalogue: Some(base.to_owned()),
        }
    }

    fn frames(b: &mut Beyond, rt: &Rt, term: &str, allowed: &Allowed, millis: u64) {
        let end = Instant::now() + Duration::from_millis(millis);
        while Instant::now() < end {
            b.update(rt, term, allowed.clone(), Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn setup() -> Rt {
        Rt::new(eframe::egui::Context::default()).unwrap()
    }

    #[test]
    fn sources_add_up_and_one_that_fails_leaves_the_others() {
        let rt = setup();
        let (base, seen) = server(&rt, "");
        let mut b = Beyond::default();
        frames(&mut b, &rt, "dune", &all(&base), 900);
        let names: Vec<&str> = b.titles.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Dune", "Dune Drifter"]);
        // Who knows it stays known when the same titles are put together.
        let origins: Vec<(bool, bool)> = (b.titles.iter())
            .map(|t| (t.origin.seerr, t.origin.catalogue))
            .collect();
        assert_eq!(origins, [(true, true), (false, true)]);
        // One entry with what both know.
        assert_eq!(
            (b.titles[0].tmdb, b.titles[0].imdb.as_deref()),
            (Some(7), Some("tt1"))
        );
        assert_eq!(
            b.sources(),
            [
                ("Seerr", State::Answered, 1),
                ("Public catalogue", State::Failed, 2)
            ]
        );
        assert_eq!(seen.lock().unwrap().len(), 3);
        b.retry(&rt);
        frames(&mut b, &rt, "dune", &all(&base), 300);
        // Only the one that failed was asked again.
        assert_eq!(seen.lock().unwrap().len(), 4);
    }

    #[test]
    fn what_was_typed_comes_before_what_only_sounds_like_it() {
        let mut names = ["Puss in Boots", "The Last Wish", "Wish Dragon", "Wish"];
        names.sort_by_key(|n| relevance(n, "wish"));
        assert_eq!(
            names,
            ["Wish", "Wish Dragon", "The Last Wish", "Puss in Boots"]
        );
    }

    #[test]
    fn a_slow_source_holds_nobody_back_and_is_dropped_with_its_term() {
        let rt = setup();
        let (base, seen) = server(&rt, "/api/v1/search");
        let mut b = Beyond::default();
        frames(&mut b, &rt, "dune", &all(&base), 800);
        assert!(b.busy());
        assert_eq!(b.titles.len(), 2);
        frames(&mut b, &rt, "du", &all(&base), 100);
        assert!(b.titles.is_empty());
        std::thread::sleep(Duration::from_millis(100));
        let seen = seen.lock().unwrap();
        assert!(seen.iter().any(|l| l.starts_with("dropped")), "{seen:?}");
    }

    #[test]
    fn nobody_is_asked_without_consent_or_for_single_letters() {
        let rt = setup();
        let (base, seen) = server(&rt, "");
        let mut b = Beyond::default();
        frames(&mut b, &rt, "dune", &Allowed::default(), 550);
        frames(&mut b, &rt, "d", &all(&base), 550);
        assert!(seen.lock().unwrap().is_empty());
        assert!(b.sources().is_empty() && b.titles.is_empty());
        // Typing fast asks for the last term only, and going back asks for nothing.
        let films = Allowed {
            seerr: None,
            catalogue: Some(base),
        };
        for n in 2..=4 {
            frames(&mut b, &rt, &"dune"[..n], &films, 60);
        }
        frames(&mut b, &rt, "dune", &films, 700);
        let seen = seen.lock().unwrap();
        assert!(
            seen.iter().all(|l| l.contains("search=dune.json")),
            "{seen:?}"
        );
        assert!(seen.iter().all(|l| !l.contains("/api/")));
    }
}
