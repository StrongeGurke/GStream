//! Everything that belongs to one signed-in user: pages, server events and playback requests.

use crate::i18n::{tr, tr_with};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{Rect, Ui, UiBuilder, vec2};
use egui_phosphor::regular as icon;
use gstream_api::ItemQuery;
use gstream_api::discover::Title;
use gstream_api::models::{Item, User, UserData};
use gstream_api::taste::{Ident, Opinion};
use gstream_api::{Client, ServerEvent};

use crate::config::Config;
use crate::cx::{Action, Cx, Gpu, Route};
use crate::images::Images;
use crate::playback::Playback;
use crate::resolve::{self, Queue};
use crate::sync::Sync;
use crate::task::{Load, Rt};
use crate::theme;
use crate::ui::back::{self, Swipe};
use crate::ui::discover::Find;
use crate::ui::{
    detail::Detail,
    home::Home,
    island::{Island, Section},
    library::Library,
    live::Live,
    now_playing::NowPlaying,
    search::Search,
    settings::Settings,
    stats::Stats,
};

/// Name of the sign-in to Seerr for the island.
const SEERR: &str = "seerr";

enum View {
    Home(Box<Home>),
    Library(Box<Library>),
    Detail(Box<Detail>),
    Search(Box<Search>),
    Live(Box<Live>),
    Settings(Box<Settings>),
    Stats(Box<Stats>),
    NowPlaying(NowPlaying),
    Find(Box<Find>),
    Explore(Box<crate::ui::explore::Explore>),
}

struct Page {
    view: View,
    title: String,
    /// Tab of the island this page belongs to.
    tab: String,
    id: u64,
}

/// Draws a page, whichever of them is on screen.
fn show_view(view: &mut View, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, search: &str) {
    match view {
        View::Home(v) => v.show(ui, cx),
        View::Library(v) => v.show(ui, cx),
        View::Detail(v) => v.show(ui, cx),
        View::Search(v) => v.show(ui, cx, search),
        View::Live(v) => v.show(ui, cx),
        View::Settings(v) => v.show(ui, cx, pb.decoder.as_deref()),
        View::Stats(v) => v.show(ui, cx),
        View::NowPlaying(v) => v.show(ui, cx, pb),
        View::Find(v) => v.show(ui, cx),
        View::Explore(v) => v.show(ui, cx),
    }
}

struct Leaving {
    page: Page,
    /// When it set off, from the first frame that draws it.
    since: Option<f64>,
    way: Way,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Closed, and not yet drawn: how it leaves is told by what closed it.
    Open,
    /// The search goes down and fades.
    Down,
    /// The back gesture went through: on to the side it was already on the way to.
    Aside(Swipe),
}

/// How far a page is to the side of its place, in widths of the screen.
fn aside(gone: f32, from_left: bool) -> f32 {
    if from_left { gone } else { -gone }
}

/// The page that back leads to waits a little to the other side, and comes along.
fn behind(gone: f32, from_left: bool) -> f32 {
    -aside((1.0 - gone) * 0.25, from_left)
}

#[derive(PartialEq)]
enum How {
    Now,
    Shuffled,
    Next,
    Last,
    /// "Shuffle all": the queue goes on by itself, drawn from this.
    Endless(Box<ItemQuery>),
}

/// What a click changes about a title.
#[derive(Clone, Copy)]
pub enum Change {
    Favorite(bool),
    Played(bool),
    Likes(Option<bool>),
}

/// A change on its way to the server, and what stood before it.
struct Edit {
    item: String,
    before: UserData,
    after: UserData,
    /// What this PC noted for suggestions before a thumb, to note that again if it fails.
    noted: Option<Noted>,
}

/// An opinion as it stood: the title, its genres, and what was said.
pub type Noted = (Ident, Vec<String>, Option<Opinion>);

impl Change {
    fn apply(self, d: &mut UserData) {
        match self {
            Self::Favorite(on) => d.is_favorite = on,
            Self::Played(on) => {
                d.played = on;
                d.playback_position_ticks = 0;
                d.played_percentage = None;
            }
            Self::Likes(likes) => d.likes = likes,
        }
    }
}

/// Puts back what stood before a change that failed, unless something newer stands there.
fn take_back(data: &mut HashMap<String, UserData>, edit: &Edit) -> bool {
    let ours = data.get(&edit.item) == Some(&edit.after);
    if ours {
        data.insert(edit.item.clone(), edit.before.clone());
    }
    ours
}

