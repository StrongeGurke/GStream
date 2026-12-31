//! Notifications of Windows, for what happens while GStream runs but isn't in front. There is no
//! service and nothing is scheduled: when GStream ends, so does this.
// The XML of Windows notifications and its registration have no part on Android.
#![cfg_attr(target_os = "android", allow(dead_code))]

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use gstream_api::Client;
use gstream_api::discover::{Availability, Title};
use gstream_api::models::Item;
#[cfg(not(target_os = "android"))]
use windows::Data::Xml::Dom::XmlDocument;
#[cfg(not(target_os = "android"))]
use windows::Foundation::TypedEventHandler;
#[cfg(not(target_os = "android"))]
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
#[cfg(not(target_os = "android"))]
use windows::core::HSTRING;

use super::calls::Call;
use crate::config::Config;
use crate::i18n::{tr, tr_count, tr_with};
use crate::task::{Load, Rt};

#[cfg(not(target_os = "android"))]
/// The name Windows files the notifications under.
const APP: &str = "StrongeGurke.GStream";
#[cfg(not(target_os = "android"))]
const KEY: &str = r"Software\Classes\AppUserModelId\StrongeGurke.GStream";

/// Seerr is asked this often while something is on its way. Requests take hours, not minutes.
const REQUESTS: Duration = Duration::from_secs(15 * 60);
/// Library scans come in bursts, and one message about all of them is enough.
const SCAN: Duration = Duration::from_secs(120);
const LIBRARY: Duration = Duration::from_secs(30 * 60);

#[cfg(not(target_os = "android"))]
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().filter(|c| !c.is_control()).take(200) {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            c => out.push(c),
        }
    }
    out
}

#[cfg(not(target_os = "android"))]
fn xml(title: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><audio silent=\"true\"/></toast>",
        escape(title),
        escape(body)
    )
}

#[cfg(not(target_os = "android"))]
/// Tells Windows the name and symbol, which it needs before it shows anything. Written when
/// somebody switches notifications on.
fn register() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let icon = crate::config::cache_dir().join("notification.png");
    if !icon.exists() {
        let _ = std::fs::create_dir_all(crate::config::cache_dir());
        let _ = std::fs::write(&icon, include_bytes!("../../../../assets/icon-256.png"));
    }
    [
        ("DisplayName", "GStream".to_owned()),
        ("IconUri", icon.display().to_string()),
    ]
    .into_iter()
    .all(|(name, value)| {
        let value = wide(&value);
        // SAFETY: NUL-terminated names, and the value is as long as stated.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(KEY).as_ptr(),
                wide(name).as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                size_of_val(&value[..]) as u32,
            )
        };
        rc == 0
    })
}

#[cfg(not(target_os = "android"))]
/// Takes the entry in the registry and everything in the notification center away.
pub fn forget() {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
    let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from(APP)));
    let key: Vec<u16> = KEY.encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
}

#[cfg(target_os = "android")]
pub fn forget() {
    crate::android::bridge::tell("notify.clear", "");
}

pub struct Toasts {
    tx: Sender<Call>,
    /// Notifications that were clicked.
    pub clicked: Receiver<Call>,
    registered: bool,
    asked: Option<Instant>,
    requests: Load<Vec<Title>>,
    /// When the library changed, and when that was last worth a message.
    changed: Option<Instant>,
    told: Option<Instant>,
    /// The newest titles, to tell what is new.
    known: Option<HashSet<String>>,
    latest: Load<Vec<Item>>,
    update: Option<String>,
}

impl Default for Toasts {
    fn default() -> Self {
        let (tx, clicked) = channel();
        Self {
            tx,
            clicked,
            registered: false,
            asked: None,
            requests: Load::Idle,
            changed: None,
            told: None,
            known: None,
            latest: Load::Idle,
            update: None,
        }
    }
}

/// Whether names may appear on the desktop, where somebody else could read them.
fn named(titles: bool) -> bool {
    titles && !crate::lock::has_pin()
}

