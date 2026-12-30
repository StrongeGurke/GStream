//! What was asked for in Seerr. One place for all buttons, so that nothing is asked for twice and
//! the answer arrives wherever somebody is by then. No drawing.

use gstream_api::discover::{Availability, Seerr, Title};

use crate::discover::Reach;
use crate::task::{Load, Rt};

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Asking,
    Asked(Availability),
    /// Why it didn't work, in the user's language. It can be tried again.
    Failed(String),
}

impl Stage {
    /// What a card says about it, `None` if it doesn't change anything.
    pub fn reach(&self) -> Option<Reach> {
        Some(match self {
            Self::Asking => Reach::Requested,
            Self::Asked(Availability::Processing) => Reach::Processing,
            Self::Asked(_) => Reach::Requested,
            Self::Failed(_) => return None,
        })
    }
}

struct Wish {
    key: String,
    series: bool,
    tmdb: u64,
    name: String,
    stage: Stage,
    answer: Load<Availability>,
}

/// Names a request for the island.
pub fn key(t: &Title) -> String {
    let kind = if t.series { "series" } else { "movie" };
    format!("request {kind} {}", t.tmdb.unwrap_or_default())
}

/// For one account on one server.
#[derive(Default)]
pub struct Asked {
    wishes: Vec<Wish>,
}

impl Asked {
    pub fn about(&self, t: &Title) -> Option<&Stage> {
        let tmdb = t.tmdb?;
        let mine = |w: &&Wish| (w.series, w.tmdb) == (t.series, tmdb);
        self.wishes.iter().find(mine).map(|w| &w.stage)
    }

    /// False if this was asked for already, or can't be.
    pub fn ask(&mut self, rt: &Rt, seerr: Seerr, t: &Title) -> bool {
        let Some(tmdb) = t.tmdb else {
            return false;
        };
        if matches!(self.about(t), Some(Stage::Asking | Stage::Asked(_))) {
            return false;
        }
        let series = t.series;
        self.wishes.retain(|w| (w.series, w.tmdb) != (series, tmdb));
        self.wishes.push(Wish {
            key: key(t),
            series,
            tmdb,
            name: t.name.clone(),
            stage: Stage::Asking,
            // It arrives even if nobody waits for it any more.
            answer: rt.load(async move { seerr.ask_for(tmdb, series).await }),
        });
        true
    }

    /// Call once per frame. Returns what was answered: the key, the name, and why it
    /// failed if it did.
    pub fn poll(&mut self) -> Vec<(String, String, Result<(), String>)> {
        let mut news = Vec::new();
        for w in &mut self.wishes {
            let Some(done) = w.answer.take() else {
                continue;
            };
            w.stage = match done {
                Ok(how) => Stage::Asked(how),
                Err(e) => Stage::Failed(why(&e)),
            };
            let result = match &w.stage {
                Stage::Failed(why) => Err(why.clone()),
                _ => Ok(()),
            };
            news.push((w.key.clone(), w.name.clone(), result));
        }
        news
    }
}

/// `Forbidden` means something else here than on the Jellyfin server.
fn why(e: &gstream_api::Error) -> String {
    use crate::i18n::tr;
    match e {
        gstream_api::Error::Forbidden => {
            tr("Seerr doesn't allow you this request. It may be over your limit.").into()
        }
        gstream_api::Error::Unauthorized => {
            tr("Your sign-in to Seerr has ended. Sign in again to keep requesting.").into()
        }
        gstream_api::Error::Unreachable | gstream_api::Error::Timeout => {
            tr("Seerr doesn't answer right now.").into()
        }
        e => crate::i18n::error(e),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// Answers every request the same and counts them.
    fn server(rt: &Rt, answer: &'static str) -> (Seerr, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let base = rt
            .finish(async move {
                let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let base = format!("http://{}", l.local_addr().unwrap());
                tokio::spawn(async move {
                    while let Ok((mut s, _)) = l.accept().await {
                        let mut buf = vec![0; 8192];
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        assert!(buf[..n].starts_with(b"POST /api/v1/request "));
                        count.fetch_add(1, Ordering::Relaxed);
                        let _ = s.write_all(answer.as_bytes()).await;
                    }
                });
                base
            })
            .unwrap();
        (Seerr::resume(&base, "connect.sid=x"), seen)
    }

    fn film() -> Title {
        Title {
            name: "Film".into(),
            tmdb: Some(7),
            ..Default::default()
        }
    }

    fn wait(a: &mut Asked) -> Vec<(String, String, Result<(), String>)> {
        for _ in 0..200 {
            let news = a.poll();
            if !news.is_empty() {
                return news;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer");
    }

    #[test]
    fn asks_once_however_often_somebody_clicks() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let (seerr, count) = server(
            &rt,
            "HTTP/1.1 201 Created\r\nContent-Length: 29\r\nConnection: close\r\n\r\n{\"id\":1,\"media\":{\"status\":3}}",
        );
        let mut a = Asked::default();
        assert!(a.about(&film()).is_none());
        assert!(a.ask(&rt, seerr.clone(), &film()));
        assert!(!a.ask(&rt, seerr.clone(), &film()));
        assert_eq!(a.about(&film()), Some(&Stage::Asking));
        assert_eq!(wait(&mut a), [(key(&film()), "Film".to_owned(), Ok(()))]);
        assert!(!a.ask(&rt, seerr.clone(), &film()));
        assert_eq!(count.load(Ordering::Relaxed), 1);
        assert!(matches!(a.about(&film()), Some(Stage::Asked(_))));
        // The series with the same number is something else.
        let series = Title {
            series: true,
            ..film()
        };
        assert!(a.about(&series).is_none());
        assert!(!a.ask(&rt, seerr, &Title::default()));
    }

    #[test]
    fn somebody_elses_request_is_as_good_and_a_refusal_can_be_repeated() {
        let rt = Rt::new(eframe::egui::Context::default()).unwrap();
        let (seerr, _) = server(
            &rt,
            "HTTP/1.1 409 Conflict\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let mut a = Asked::default();
        a.ask(&rt, seerr, &film());
        assert_eq!(wait(&mut a)[0].2, Ok(()));

        let (seerr, count) = server(
            &rt,
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        let mut a = Asked::default();
        a.ask(&rt, seerr.clone(), &film());
        assert!(wait(&mut a)[0].2.is_err());
        assert_eq!(a.about(&film()).unwrap().reach(), None);
        assert!(a.ask(&rt, seerr, &film()));
        wait(&mut a);
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }
}