pub struct Session {
    pub client: Client,
    pub me: User,
    pub views: Vec<Item>,
    pub sync: Sync,
    pages: Vec<Page>,
    /// A closed page that is still on its way out on a phone.
    leaving: Option<Leaving>,
    next_id: u64,
    shown_since: f64,
    shown_from: eframe::egui::Vec2,
    depth: usize,
    shown: u64,
    /// The page shown last was a library.
    in_library: bool,
    data: HashMap<String, UserData>,
    epoch: u64,
    /// Time at which pages should refresh, delayed so that bursts cause one refresh.
    refresh_at: Option<f64>,
    refreshed: f64,
    events: Receiver<ServerEvent>,
    resolving: Load<(Queue, How)>,
    edits: Vec<(Load<()>, Option<Edit>)>,
    /// The thumb before the last one said, for "Undo".
    rated: Option<(Item, Option<bool>)>,
    /// Changes go to the server one after the other, so that the last click wins.
    writing: std::sync::Arc<tokio::sync::Mutex<()>>,
    pub services: crate::services::Services,
    pub link: crate::services::Link,
    asked: crate::asking::Asked,
    catalogue: crate::discover::Catalogue,
    people: crate::people::People,
    library_news: bool,
}

/// Shared services, borrowed per call.
pub struct Env<'a> {
    pub rt: &'a Rt,
    pub images: &'a mut Images,
    pub pets: &'a mut crate::ui::sprite::Shelf,
    pub cfg: &'a mut Config,
    pub gpus: &'a [Gpu],
    pub updates: &'a mut crate::update::Updater,
    pub actions: &'a mut Vec<Action>,
}

impl Session {
    pub fn new(client: Client, me: User, views: Vec<Item>, rt: &Rt) -> Self {
        let (tx, events) = channel();
        let (socket, announce, ctx) = (client.clone(), client.clone(), rt.ctx.clone());
        rt.spawn(async move {
            gstream_api::listen(socket, move |e| {
                let alive = tx.send(e).is_ok();
                ctx.request_repaint();
                alive
            })
            .await;
        });
        rt.spawn(async move { drop(announce.announce().await) });
        let mut s = Self {
            client,
            me,
            views,
            sync: Sync::default(),
            pages: Vec::new(),
            leaving: None,
            next_id: 0,
            shown_since: 0.0,
            shown_from: eframe::egui::Vec2::ZERO,
            depth: 0,
            shown: 0,
            in_library: false,
            data: HashMap::new(),
            epoch: 0,
            refresh_at: None,
            refreshed: 0.0,
            events,
            resolving: Load::Idle,
            edits: Vec::new(),
            writing: Default::default(),
            rated: None,
            services: Default::default(),
            people: Default::default(),
            link: Default::default(),
            asked: Default::default(),
            catalogue: Default::default(),
            library_news: false,
        };
        s.go(Route::Home);
        s
    }

    // --- Navigation ---

