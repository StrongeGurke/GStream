//! Settings → Trakt: what the server's Trakt plugin does for this account. The server talks to
//! trakt.tv, GStream only to the server, and tokens never get here.

use std::time::{Duration, Instant};

use eframe::egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use gstream_api::Error;
use gstream_api::models::Item;
use gstream_api::trakt::{Account, Library, Managed, Recommendation, Schedule, Switch, Task};

use super::settings::row;
use super::status::{Sign, headline};
use super::widgets::{self as w, chip, danger, pill, toggle};
use crate::cx::{Action, Cx};
use crate::i18n::{mark, tr, tr_with};
use crate::task::Load;
use crate::theme::{self, display, regular, semibold};

/// How long trakt.tv accepts a code.
const CODE: Duration = Duration::from_secs(600);
const LOOK_AGAIN: Duration = Duration::from_secs(5);
const ACTIVATE: &str = "https://trakt.tv/activate";

enum State {
    Missing,
    /// Not an administrator, so the plugin only shows the little it shows everybody.
    Limited,
    Managed(Box<Managed>),
}

enum Change {
    Switch(Switch, bool),
    /// Folders of a library that is left out or not.
    Exclude(Vec<String>, bool),
}

enum Done {
    Code(String),
    Disconnected,
    /// Something about the tasks of the server.
    Tasks(Vec<Task>),
}

struct Waiting {
    code: String,
    since: Instant,
    next: Instant,
}

#[derive(Default)]
pub struct Trakt {
    state: Load<State>,
    /// Done one after the other, because each one writes the whole configuration.
    changes: Vec<Change>,
    change: Load<Account>,
    action: Load<Done>,
    waiting: Option<Waiting>,
    look: Load<Account>,
    tasks: Load<Vec<Task>>,
    next_tasks: Option<Instant>,
    /// Asked once more before disconnecting.
    sure: bool,
    recommended: Load<[Vec<Recommendation>; 2]>,
}

/// Switch, whether it says the opposite of the plugin's, title and explanation.
type Entry = (Switch, bool, &'static str, &'static str);

const LIVE: [Entry; 3] = [
    (
        Switch::Scrobble,
        false,
        mark("Show what I'm watching"),
        mark("Start, pause and end, as they happen. Trakt counts a title as watched near its end."),
    ),
    (
        Switch::PostSetWatched,
        false,
        mark("Pass on “watched” right away"),
        "",
    ),
    (
        Switch::PostSetUnwatched,
        false,
        mark("Pass on “not watched” right away"),
        "",
    ),
];
const IMPORT: [Entry; 3] = [
    (
        Switch::SkipWatchedImportFromTrakt,
        true,
        mark("Take over what is watched"),
        "",
    ),
    (
        Switch::SkipUnwatchedImportFromTrakt,
        true,
        mark("Take over what isn't watched"),
        mark("Titles that aren't watched on Trakt lose the mark on your server too."),
    ),
    (
        Switch::SkipPlaybackProgressImportFromTrakt,
        true,
        mark("Take over where I stopped"),
        "",
    ),
];
const EXPORT: [Entry; 4] = [
    (
        Switch::PostWatchedHistory,
        false,
        mark("Send what is watched"),
        "",
    ),
    (
        Switch::PostUnwatchedHistory,
        false,
        mark("Send what isn't watched"),
        mark("Removes titles from your history on Trakt."),
    ),
    (
        Switch::SynchronizeCollections,
        false,
        mark("Fill my Trakt collection"),
        mark("Movies and episodes in the libraries below, watched or not."),
    ),
    (
        Switch::DontRemoveItemFromTrakt,
        false,
        mark("Keep deleted titles in the collection"),
        "",
    ),
];
const PRIVACY: [Entry; 2] = [
    (
        Switch::ExportMediaInfo,
        false,
        mark("Send details of the files"),
        mark("Resolution, sound, HDR and 3D, for your collection on Trakt."),
    ),
    (
        Switch::ExtraLogging,
        false,
        mark("Detailed log on the server"),
        mark("Only for finding errors. It contains the titles you watch."),
    ),
];