/// What can be said about new titles, `None` if there are none.
fn news(latest: &[Item], known: &HashSet<String>, names: bool) -> Option<(String, String)> {
    let fresh: Vec<&Item> = latest.iter().filter(|i| !known.contains(&i.id)).collect();
    let first = fresh.first()?;
    let title = tr_count("{n} new title", "{n} new titles", fresh.len());
    let body = if !names {
        tr("Your library has grown.").to_owned()
    } else if fresh.len() == 1 {
        first.name.clone()
    } else {
        let names: Vec<&str> = fresh.iter().take(3).map(|i| i.name.as_str()).collect();
        names.join(", ")
    };
    Some((title, body))
}

/// Requests that were waiting and are there now, and those that still wait.
fn arrived<'a>(waiting: &[u64], now: &'a [Title]) -> (Vec<&'a Title>, Vec<u64>) {
    let id = |t: &Title| t.tmdb.unwrap_or(0);
    let there = |t: &&Title| t.availability == Availability::Available;
    let done = now.iter().filter(there);
    let done = done.filter(|t| waiting.contains(&id(t))).collect();
    let open = now.iter().filter(|t| !there(t)).map(id).collect();
    (done, open)
}

impl Toasts {
    pub fn library_changed(&mut self) {
        self.changed.get_or_insert_with(Instant::now);
    }

    /// Call while signed in. `front` is whether somebody looks at GStream right now.
    pub fn tick(&mut self, rt: &Rt, client: &Client, cfg: &mut Config, me: &str, front: bool) {
        cfg.desktop.notify.settle();
        let n = cfg.desktop.notify.clone();
        if !n.on {
            return;
        }
        if n.requests {
            self.watch_requests(rt, cfg, me, front);
        }
        if n.library {
            self.watch_library(rt, client, cfg.show_titles, front);
        }
    }

    pub fn update_ready(&mut self, rt: &Rt, cfg: &Config, version: &str, front: bool) {
        let n = &cfg.desktop.notify;
        if n.on && n.updates && !front && self.update.as_deref() != Some(version) {
            self.update = Some(version.to_owned());
            let title = tr_with("GStream {version} is available", &[("version", &version)]);
            self.show(
                rt,
                &title,
                tr("Settings › Updates installs it."),
                Call::Show,
            );
        }
    }

    fn watch_requests(&mut self, rt: &Rt, cfg: &mut Config, me: &str, front: bool) {
        let due = self.asked.is_none_or(|t| t.elapsed() >= REQUESTS);
        if due && !self.requests.is_pending() {
            self.asked = Some(Instant::now());
            if let Some(seerr) = cfg.requests.session(me) {
                self.requests = rt.fetch(async move { seerr.requested(12).await });
            }
        }
        rt.ctx.request_repaint_after(REQUESTS);
        let Some(Ok(now)) = self.requests.take() else {
            return;
        };
        let (done, open) = arrived(&cfg.desktop.waiting, &now);
        if !front && let Some(first) = done.first() {
            let title = if done.len() == 1 && named(cfg.show_titles) {
                tr_with("{name} is there", &[("name", &first.name)])
            } else {
                tr_count("{n} request is there", "{n} requests are there", done.len())
            };
            self.show(
                rt,
                &title,
                tr("What you asked for can be watched now."),
                Call::Show,
            );
        }
        if cfg.desktop.waiting != open {
            cfg.desktop.waiting = open;
        }
    }

    fn watch_library(&mut self, rt: &Rt, client: &Client, titles: bool, front: bool) {
        let settled = self.changed.is_some_and(|t| t.elapsed() >= SCAN);
        let rested = self.told.is_none_or(|t| t.elapsed() >= LIBRARY);
        let first = self.known.is_none();
        if (first || (settled && rested)) && !self.latest.is_pending() {
            self.changed = None;
            let c = client.clone();
            self.latest = rt.fetch(async move { c.newest(20).await });
        } else if let Some(at) = self.changed {
            let wait = SCAN
                .saturating_sub(at.elapsed())
                .max(Duration::from_secs(1));
            rt.ctx.request_repaint_after(wait);
        }
        match self.latest.take() {
            Some(Ok(latest)) => {
                if let Some(known) = &self.known
                    && !front
                    && let Some((title, body)) = news(&latest, known, named(titles))
                {
                    self.show(rt, &title, &body, Call::Show);
                    self.told = Some(Instant::now());
                }
                let known = self.known.get_or_insert_default();
                known.extend(latest.into_iter().map(|i| i.id));
            }
            // Tried again with the next change.
            Some(Err(_)) if first => self.known = Some(HashSet::new()),
            _ => {}
        }
    }