    pub fn go(&mut self, route: Route) {
        // The check belongs into settings that may be open already.
        if matches!(
            route,
            Route::Analyzer
                | Route::Tor
                | Route::Discord
                | Route::Updates
                | Route::Requests
                | Route::Discovery
        ) && self
            .pages
            .last()
            .is_some_and(|p| matches!(p.view, View::Settings(_)))
        {
            self.pages.pop();
        }
        let top = self.pages.last();
        // Pages that exist once: going there again changes nothing.
        let already = top.is_some_and(|p| {
            matches!(
                (&route, &p.view),
                (Route::Search, View::Search(_))
                    | (Route::Explore, View::Explore(_))
                    | (Route::Settings, View::Settings(_))
                    | (Route::Stats, View::Stats(_))
                    | (Route::NowPlaying, View::NowPlaying(_))
            )
        });
        if already {
            return;
        }
        let tab = top.map(|p| p.tab.clone()).unwrap_or_default();
        let (view, title, tab, root) = match route {
            Route::Home => (
                View::Home(Box::default()),
                tr("Home").into(),
                "home".into(),
                true,
            ),
            Route::Library(v) => {
                let root = self.views.iter().any(|x| x.id == v.id);
                (
                    View::Library(Box::new(Library::new(&v))),
                    v.name.clone(),
                    if root { v.id.clone() } else { tab },
                    root,
                )
            }
            Route::LiveTv => {
                let id = self
                    .views
                    .iter()
                    .find(|v| v.collection_type == "livetv")
                    .map(|v| v.id.clone());
                (
                    View::Live(Box::default()),
                    tr("Live TV").into(),
                    id.unwrap_or(tab),
                    true,
                )
            }
            Route::Favorites => (
                View::Library(Box::new(Library::favorites())),
                tr("Favorites").into(),
                "favorites".into(),
                true,
            ),
            Route::History => (
                View::Library(Box::new(Library::history())),
                tr("History").into(),
                String::new(),
                false,
            ),
            Route::Genre {
                name,
                parent,
                music,
            } => (
                View::Library(Box::new(Library::genre(&name, &parent, music))),
                name,
                tab,
                false,
            ),
            Route::Studio(id, name) => (
                View::Library(Box::new(Library::studio(&id, &name))),
                name,
                tab,
                false,
            ),
            Route::Detail(item) => {
                let title = item.name.clone();
                (View::Detail(Box::new(Detail::new(item))), title, tab, false)
            }
            Route::Search => (
                View::Search(Box::default()),
                tr("Search").into(),
                String::new(),
                false,
            ),
            Route::Settings => (
                View::Settings(Box::default()),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Stats => (
                View::Stats(Box::default()),
                tr("Statistics").into(),
                String::new(),
                false,
            ),
            Route::Companion => (
                View::Settings(Box::new(Settings::companion())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Analyzer => (
                View::Settings(Box::new(Settings::analyzer())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Tor => (
                View::Settings(Box::new(Settings::tor())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Discord => (
                View::Settings(Box::new(Settings::discord())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Updates => (
                View::Settings(Box::new(Settings::updates())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Find { title, missing } => {
                let name = title.name.clone();
                (
                    View::Find(Box::new(Find::new(title, missing))),
                    name,
                    tab,
                    false,
                )
            }
            Route::Requests => (
                View::Settings(Box::new(Settings::requests())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Discovery => (
                View::Settings(Box::new(Settings::discovery())),
                tr("Settings").into(),
                String::new(),
                false,
            ),
            Route::Explore => (
                View::Explore(Box::default()),
                tr("Discover").into(),
                tab,
                false,
            ),
            Route::NowPlaying => (
                View::NowPlaying(NowPlaying::default()),
                tr("Now playing").into(),
                String::new(),
                false,
            ),
        };
        if root {
            // Home always stays at the bottom of the stack and keeps its state.
            self.pages.truncate(1);
            if matches!(view, View::Home(_)) && !self.pages.is_empty() {
                return;
            }
        } else if self.pages.len() > 24 {
            self.pages.remove(1);
        }
        self.next_id += 1;
        self.pages.push(Page {
            view,
            title,
            tab,
            id: self.next_id,
        });
    }

    /// The next page takes the place of the open one, which "back" skips.
    pub fn instead(&mut self, route: Route) {
        if self.pages.len() > 1 {
            self.pages.pop();
        }
        self.go(route);
    }

    /// Asks Seerr for a title, once. The island tells how it goes.
    pub fn request(&mut self, rt: &Rt, cfg: &Config, island: &mut Island, t: &Title, from: Rect) {
        let Some(seerr) = cfg.requests.session(&self.me.id) else {
            return self.go(Route::Requests);
        };
        if self.asked.ask(rt, seerr, t) {
            let doing = tr_with("Requesting “{name}”…", &[("name", &t.name)]);
            let now = rt.ctx.input(|i| i.time);
            island.send(&crate::asking::key(t), doing, Some(from), now);
        }
    }

    pub fn connect_seerr(
        &mut self,
        rt: &Rt,
        island: &mut Island,
        address: &str,
        how: crate::services::SignIn,
        from: Rect,
    ) {
        if self.link.start(rt, &self.client, address, how) {
            let now = rt.ctx.input(|i| i.time);
            island.send(SEERR, tr("Connecting Seerr…").into(), Some(from), now);
        }
    }

    /// Answers of Seerr to what was sent off.
    fn answers(&mut self, cfg: &mut Config, island: &mut Island) {
        for (key, name, answer) in self.asked.poll() {
            let done = tr_with("“{name}” was requested", &[("name", &name)]);
            island.answer(&key, answer.map(|()| done));
        }
        if let Some(answer) = self.link.poll(cfg, &self.me.id) {
            if answer.is_ok() {
                crate::services::welcome(cfg, self.client.base());
                self.services.again();
            }
            // Nobody waits for one that started by itself: the home page tells if it failed.
            if answer.is_ok() || !self.link.alone() {
                let done = tr("Seerr is connected").to_owned();
                island.answer(SEERR, answer.map(|()| done));
            }
        }
    }

    pub fn back(&mut self) {
        if self.pages.len() > 1
            && let Some(page) = self.pages.pop()
            && crate::ui::TOUCH
        {
            self.leaving = Some(Leaving {
                page,
                since: None,
                way: Way::Open,
            });
        }
    }

    /// Pages load again, and the page of something deleted closes.
    pub fn changed(&mut self, gone: Option<&str>) {
        self.epoch += 1;
        let shows = |p: &Page| matches!(&p.view, View::Detail(d) if Some(d.id()) == gone);
        if gone.is_some() {
            let root = self.pages.remove(0);
            self.pages.retain(|p| !shows(p));
            self.pages.insert(0, root);
            for p in &mut self.pages {
                if let View::Library(l) = &mut p.view {
                    l.refresh();
                }
            }
        }
    }

    /// The settings, if they are the open page.
    pub fn settings(&mut self) -> Option<&mut Settings> {
        match self.pages.last_mut().map(|p| &mut p.view) {
            Some(View::Settings(s)) => Some(s),
            _ => None,
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.pages.len() > 1
    }

    /// The place of a phone's dock the open page belongs to: its own, else that of the page it
    /// was reached from.
    pub fn section(&self) -> Section {
        let of = |page: &Page| match &page.view {
            View::Search(_) => Some(Section::Search),
            View::Explore(_) => Some(Section::Discover),
            View::Settings(_) | View::Stats(_) => Some(Section::You),
            _ if page.tab == "home" => Some(Section::Home),
            _ if !page.tab.is_empty() => Some(Section::Library),
            _ => None,
        };
        // A title found by searching belongs to the search, also with Home below that.
        let searched = (self.pages.iter().rev())
            .take_while(|p| !matches!(p.view, View::Home(_)))
            .any(|p| matches!(p.view, View::Search(_)));
        if searched {
            return Section::Search;
        }
        (self.pages.iter().rev())
            .find_map(of)
            .unwrap_or(Section::Home)
    }

    /// The page of what is playing has the controls itself.
    pub fn is_now_playing(&self) -> bool {
        matches!(
            self.pages.last().map(|p| &p.view),
            Some(View::NowPlaying(_))
        )
    }

    /// Whether the page came from another one, and not from the dock itself.
    pub fn has_back_button(&self) -> bool {
        let Some(page) = self.pages.last() else {
            return false;
        };
        let place = match &page.view {
            View::Home(_) | View::Explore(_) | View::Search(_) => true,
            View::Library(_) => self.pages.len() == 2 && !page.tab.is_empty(),
            _ => false,
        };
        self.pages.len() > 1 && !place
    }

    /// A hint about the open page, for the pet.
    pub fn tip(&self) -> &'static str {
        match self.pages.last().map(|p| &p.view) {
            Some(View::Home(_)) => tr("Press / or Ctrl+F to search from anywhere."),
            Some(View::Library(_)) => tr("Sorting and filters stay the way you leave them."),
            Some(View::Detail(_)) => {
                tr("Watched and favorite are synced with your server right away.")
            }
            Some(View::Search(_)) => tr("Results appear while you type."),
            Some(View::Live(_)) => tr("The guide shows what is on now and next."),
            Some(View::Settings(_)) => {
                tr("Playback trouble? The server check under Server finds the usual causes.")
            }
            Some(View::Stats(_)) => tr("These numbers are worked out on this PC."),
            Some(View::NowPlaying(_)) => tr("The equalizer is here for music."),
            Some(View::Explore(_)) => tr("A right click on a title tells GStream what you like."),
            Some(View::Find(_)) => tr("Some titles need a moment before they can be played."),
            None => "",
        }
    }

    pub fn is_home(&self) -> bool {
        matches!(self.pages.last().map(|p| &p.view), Some(View::Home(_)))
    }

    pub fn is_search(&self) -> bool {
        matches!(
            self.pages.last(),
            Some(Page {
                view: View::Search(_),
                ..
            })
        )
    }

    pub fn title(&self) -> &str {
        self.pages.last().map_or("", |p| {
            if let View::Detail(d) = &p.view {
                d.title()
            } else {
                &p.title
            }
        })
    }

    pub fn tab(&self) -> &str {
        self.pages.last().map_or("", |p| &p.tab)
    }

    pub fn cx<'a>(&'a self, env: &'a mut Env, playing: Option<&'a str>) -> Cx<'a> {
        Cx {
            client: &self.client,
            rt: env.rt,
            images: env.images,
            pets: env.pets,
            cfg: env.cfg,
            me: &self.me,
            views: &self.views,
            data: &self.data,
            playing,
            gpus: env.gpus,
            epoch: self.epoch,
            updates: env.updates,
            services: &self.services,
            people: &self.people,
            unlisting: false,
            link: &self.link,
            asked: &self.asked,
            catalogue: &self.catalogue,
            actions: env.actions,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, env: &mut Env, pb: &mut Playback, search: &str) {
        let Some(mut page) = self.pages.pop() else {
            return;
        };
        let now = ui.input(|i| i.time);
        self.services
            .tick(&self.client, env.rt, env.cfg, &self.me.id);
        let status = self.services.status();
        if let Some(at) = status.and_then(|s| s.automatic(env.cfg, self.client.base(), &self.me.id))
        {
            self.link.automatic(env.rt, &self.client, at);
        }
        self.catalogue.tick(&self.client, env.rt, self.epoch);
        self.people.tick(&self.client, env.rt);
        if self.shown != page.id {
            self.shown = page.id;
            if crate::perf::wanted() {
                log::info!("nav: {}", page.title);
            }
            // Whoever leaves a page doesn't wait for it any more.
            crate::ui::poring::forget(ui.ctx());
            // Deeper pages come from the right, going back reveals the previous one from the left.
            let depth = self.pages.len();
            self.shown_from = match depth.cmp(&self.depth) {
                std::cmp::Ordering::Greater => vec2(34.0, 0.0),
                std::cmp::Ordering::Less => vec2(-34.0, 0.0),
                std::cmp::Ordering::Equal => vec2(0.0, 18.0),
            };
            // What closed the page says how it leaves: the gesture it followed, or the search
            // going down. Any other page is simply gone.
            let gesture = back::committed(ui.ctx());
            if let Some(mut closed) = self.leaving.take()
                && closed.way == Way::Open
            {
                closed.way = match gesture {
                    Some(swipe) => Way::Aside(swipe),
                    None if matches!(closed.page.view, View::Search(_)) => Way::Down,
                    None => Way::Open,
                };
                self.leaving = (closed.way != Way::Open).then_some(closed);
            }
            if crate::ui::TOUCH {
                // On a phone the search comes up from the island that became its field. What
                // it leaves behind simply shows again.
                if matches!(page.view, View::Search(_)) {
                    self.shown_from = vec2(0.0, 56.0);
                    self.leaving = None;
                } else if self.leaving.is_some() {
                    self.shown_from = vec2(0.0, 0.0);
                }
            }
            self.depth = depth;
            // With a cover on its way the page holds still, so that the picture is what moves.
            if crate::ui::cover::in_flight(ui.ctx()) {
                self.shown_from = vec2(0.0, 0.0);
            }
            // From one library to another only what differs changes: title, number, tabs, content.
            let library = matches!(page.view, View::Library(_));
            // After a gesture the page is already there, where it was seen under the finger.
            let swiped = matches!(
                self.leaving,
                Some(Leaving {
                    way: Way::Aside(_),
                    ..
                })
            );
            self.shown_since = if swiped || (library && self.in_library) {
                f64::NEG_INFINITY
            } else {
                now
            };
            self.in_library = library;
            // Text fields and buttons of the previous page must not keep the keyboard.
            if !matches!(page.view, View::Search(_)) {
                ui.memory_mut(|m| {
                    if let Some(f) = m.focused() {
                        m.surrender_focus(f)
                    }
                });
            }
        }
        let t = if env.cfg.reduce_motion {
            1.0
        } else {
            theme::ease_out((now - self.shown_since) as f32 / 0.28)
        };
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        // New pages float into place while fading in.
        let full = ui.max_rect();
        let mut rect = full.translate(self.shown_from * (1.0 - t));
        let playing = pb.current.as_ref().map(|c| c.item.id.clone());
        let mut leaving = self.leaving.take();
        // Under the finger the page moves aside and shows the one it came from.
        let swipe = back::swipe(ui.ctx());
        let mut under = swipe.and_then(|_| self.pages.pop());
        let cx = &mut self.cx(env, playing.as_deref());
        if let (Some(s), Some(previous)) = (swipe, under.as_mut()) {
            let at = vec2(behind(s.progress, s.from_left) * full.width(), 0.0);
            let id = UiBuilder::new().id_salt(("page", previous.id));
            let mut below = ui.new_child(id.max_rect(full.translate(at)));
            below.disable();
            crate::ui::cover::peeking(below.ctx(), true);
            show_view(&mut previous.view, &mut below, cx, pb, search);
            crate::ui::cover::peeking(below.ctx(), false);
            rect = full.translate(vec2(aside(s.progress, s.from_left) * full.width(), 0.0));
        }
        // How far along a page that the gesture sent away still is.
        let mut closing = None;
        if let Some(Leaving {
            since,
            way: Way::Aside(s),
            ..
        }) = &mut leaving
        {
            let t = theme::ease_out((now - *since.get_or_insert(now)) as f32 / 0.2);
            let gone = s.progress + (1.0 - s.progress) * t;
            rect = full.translate(vec2(behind(gone, s.from_left) * full.width(), 0.0));
            closing = Some((gone, s.from_left, t));
        }
        let mut body = ui.new_child(UiBuilder::new().id_salt(("page", page.id)).max_rect(rect));
        body.set_opacity(t);
        if swipe.is_some() {
            // Opaque, so that the page below shows only beside it.
            body.painter().rect_filled(rect, 0.0, theme::bg());
        }
        show_view(&mut page.view, &mut body, cx, pb, search);
        // What was closed goes over the page it came from: the search down, the others aside.
        if let Some(Leaving {
            page: closed,
            since,
            way,
        }) = &mut leaving
        {
            // The gesture's page goes on sideways and stays solid, the search goes down and fades.
            let (at, faded, done) = match closing {
                Some((gone, from_left, t)) => {
                    let at = vec2(aside(gone, from_left) * full.width(), 0.0);
                    (at, 1.0, t >= 1.0)
                }
                None => {
                    let t = theme::ease_out((now - *since.get_or_insert(now)) as f32 / 0.24);
                    (vec2(0.0, 72.0 * t), 1.0 - t, t >= 1.0)
                }
            };
            if done || cx.cfg.reduce_motion {
                leaving = None;
            } else if *way != Way::Open {
                let rect = full.translate(at);
                let ground = if *way == Way::Down { full } else { rect };
                ui.painter()
                    .rect_filled(ground, 0.0, theme::alpha(theme::bg(), faded));
                let id = UiBuilder::new().id_salt(("page", closed.id)).max_rect(rect);
                let mut over = ui.new_child(id);
                over.disable();
                over.set_opacity(faded);
                show_view(&mut closed.view, &mut over, cx, pb, search);
                ui.ctx().request_repaint();
            }
        }
        crate::ui::cover::draw(ui.ctx(), cx.images, cx.client);
        self.leaving = leaving;
        self.pages.extend(under);
        self.pages.push(page);
    }

    // --- Playback requests ---

    pub fn play(&mut self, rt: &Rt, item: Item, from_start: bool, shuffled: bool) {
        let client = self.client.clone();
        let how = if shuffled { How::Shuffled } else { How::Now };
        self.resolving =
            rt.load(async move { Ok((resolve::queue(client, item, from_start).await?, how)) });
    }

    pub fn play_queue(
        &mut self,
        cfg: &Config,
        rt: &Rt,
        pb: &mut Playback,
        mut q: Queue,
        shuffled: bool,
    ) {
        if q.items.is_empty() {
            return;
        }
        if shuffled {
            crate::playback::shuffle(&mut q.items);
            (q.index, q.start) = (0, 0.0);
        }
        if self.sync.active() {
            // Everybody, including us, starts once the server announces the new queue.
            let (c, ids) = (
                self.client.clone(),
                q.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
            );
            rt.spawn(async move { drop(c.sync_queue(&ids, q.index, q.start).await) });
        } else {
            pb.play(&self.client, cfg, q);
        }
    }

    pub fn enqueue(&mut self, rt: &Rt, item: Item, next: bool) {
        let client = self.client.clone();
        let how = if next { How::Next } else { How::Last };
        self.resolving = rt.load(async move {
            let mut q = resolve::queue(client, item.clone(), true).await?;
            // An episode or song on its own means just that one, not the rest of the season.
            if q.items.get(q.index).is_some_and(|i| i.id == item.id) {
                q.items = vec![q.items.swap_remove(q.index)];
                q.index = 0;
            }
            Ok((q, how))
        });
    }

    /// Every song of `from` in random order, without an end.
    pub fn shuffle_all(&mut self, rt: &Rt, from: Box<ItemQuery>) {
        let client = self.client.clone();
        self.resolving = rt.load(async move {
            let items = client.items(&from).await?.items;
            Ok((
                Queue {
                    items,
                    index: 0,
                    start: 0.0,
                },
                How::Endless(from),
            ))
        });
    }

    pub fn mix(&mut self, rt: &Rt, item: &Item) {
        let (client, id) = (self.client.clone(), item.id.clone());
        self.resolving = rt.load(async move {
            Ok((
                Queue {
                    items: client.instant_mix(&id).await?,
                    index: 0,
                    start: 0.0,
                },
                How::Now,
            ))
        });
    }

    /// Goes on with what was watched last, for the menu of the taskbar button.
    pub fn resume_last(&mut self, rt: &Rt) {
        let client = self.client.clone();
        self.resolving = rt.load(async move {
            let last = client.resume(1).await?.into_iter().next();
            let queue = match last {
                Some(item) => resolve::queue(client, item, false).await?,
                None => Queue::default(),
            };
            Ok((queue, How::Now))
        });
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// True once after the server said that its library changed.
    pub fn library_changed(&mut self) -> bool {
        std::mem::take(&mut self.library_news)
    }

    pub fn is_resolving(&self) -> bool {
        self.resolving.is_pending()
    }

    pub fn configure(&mut self, rt: &Rt, c: serde_json::Map<String, serde_json::Value>) {
        self.me.configuration.clone_from(&c);
        let client = self.client.clone();
        let job = rt.load(async move { client.set_configuration(&c).await });
        self.edits.push((job, None));
    }

    // --- Watched and favorite ---

    /// Shows the change at once and takes it back if the server refuses it.
    pub fn mark(&mut self, rt: &Rt, item: &Item, change: Change, noted: Option<Noted>) {
        let before = self.data.get(&item.id).unwrap_or(&item.user_data).clone();
        let mut after = before.clone();
        change.apply(&mut after);
        self.data.insert(item.id.clone(), after.clone());
        let (c, id, turn) = (self.client.clone(), item.id.clone(), self.writing.clone());
        let job = rt.load(async move {
            let _turn = turn.lock().await;
            match change {
                Change::Favorite(on) => c.set_favorite(&id, on).await,
                Change::Played(on) => c.set_played(&id, on).await,
                Change::Likes(likes) => c.set_likes(&id, likes).await,
            }
        });
        let edit = Edit {
            item: item.id.clone(),
            before,
            after,
            noted,
        };
        self.edits.push((job, Some(edit)));
    }

    /// The server's thumb of a title follows what was said about it. Call before noting it here.
    pub fn rate(
        &mut self,
        rt: &Rt,
        noted: &crate::discovery::Discovery,
        account: &str,
        item: &Item,
        about: &Ident,
        opinion: Option<Opinion>,
    ) {
        let likes = match opinion {
            Some(Opinion::More) => Some(true),
            Some(Opinion::Less) => Some(false),
            _ => None,
        };
        let had = self.data.get(&item.id).unwrap_or(&item.user_data).likes;
        if had != likes {
            self.rated = Some((item.clone(), had));
            let before = (
                about.clone(),
                item.genres.clone(),
                noted.about(account, about),
            );
            self.mark(rt, item, Change::Likes(likes), Some(before));
        }
    }

    /// Something else was said since: "Undo" is about that now.
    pub fn forget_rating(&mut self) {
        self.rated = None;
    }

    pub fn undo_rating(&mut self, rt: &Rt) {
        if let Some((item, likes)) = self.rated.take() {
            self.mark(rt, &item, Change::Likes(likes), None);
        }
    }

    pub fn refresh_soon(&mut self, now: f64, delay: f64) {
        let at = now + delay;
        self.refresh_at = Some(self.refresh_at.map_or(at, |t| t.min(at)));
    }

    // --- Every frame ---

    pub fn tick(
        &mut self,
        now: f64,
        rt: &Rt,
        cfg: &mut Config,
        pb: &mut Playback,
        island: &mut Island,
        actions: &mut Vec<Action>,
    ) {
        if let Some(at) = self.refresh_at {
            if now >= at {
                self.refresh_at = None;
                self.refreshed = now;
                self.epoch += 1;
            } else {
                rt.ctx
                    .request_repaint_after(std::time::Duration::from_secs_f64(at - now));
            }
        }
        self.answers(cfg, island);
        let mut done = false;
        let account = cfg.account_key();
        self.edits.retain_mut(|(job, edit)| match job.take() {
            Some(Err(e)) => {
                island.toast(crate::i18n::error(&e), icon::WARNING_CIRCLE);
                if let Some(edit) = edit
                    && take_back(&mut self.data, edit)
                    && let Some((about, genres, opinion)) = edit.noted.take()
                {
                    cfg.discovery.restore(&account, about, &genres, opinion);
                    actions.push(Action::NotSaid);
                }
                false
            }
            Some(Ok(())) => {
                done = true;
                false
            }
            None => true,
        });
        if done {
            self.refresh_soon(now, 0.3);
        }
        match self.resolving.take() {
            Some(Ok((q, how))) => match how {
                _ if q.items.is_empty() => {
                    island.toast(tr("There is nothing to play here"), icon::INFO)
                }
                How::Next | How::Last if pb.current.is_some() => {
                    let text = if how == How::Next {
                        tr("Plays next")
                    } else {
                        tr("Added to queue")
                    };
                    island.toast(text, icon::QUEUE);
                    pb.enqueue(q.items, how == How::Next);
                }
                How::Endless(from) if !self.sync.active() => {
                    pb.play_endless(&self.client, cfg, q, *from);
                }
                _ => self.play_queue(cfg, rt, pb, q, how == How::Shuffled),
            },
            Some(Err(e)) => island.toast(crate::i18n::error(&e), icon::WARNING_CIRCLE),
            None => {}
        }
        while let Ok(e) = self.events.try_recv() {
            self.on_event(e, now, rt, cfg, pb, island, actions);
        }
        if let Some(text) = self.sync.tick(rt, &self.client, cfg, pb) {
            island.toast(text, icon::WARNING_CIRCLE);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_event(
        &mut self,
        e: ServerEvent,
        now: f64,
        rt: &Rt,
        cfg: &mut Config,
        pb: &mut Playback,
        island: &mut Island,
        actions: &mut Vec<Action>,
    ) {
        match e {
            ServerEvent::Connected => {
                // The server forgets capabilities together with the session.
                let c = self.client.clone();
                rt.spawn(async move { drop(c.announce().await) });
                self.sync.reconnected(rt, &self.client);
            }
            ServerEvent::Disconnected => {
                if self.sync.active() {
                    self.sync.lost();
                    (pb.group, pb.playlist_item, pb.hold) = (None, None, false);
                    island.toast(tr("Lost connection to the group"), icon::WARNING_CIRCLE);
                }
            }
            ServerEvent::LibraryChanged => {
                self.library_news = true;
                // Library scans send many of these.
                let delay = (self.refreshed + 30.0 - now).max(2.0);
                self.refresh_soon(now, delay);
            }
            ServerEvent::TimersChanged => self.refresh_soon(now, 1.0),
            ServerEvent::UserData(list) => {
                for d in list {
                    self.data.insert(d.item_id.clone(), d);
                }
            }
            ServerEvent::Sync(u) => {
                if let Some(text) = self.sync.on_update(u, rt, &self.client, pb) {
                    island.toast(text, icon::USERS_THREE);
                }
            }
            ServerEvent::SyncCommand(c) => self.sync.on_command(c),
            ServerEvent::Play {
                items,
                index,
                start,
                command,
            } => {
                let c = self.client.clone();
                self.resolving = rt.load(async move {
                    let how = match command.as_str() {
                        "PlayNext" => How::Next,
                        "PlayLast" => How::Last,
                        "PlayShuffle" => How::Shuffled,
                        _ => How::Now,
                    };
                    let items = match (command.as_str(), items.first()) {
                        ("PlayInstantMix", Some(id)) => c.instant_mix(id).await?,
                        _ => c.items_by_id(&items).await?,
                    };
                    // A series or album sent from another device stands for its contents.
                    if let [only] = &items[..]
                        && how == How::Now
                        && start == 0.0
                    {
                        return Ok((resolve::queue(c, only.clone(), true).await?, how));
                    }
                    Ok((
                        Queue {
                            items,
                            index,
                            start,
                        },
                        how,
                    ))
                });
            }
            ServerEvent::Playstate { command, position } => match command.as_str() {
                "Pause" => pb.set_paused(true),
                "Unpause" => pb.set_paused(false),
                "PlayPause" => pb.set_paused(!pb.state.paused),
                "Stop" => pb.stop(&self.client),
                "Seek" => pb.seek(position),
                "NextTrack" => pb.next(&self.client, cfg),
                "PreviousTrack" => pb.previous(&self.client, cfg),
                "Rewind" => pb.seek(pb.state.position - f64::from(cfg.skip_back)),
                "FastForward" => pb.seek(pb.state.position + f64::from(cfg.skip_forward)),
                _ => {}
            },
            ServerEvent::General { name, args } => {
                let number = |k: &str| args.get(k).and_then(|v| v.parse::<f64>().ok());
                match name.as_str() {
                    "VolumeUp" => pb.set_volume(cfg, pb.state.volume + 5.0),
                    "VolumeDown" => pb.set_volume(cfg, pb.state.volume - 5.0),
                    "SetVolume" => {
                        if let Some(v) = number("Volume") {
                            pb.set_volume(cfg, v.clamp(0.0, 100.0));
                        }
                    }
                    "Mute" => pb.set_muted(true),
                    "Unmute" => pb.set_muted(false),
                    "ToggleMute" => pb.set_muted(!pb.state.muted),
                    "SetAudioStreamIndex" => {
                        if let Some(i) = number("Index") {
                            pb.set_audio(&self.client, cfg, i as i32);
                        }
                    }
                    "SetSubtitleStreamIndex" => {
                        if let Some(i) = number("Index") {
                            pb.set_subtitle(&self.client, cfg, (i >= 0.0).then_some(i as i32));
                        }
                    }
                    "DisplayMessage" => {
                        let text = ["Header", "Text"]
                            .iter()
                            .filter_map(|k| args.get(*k))
                            .filter(|t| !t.is_empty())
                            .cloned();
                        island.toast(text.collect::<Vec<_>>().join(": "), icon::CHAT_CIRCLE);
                    }
                    "GoHome" => actions.push(Action::Go(Route::Home)),
                    "GoToSearch" => actions.push(Action::Go(Route::Search)),
                    "GoToSettings" => actions.push(Action::Go(Route::Settings)),
                    "ToggleFullscreen" => actions.push(Action::ToggleFullscreen),
                    "ToggleStats" => actions.push(Action::ToggleStats),
                    "DisplayContent" => {
                        if let Some(id) = args.get("ItemId") {
                            let item = Item {
                                id: id.clone(),
                                name: args.get("ItemName").cloned().unwrap_or_default(),
                                ..Default::default()
                            };
                            actions.push(Action::Go(Route::Detail(item)));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_change_is_taken_back_unless_something_newer_stands() {
        let before = UserData::default();
        let mut after = before.clone();
        Change::Likes(Some(true)).apply(&mut after);
        let edit = Edit {
            item: "film".into(),
            before: before.clone(),
            after: after.clone(),
            noted: None,
        };
        let mut data = HashMap::from([("film".to_owned(), after.clone())]);
        assert!(take_back(&mut data, &edit));
        assert_eq!(data["film"], before);
        // A second click came in between: that one stays.
        let mut newer = after.clone();
        Change::Likes(Some(false)).apply(&mut newer);
        data.insert("film".into(), newer.clone());
        assert!(!take_back(&mut data, &edit));
        assert_eq!(data["film"], newer);
    }
}