impl Trakt {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.state.is_idle() {
            self.state = load(cx);
        }
        self.state.poll();
        self.work(ui, cx);
        match &self.state {
            Load::Failed(e) => {
                if w::failed(ui, e) {
                    self.state = load(cx);
                }
            }
            Load::Ready(State::Missing) => {
                remember(cx, false);
                missing(ui, cx);
            }
            Load::Ready(State::Limited) => self.limited(ui, cx),
            Load::Ready(State::Managed(_)) => self.managed(ui, cx),
            _ => w::spinner(ui),
        }
    }

    /// Everything that arrives from the server.
    fn work(&mut self, ui: &Ui, cx: &mut Cx) {
        let Load::Ready(State::Managed(m)) = &mut self.state else {
            return;
        };
        let now = Instant::now();
        match self.change.take() {
            Some(Ok(a)) => {
                m.account = a;
                self.changes.remove(0);
            }
            Some(Err(e)) => {
                self.changes.clear();
                cx.act(Action::Toast(crate::i18n::error(&e)));
            }
            None => {}
        }
        if self.change.is_idle()
            && let Some(next) = self.changes.first()
        {
            let c = cx.client.clone();
            self.change = match next {
                Change::Switch(s, on) => {
                    let (s, on) = (*s, *on);
                    cx.rt.load(async move { c.trakt_switch(s, on).await })
                }
                Change::Exclude(folders, out) => {
                    let (folders, out) = (folders.clone(), *out);
                    cx.rt
                        .load(async move { c.trakt_exclude(&folders, out).await })
                }
            };
        }
        match self.action.take() {
            Some(Ok(Done::Code(code))) => {
                self.waiting = Some(Waiting {
                    code,
                    since: now,
                    next: now + LOOK_AGAIN,
                });
            }
            Some(Ok(Done::Disconnected)) => {
                m.account = Account::default();
                self.recommended = Load::Idle;
                cx.act(Action::Toast(tr("Trakt is disconnected").into()));
            }
            Some(Ok(Done::Tasks(tasks))) => m.tasks = tasks,
            Some(Err(e)) => cx.act(Action::Toast(match e {
                Error::Server(_) => refused().into(),
                e => crate::i18n::error(&e),
            })),
            None => {}
        }
        if let Some(waiting) = &mut self.waiting {
            if let Some(Ok(a)) = self.look.take()
                && a.linked
            {
                m.account = a;
                self.waiting = None;
                cx.act(Action::Toast(tr("Trakt is connected").into()));
            } else if now - waiting.since > CODE {
                self.waiting = None;
                cx.act(Action::Toast(tr("The code has expired.").into()));
            } else if now >= waiting.next {
                waiting.next = now + LOOK_AGAIN;
                let c = cx.client.clone();
                self.look = cx.rt.fetch(async move { c.trakt_account().await });
            }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        // Only while something runs and somebody is looking.
        if let Some(Ok(tasks)) = self.tasks.take() {
            let ended = m.tasks.iter().any(Task::is_running) && !tasks.iter().any(Task::is_running);
            m.tasks = tasks;
            if ended {
                let c = cx.client.clone();
                self.look = cx.rt.fetch(async move { c.trakt_account().await });
            }
        }
        if self.waiting.is_none()
            && let Some(Ok(a)) = self.look.take()
        {
            m.account = a;
        }
        if m.tasks.iter().any(Task::is_running) && self.tasks.is_idle() {
            let every = Duration::from_secs(2);
            let next = *self.next_tasks.get_or_insert(now + every);
            if now >= next {
                self.next_tasks = None;
                let c = cx.client.clone();
                self.tasks = cx.rt.fetch(async move { c.trakt_tasks().await });
            }
            ui.ctx().request_repaint_after(every);
        }
    }

    fn limited(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.recommend(cx);
        let mut sign = Sign {
            color: theme::faint(),
            glyph: icon::TELEVISION_SIMPLE,
            progress: 0.0,
            busy: false,
        };
        let detail = tr(
            "The plugin only lets administrators connect accounts and change settings. Ask whoever runs your server.",
        );
        let title = match &self.recommended {
            Load::Ready(_) => {
                remember(cx, true);
                (sign.color, sign.progress) = (theme::green(), 1.0);
                tr("Your account is connected to Trakt")
            }
            Load::Failed(Error::Server(_)) => {
                remember(cx, false);
                tr("Not connected, or Trakt doesn't answer")
            }
            Load::Failed(_) => tr("Trakt on your server"),
            _ => {
                sign.busy = true;
                tr("Asking Trakt")
            }
        };
        headline(ui, "trakt", &sign, title, detail, |ui| {
            if matches!(self.recommended, Load::Failed(_))
                && pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked()
            {
                self.recommended = Load::Idle;
            }
        });
        self.recommendations(ui, cx);
        about(ui);
    }

    fn managed(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Load::Ready(State::Managed(m)) = &self.state else {
            return;
        };
        let (linked, active) = (m.account.linked, m.active);
        remember(cx, linked);
        self.head(ui, cx);
        if !active {
            return;
        }
        if linked {
            self.recommend(cx);
            self.entries(ui, tr("While you watch"), &LIVE);
            self.entries(ui, tr("From Trakt to your server"), &IMPORT);
            self.entries(ui, tr("From your server to Trakt"), &EXPORT);
            self.libraries(ui);
        }
        self.jobs(ui, cx);
        if linked {
            self.entries(ui, tr("Privacy"), &PRIVACY);
            self.recommendations(ui, cx);
        }
        about(ui);
    }

    fn head(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Load::Ready(State::Managed(m)) = &self.state else {
            return;
        };
        let plugin = tr_with("Plugin {version}", &[("version", &m.version)]);
        let mut sign = Sign {
            color: theme::faint(),
            glyph: icon::TELEVISION_SIMPLE,
            progress: 0.0,
            busy: self.action.is_pending(),
        };
        let (title, detail) = if !m.active {
            (sign.color, sign.glyph) = (theme::amber(), icon::WARNING);
            (
                tr("The Trakt plugin isn't running"),
                tr("It is installed, but switched off or waiting for a restart of the server.")
                    .to_owned(),
            )
        } else if m.account.linked {
            (sign.color, sign.progress) = (theme::green(), 1.0);
            let last = match &m.account.last_import {
                Some(t) => tr_with("Last import {when}", &[("when", &super::live::moment(t))]),
                None => tr("Nothing imported yet").into(),
            };
            (
                tr("Your account is connected to Trakt"),
                format!("{last}  ·  {plugin}"),
            )
        } else if self.waiting.is_some() {
            (sign.color, sign.busy) = (theme::text(), true);
            (
                tr("Waiting for trakt.tv"),
                tr("Open trakt.tv/activate, sign in and enter this code. GStream notices by itself.")
                    .to_owned(),
            )
        } else {
            (
                tr("Your account isn't connected to Trakt"),
                format!(
                    "{}  ·  {plugin}",
                    tr("Trakt remembers what you watch, on every device.")
                ),
            )
        };
        let (linked, active, busy) = (m.account.linked, m.active, self.action.is_pending());
        let mut job = None;
        headline(ui, "trakt", &sign, title, &detail, |ui| {
            if !active || busy {
                ui.add_space(1.0);
            } else if let Some(waiting) = &self.waiting {
                let code = RichText::new(&waiting.code).font(display(26.0));
                ui.label(code);
                ui.add_space(8.0);
                if pill(ui, icon::COPY, tr("Copy"), false).clicked() {
                    ui.ctx().copy_text(waiting.code.clone());
                }
                if pill(ui, icon::ARROW_SQUARE_OUT, "trakt.tv/activate", true).clicked() {
                    cx.act(Action::OpenUrl(ACTIVATE.into()));
                }
            } else if !linked {
                if pill(ui, icon::LINK, tr("Connect"), true).clicked() {
                    let c = cx.client.clone();
                    job = Some(
                        cx.rt
                            .load(async move { Ok(Done::Code(c.trakt_connect().await?)) }),
                    );
                }
            } else if self.sure {
                if danger(ui, icon::LINK_BREAK, tr("Disconnect")).clicked() {
                    self.sure = false;
                    let c = cx.client.clone();
                    job = Some(cx.rt.load(async move {
                        c.trakt_disconnect().await?;
                        Ok(Done::Disconnected)
                    }));
                }
                if pill(ui, icon::X, tr("Cancel"), false).clicked() {
                    self.sure = false;
                }
                let text = tr("The plugin forgets your settings on this page too.");
                w::wrapped(ui, text, regular(12.5), theme::muted());
            } else if pill(ui, icon::LINK_BREAK, tr("Disconnect"), false).clicked() {
                self.sure = true;
            }
        });
        if let Some(job) = job {
            self.action = job;
        }
    }

    /// What the switch shows: the newest wish, or what the plugin has.
    fn is_on(&self, s: Switch) -> bool {
        let wished = self.changes.iter().rev().find_map(|c| match c {
            Change::Switch(other, on) if *other == s => Some(*on),
            _ => None,
        });
        wished.unwrap_or_else(|| match &self.state {
            Load::Ready(State::Managed(m)) => m.account.is_on(s),
            _ => false,
        })
    }

    fn entries(&mut self, ui: &mut Ui, title: &str, entries: &[Entry]) {
        heading(ui, title);
        for (s, opposite, name, hint) in entries {
            let mut on = self.is_on(*s) != *opposite;
            let hint = if hint.is_empty() { "" } else { tr(hint) };
            row(ui, tr(name), hint, |ui| {
                if toggle(ui, &mut on, tr(name)).changed() {
                    self.changes.push(Change::Switch(*s, on != *opposite));
                }
            });
        }
    }

    fn libraries(&mut self, ui: &mut Ui) {
        let Load::Ready(State::Managed(m)) = &self.state else {
            return;
        };
        if m.libraries.is_empty() {
            return;
        }
        heading(ui, tr("Libraries for Trakt"));
        let mut wish = None;
        for l in m.libraries.iter().filter(|l| !l.locations.is_empty()) {
            let wished = self.changes.iter().rev().find_map(|c| match c {
                Change::Exclude(folders, out) if *folders == l.locations => Some(!*out),
                _ => None,
            });
            let mut on = wished.unwrap_or_else(|| !excluded(l, &m.account.excluded));
            row(ui, &l.name, "", |ui| {
                if toggle(ui, &mut on, &l.name).changed() {
                    wish = Some(Change::Exclude(l.locations.clone(), !on));
                }
            });
        }
        self.changes.extend(wish);
    }

    /// The scheduled tasks of the plugin.
    fn jobs(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Load::Ready(State::Managed(m)) = &self.state else {
            return;
        };
        heading(ui, tr("Sync, for everybody on the server"));
        let text = tr(
            "These tasks belong to the server and work for every account that is connected to Trakt.",
        );
        w::wrapped(ui, text, regular(13.0), theme::muted());
        let busy = self.action.is_pending();
        if busy {
            w::spinner_small(ui);
        }
        let mut job = None;
        for t in &m.tasks {
            let name = if t.is_import() {
                tr("Import from Trakt")
            } else {
                tr("Export to Trakt")
            };
            let hint = if t.is_running() {
                let k = t.progress.unwrap_or(0.0);
                tr_with(
                    "Running, {percent}%",
                    &[("percent", &format_args!("{k:.0}"))],
                )
            } else {
                match &t.last {
                    Some(run) => {
                        let when = super::live::moment(&run.ended);
                        if run.worked() {
                            tr_with("Last run {when}", &[("when", &when)])
                        } else {
                            tr_with("Last run {when}, it didn't finish", &[("when", &when)])
                        }
                    }
                    None => tr("Never ran").into(),
                }
            };
            let act = |on: bool| {
                let (c, t) = (cx.client.clone(), t.clone());
                cx.rt.load(async move {
                    c.trakt_run(&t, on).await?;
                    // The server needs a moment to start it.
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    Ok(Done::Tasks(c.trakt_tasks().await?))
                })
            };
            row(ui, name, &hint, |ui| {
                if t.is_running() {
                    if pill(ui, icon::STOP, tr("Stop"), false).clicked() && !busy {
                        job = Some(act(false));
                    }
                } else if pill(ui, icon::ARROWS_CLOCKWISE, tr("Run now"), false).clicked() && !busy
                {
                    job = Some(act(true));
                }
            });
            let every = if t.is_import() {
                tr("Import every night")
            } else {
                tr("Export every night")
            };
            if t.schedule() == Schedule::Other {
                row(
                    ui,
                    every,
                    tr("The server has its own schedule for this."),
                    |_| {},
                );
                continue;
            }
            let mut on = t.schedule() == Schedule::Nightly;
            let hint = tr("At 3:30, in the time of the server. Otherwise it only runs by hand.");
            row(ui, every, hint, |ui| {
                if toggle(ui, &mut on, every).changed() && !busy {
                    let (c, t) = (cx.client.clone(), t.clone());
                    job = Some(cx.rt.load(async move {
                        c.trakt_schedule(&t, on).await?;
                        Ok(Done::Tasks(c.trakt_tasks().await?))
                    }));
                }
            });
        }
        if let Some(job) = job {
            self.action = job;
        }
    }

    fn recommend(&mut self, cx: &Cx) {
        self.recommended.poll();
        if self.recommended.is_idle() {
            let c = cx.client.clone();
            self.recommended = cx.rt.fetch(async move { c.trakt_recommended().await });
        }
    }

    fn recommendations(&self, ui: &mut Ui, cx: &mut Cx) {
        let Load::Ready([movies, shows]) = &self.recommended else {
            return;
        };
        if movies.is_empty() && shows.is_empty() {
            return;
        }
        heading(ui, tr("Recommended by Trakt"));
        let text = tr("A click looks for the title on your server.");
        w::wrapped(ui, text, regular(13.0), theme::muted());
        for (glyph, list) in [(icon::FILM_STRIP, movies), (icon::TELEVISION, shows)] {
            ui.horizontal_wrapped(|ui| {
                for r in list.iter().take(12) {
                    let text = match r.year {
                        Some(y) => format!("{} ({y})", r.title),
                        None => r.title.clone(),
                    };
                    if w::chip_with(ui, glyph, &text, "", false).clicked() {
                        cx.act(Action::Search(r.title.clone()));
                    }
                }
            });
        }
    }
}