    /// For the settings: shows that it works.
    pub fn try_out(&mut self, rt: &Rt) -> bool {
        self.show(
            rt,
            tr("Notifications work"),
            tr("This is what they look like."),
            Call::Show,
        )
    }

    #[cfg(not(target_os = "android"))]
    fn show(&mut self, rt: &Rt, title: &str, body: &str, click: Call) -> bool {
        if !self.registered {
            self.registered = register();
        }
        let send = || -> windows::core::Result<()> {
            let doc = XmlDocument::new()?;
            doc.LoadXml(&HSTRING::from(xml(title, body)))?;
            let toast = ToastNotification::CreateToastNotification(&doc)?;
            let (tx, ctx) = (self.tx.clone(), rt.ctx.clone());
            toast.Activated(&TypedEventHandler::new(move |_, _| {
                let _ = tx.send(click.clone());
                ctx.request_repaint();
                Ok(())
            }))?;
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?.Show(&toast)
        };
        match send() {
            Ok(()) => true,
            Err(e) => {
                log::warn!("Windows showed no notification: {e}");
                false
            }
        }
    }
}

#[cfg(target_os = "android")]
impl Toasts {
    /// A tap opens the app; what it was about is on its first page.
    fn show(&mut self, _rt: &Rt, title: &str, body: &str, _click: Call) -> bool {
        let text = format!("{title}\n{body}");
        crate::android::bridge::call("notify", &text, &[]).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_cant_change_the_notification() {
        let x = xml("<b>\"A\" & 'B'</b>", "line\nbreak\u{0}</text><action/>");
        assert!(!x.contains("<b>") && !x.contains("<action/>"), "{x}");
        assert!(!x.contains('\n') && !x.contains('\u{0}'));
        // Windows reads it as well-formed XML with exactly the text we meant.
        let doc = XmlDocument::new().unwrap();
        doc.LoadXml(&HSTRING::from(&x)).unwrap();
        let texts = doc.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        assert_eq!(texts.Length().unwrap(), 2);
        let first = texts.Item(0).unwrap().InnerText().unwrap();
        assert_eq!(first, "<b>\"A\" & 'B'</b>");
    }

    fn title(tmdb: u64, availability: Availability) -> Title {
        Title {
            name: format!("T{tmdb}"),
            tmdb: Some(tmdb),
            availability,
            ..Default::default()
        }
    }

    #[test]
    fn a_request_is_announced_once_when_it_arrives() {
        use Availability::{Available, Processing, Requested};
        // The first look: nothing was waiting before, so nothing is news.
        let first = [
            title(1, Processing),
            title(2, Requested),
            title(3, Available),
        ];
        let (done, open) = arrived(&[], &first);
        assert!(done.is_empty());
        assert_eq!(open, [1, 2]);
        let second = [
            title(1, Available),
            title(2, Requested),
            title(3, Available),
        ];
        let (done, open) = arrived(&open, &second);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].tmdb, Some(1));
        assert!(arrived(&open, &second).0.is_empty());
    }

    #[test]
    fn new_titles_are_counted_and_only_named_if_allowed() {
        let item = |id: &str| Item {
            id: id.into(),
            name: format!("Film {id}"),
            ..Default::default()
        };
        let known = HashSet::from(["a".to_owned()]);
        let latest = [item("c"), item("b"), item("a")];
        let (title, body) = news(&latest, &known, true).unwrap();
        assert_eq!(
            (title.as_str(), body.as_str()),
            ("2 new titles", "Film c, Film b")
        );
        let (_, body) = news(&latest, &known, false).unwrap();
        assert!(!body.contains("Film"));
        assert!(news(&latest[2..], &known, true).is_none());
    }
}