fn load(cx: &Cx) -> Load<State> {
    let (c, admin) = (cx.client.clone(), cx.me.policy.is_administrator);
    cx.rt.fetch(async move {
        Ok(if admin {
            match c.trakt().await? {
                Some(m) => State::Managed(Box::new(m)),
                None => State::Missing,
            }
        } else if c.trakt_installed().await? {
            State::Limited
        } else {
            State::Missing
        })
    })
}

/// For the entry in the menus of titles.
fn remember(cx: &mut Cx, linked: bool) {
    if let Some(a) = cx.cfg.account_mut() {
        a.trakt = linked;
    }
}

fn excluded(l: &Library, out: &[String]) -> bool {
    let is_out = |f: &String| out.iter().any(|o| o.eq_ignore_ascii_case(f));
    l.locations.iter().all(is_out)
}

fn refused() -> &'static str {
    tr("The Trakt plugin couldn't do that. The server may not reach trakt.tv right now.")
}

fn missing(ui: &mut Ui, cx: &mut Cx) {
    let sign = Sign {
        color: theme::faint(),
        glyph: icon::TELEVISION_SIMPLE,
        progress: 0.0,
        busy: false,
    };
    let detail = tr(
        "GStream uses the official Trakt plugin of Jellyfin. Administrators install it in the catalog of the server.",
    );
    let title = tr("This server has no Trakt plugin");
    headline(ui, "trakt", &sign, title, detail, |ui| {
        let catalog = format!("{}/web/#/dashboard/plugins", cx.client.base());
        if cx.me.policy.is_administrator
            && pill(ui, icon::ARROW_SQUARE_OUT, tr("Open"), false).clicked()
        {
            cx.act(Action::OpenUrl(catalog));
        }
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(semibold(16.0)));
}

fn about(ui: &mut Ui) {
    heading(ui, tr("Who sees what"));
    for (title, text) in [
        (
            tr("Your server talks to Trakt, not this PC"),
            tr(
                "Titles, times and ratings go from the server to trakt.tv, with every player you use. Tor mode doesn't cover that.",
            ),
        ),
        (
            tr("The access stays on the server"),
            tr(
                "The plugin keeps it in its settings, which administrators of the server can read. GStream never shows, logs or saves it.",
            ),
        ),
    ] {
        row(ui, title, text, |_| {});
    }
}

/// Contents of the dialog. Returns the request once a rating is chosen.
pub fn rating(ui: &mut Ui, cx: &mut Cx, item: &Item, busy: bool) -> Option<Load<String>> {
    let name = w::labels(item).0;
    w::wrapped(ui, &name, regular(14.0), theme::muted());
    ui.add_space(4.0);
    if busy {
        w::spinner(ui);
        return None;
    }
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        // All ten in one line.
        ui.spacing_mut().item_spacing.x = 5.0;
        for n in 1..=10u8 {
            if chip(ui, &n.to_string(), false).clicked() {
                chosen = Some(n);
            }
        }
    });
    if pill(ui, icon::ERASER, tr("Remove my rating"), false).clicked() {
        chosen = Some(0);
    }
    let n = chosen?;
    let (c, id) = (cx.client.clone(), item.id.clone());
    Some(cx.rt.load(async move {
        c.trakt_rate(&id, n).await.map_err(|e| match e {
            Error::NotFound => Error::Playback(tr("Trakt doesn't know this title.").into()),
            Error::Server(_) => Error::Playback(refused().into()),
            e => e,
        })?;
        Ok(if n == 0 {
            tr("Rating removed from Trakt").to_owned()
        } else {
            tr_with("Rated {n} of 10 on Trakt", &[("n", &n)])
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libraries_are_out_with_all_their_folders() {
        let l = Library {
            name: "Films".into(),
            locations: vec!["D:\\Films".into(), "E:\\More".into()],
        };
        assert!(!excluded(&l, &["D:\\Films".into()]));
        assert!(excluded(&l, &["d:\\films".into(), "E:\\More".into()]));
    }
}
