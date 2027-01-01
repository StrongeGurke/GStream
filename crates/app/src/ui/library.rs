//! Browsing a library, genre, studio or the favorites with sorting and filters.

use crate::i18n::{tr, tr_with};
use std::collections::HashMap;

use eframe::egui::{
    self, PopupCloseBehavior, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::models::{Filters, Item, ItemList, Kind};
use gstream_api::{ItemQuery, SortBy};

use super::motion;
use super::widgets::{self as w, Art, Row, chip, empty, failed, grid, pill, spinner};
use crate::cx::{Action, Cx, Route};
use crate::pins::{self, Filter, Pin};
use crate::task::Load;
use crate::theme::{self};

const PAGE: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Items,
    Artists,
    Genres,
    Upcoming,
}

struct Tab {
    name: &'static str,
    source: Source,
    query: ItemQuery,
    art: Art,
    /// Rows instead of cards.
    list: bool,
}

pub struct Library {
    title: String,
    /// Under which the chosen order is remembered, empty if it isn't.
    key: String,
    /// Tab whose remembered order was applied.
    restored: Option<usize>,
    tabs: Vec<Tab>,
    tab: usize,
    query: ItemQuery,
    pages: HashMap<usize, Load<ItemList>>,
    total: Option<usize>,
    filters: Load<Filters>,
    simple: Load<Vec<Item>>,
    surprise: Load<Vec<Item>>,
    music: bool,
    generation: u64,
}

/// Every song of the view, in random order: everything that was filtered stays.
fn shuffled(view: &ItemQuery) -> ItemQuery {
    ItemQuery {
        kinds: "Audio",
        recursive: true,
        sort: SortBy::Random,
        descending: false,
        start: 0,
        letter: None,
        limit: 100,
        count: false,
        ..view.clone()
    }
}

fn tab(name: &'static str, kinds: &'static str, art: Art, base: &ItemQuery) -> Tab {
    Tab {
        name,
        source: Source::Items,
        query: ItemQuery {
            kinds,
            ..base.clone()
        },
        art,
        list: false,
    }
}

/// The tree as it is on the server.
fn folders(name: &'static str, base: &ItemQuery) -> Tab {
    let q = ItemQuery {
        recursive: false,
        ..base.clone()
    };
    tab(name, "", Art::Wide, &q)
}

impl Library {
    pub fn new(view: &Item) -> Self {
        let base = ItemQuery {
            parent: view.id.clone(),
            ..Default::default()
        };
        let favorite = ItemQuery {
            favorite: true,
            ..base.clone()
        };
        let special = |name, source, art| Tab {
            name,
            source,
            query: base.clone(),
            art,
            list: false,
        };
        let tabs = match view.collection_type.as_str() {
            "movies" => vec![
                tab(tr("Movies"), "Movie", Art::Poster, &base),
                tab(
                    tr("Collections"),
                    "BoxSet",
                    Art::Poster,
                    &ItemQuery {
                        parent: String::new(),
                        ..base.clone()
                    },
                ),
                tab(tr("Favorites"), "Movie", Art::Poster, &favorite),
                special(tr("Genres"), Source::Genres, Art::Wide),
            ],
            "tvshows" => vec![
                tab(tr("Shows"), "Series", Art::Poster, &base),
                special(tr("Upcoming"), Source::Upcoming, Art::Wide),
                tab(tr("Favorites"), "Series", Art::Poster, &favorite),
                special(tr("Genres"), Source::Genres, Art::Wide),
            ],
            "music" => vec![
                tab(tr("Albums"), "MusicAlbum", Art::Square, &base),
                special(tr("Artists"), Source::Artists, Art::Square),
                Tab {
                    list: true,
                    ..tab(tr("Songs"), "Audio", Art::Square, &base)
                },
                Tab {
                    list: true,
                    ..tab(tr("Favorites"), "Audio", Art::Square, &favorite)
                },
                special(tr("Genres"), Source::Genres, Art::Wide),
            ],
            "musicvideos" => vec![tab(tr("Music videos"), "MusicVideo", Art::Wide, &base)],
            "boxsets" => vec![tab(tr("Collections"), "BoxSet", Art::Poster, &base)],
            "playlists" => vec![tab(tr("Playlists"), "Playlist", Art::Square, &base)],
            "books" => vec![
                tab(tr("Books"), "Book", Art::Poster, &base),
                tab(tr("Audiobooks"), "AudioBook", Art::Square, &base),
                folders(tr("Folders"), &base),
                tab(tr("Favorites"), "Book,AudioBook", Art::Poster, &favorite),
            ],
            "homevideos" | "photos" => vec![
                folders(tr("Folders"), &base),
                tab(tr("Photos"), "Photo", Art::Square, &base),
                tab(tr("Videos"), "Video", Art::Wide, &base),
                tab(tr("Favorites"), "Photo,Video", Art::Square, &favorite),
            ],
            // Mixed folders are browsed as folders.
            _ => vec![folders(tr("All"), &base)],
        };
        Self {
            key: view.id.clone(),
            ..Self::with_tabs(view.name.clone(), tabs, view.collection_type == "music")
        }
    }

    pub fn genre(name: &str, parent: &str, music: bool) -> Self {
        let base = ItemQuery {
            genre: name.into(),
            parent: parent.into(),
            ..Default::default()
        };
        let tabs = if music {
            vec![
                tab(tr("Albums"), "MusicAlbum", Art::Square, &base),
                Tab {
                    list: true,
                    ..tab(tr("Songs"), "Audio", Art::Square, &base)
                },
            ]
        } else {
            vec![
                tab(tr("Movies"), "Movie", Art::Poster, &base),
                tab(tr("Shows"), "Series", Art::Poster, &base),
            ]
        };
        Self::with_tabs(name.into(), tabs, music)
    }

    pub fn studio(id: &str, name: &str) -> Self {
        let base = ItemQuery {
            studio: id.into(),
            ..Default::default()
        };
        Self::with_tabs(
            name.into(),
            vec![tab(tr("All"), "Movie,Series", Art::Poster, &base)],
            false,
        )
    }

    pub fn favorites() -> Self {
        let base = ItemQuery {
            favorite: true,
            ..Default::default()
        };
        let tabs = vec![
            tab(tr("Movies"), "Movie", Art::Poster, &base),
            tab(tr("Shows"), "Series", Art::Poster, &base),
            tab(tr("Episodes"), "Episode", Art::Wide, &base),
            tab(tr("Albums"), "MusicAlbum", Art::Square, &base),
            Tab {
                list: true,
                ..tab(tr("Songs"), "Audio", Art::Square, &base)
            },
            tab(tr("Artists"), "MusicArtist", Art::Square, &base),
            tab(tr("Collections"), "BoxSet", Art::Poster, &base),
            tab(tr("Playlists"), "Playlist", Art::Square, &base),
        ];
        Self {
            key: "favorites".into(),
            ..Self::with_tabs(tr("Favorites").into(), tabs, false)
        }
    }

    pub fn history() -> Self {
        let base = ItemQuery {
            played: Some(true),
            sort: SortBy::DatePlayed,
            descending: true,
            ..Default::default()
        };
        let tabs = vec![
            tab(tr("Everything"), "Movie,Episode,Video", Art::Wide, &base),
            tab(tr("Movies"), "Movie", Art::Poster, &base),
            tab(tr("Episodes"), "Episode", Art::Wide, &base),
            Tab {
                list: true,
                ..tab(tr("Songs"), "Audio", Art::Square, &base)
            },
        ];
        Self::with_tabs(tr("History").into(), tabs, false)
    }

    fn with_tabs(title: String, tabs: Vec<Tab>, music: bool) -> Self {
        let query = tabs[0].query.clone();
        Self {
            title,
            key: String::new(),
            restored: None,
            tabs,
            tab: 0,
            query,
            pages: HashMap::new(),
            total: None,
            filters: Load::Idle,
            simple: Load::Idle,
            surprise: Load::Idle,
            music,
            generation: 0,
        }
    }

    fn sort_key(&self) -> String {
        format!("{}/{}", self.key, self.tabs[self.tab].name)
    }

    /// Something in it was deleted.
    pub fn refresh(&mut self) {
        self.reset();
    }

    fn reset(&mut self) {
        self.pages.clear();
        self.total = None;
        self.simple = Load::Idle;
        self.generation += 1;
    }

    fn load_page(&mut self, cx: &Cx, n: usize) {
        if self.pages.contains_key(&n) {
            return;
        }
        let q = ItemQuery {
            start: n * PAGE,
            limit: PAGE,
            ..self.query.clone()
        };
        let (client, artists) = (
            cx.client.clone(),
            self.tabs[self.tab].source == Source::Artists,
        );
        let load = cx.rt.fetch(async move {
            if artists {
                client.album_artists(&q).await
            } else {
                client.items(&q).await
            }
        });
        self.pages.insert(n, load);
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.restored != Some(self.tab) {
            self.restored = Some(self.tab);
            if let Some((sort, descending)) = cx.cfg.sorting.get(&self.sort_key()) {
                (self.query.sort, self.query.descending) = (*sort, *descending);
            }
        }
        let source = self.tabs[self.tab].source;
        let mut error = None;
        for l in self.pages.values_mut() {
            l.poll();
            match l {
                Load::Ready(l) => self.total = Some(l.total_record_count),
                Load::Failed(e) => error = Some(e.clone()),
                _ => {}
            }
        }
        self.simple.poll();
        if let Load::Failed(e) = &self.simple {
            error = Some(e.clone());
        }
        let paged = matches!(source, Source::Items | Source::Artists);
        if paged {
            self.load_page(cx, 0);
        } else if self.simple.is_idle() {
            let (client, parent) = (cx.client.clone(), self.query.parent.clone());
            self.simple = cx.rt.fetch(async move {
                if source == Source::Upcoming {
                    client.upcoming().await
                } else {
                    client.genres(&parent).await
                }
            });
        }

        let full = ui.max_rect();
        let id = ui.scope_id().with(("library", self.tab, self.generation));
        let by_name = self.query.sort == SortBy::Name && !self.query.descending;
        let index = paged
            && by_name
            && (self.total.is_some_and(|t| t > 60) || self.query.letter.is_some())
            && full.height() > 520.0;
        // On a phone the letters would lie on the covers.
        let beside = if index && super::TOUCH { 20.0 } else { 0.0 };
        let scrolled = ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink(false)
            .show(ui, |ui| {
                let margin = egui::Margin {
                    left: theme::MARGIN as i8,
                    right: (theme::MARGIN + beside) as i8,
                    top: theme::top() as i8,
                    bottom: 0,
                };
                egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    self.header(ui, cx, paged);
                    ui.add_space(12.0);
                    let key = (&self.title.clone(), self.tab, self.generation);
                    // A scope of its own, but no movement: only what is above changes visibly.
                    ui.push_id(key, |ui| {
                        if let Some(e) = &error {
                            if failed(ui, e) {
                                self.reset();
                            }
                        } else if paged {
                            self.paged(ui, cx);
                        } else if let Some(items) = self.simple.ready() {
                            if items.is_empty() {
                                empty(
                                    ui,
                                    icon::TRAY,
                                    tr("Nothing here yet"),
                                    tr("New content shows up automatically."),
                                );
                            } else if source == Source::Genres {
                                genres(ui, cx, items, &self.query.parent, self.music);
                            } else {
                                grid(ui, cx, items.len(), Art::Wide, |i| items.get(i), |_| {});
                            }
                        } else {
                            spinner(ui);
                        }
                    });
                });
                super::widgets::page_end(ui);
            });
        super::touch::page(ui, &scrolled);
        if index {
            self.alphabet(ui, full);
        }
    }

    fn header(&mut self, ui: &mut Ui, cx: &mut Cx, paged: bool) {
        w::page_head(ui, "library", &self.title, self.total.filter(|_| paged));
        ui.add_space(2.0);
        // Another library has other tabs: they turn into each other where they are.
        self.choices(ui, cx, paged);
    }

    fn choices(&mut self, ui: &mut Ui, cx: &mut Cx, paged: bool) {
        let names: Vec<(usize, &str)> = self.tabs.iter().map(|t| t.name).enumerate().collect();
        let mut tab = self.tab;
        // A phone has the tabs on one line and what sorts and filters on the next.
        let stacked = super::phone(ui.available_width(), 600.0);
        let changed = if stacked {
            let many = names.len() > 1;
            let changed = many && motion::tabs(ui, "library", &mut tab, &names);
            if paged {
                ui.horizontal_wrapped(|ui| self.controls(ui, cx));
            }
            changed
        } else {
            ui.horizontal_wrapped(|ui| {
                let mut changed = false;
                if names.len() > 1 {
                    changed = motion::tabs_in_row(ui, "library", &mut tab, &names);
                    ui.add_space(14.0);
                }
                if paged {
                    self.controls(ui, cx);
                }
                changed
            })
            .inner
        };
        if changed {
            self.tab = tab;
            self.query = self.tabs[tab].query.clone();
            self.filters = Load::Idle;
            self.reset();
        }
    }

    fn controls(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.music
            && !self.query.parent.is_empty()
            && w::chip_with(ui, icon::SHUFFLE, tr("Shuffle all"), "", false).clicked()
        {
            cx.act(Action::ShuffleAll(Box::new(shuffled(&self.query))));
        }
        let before = self.query.clone();
        let current = SortBy::MENU
            .iter()
            .find(|(s, _)| *s == self.query.sort)
            .map_or(tr("Name"), |(_, n)| n);
        let arrow = if self.query.descending {
            icon::SORT_DESCENDING
        } else {
            icon::SORT_ASCENDING
        };
        motion::menu(&w::chip_with(ui, arrow, current, "", false)).show(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let kinds = self.query.kinds;
            for (sort, name) in SortBy::MENU.into_iter().filter(|(s, _)| s.fits(kinds)) {
                if w::choice(ui, "", name, sort == self.query.sort) {
                    self.query.sort = sort;
                    self.query.letter = None;
                    // The useful end first: newest, best, longest.
                    self.query.descending = !matches!(
                        sort,
                        SortBy::Name
                            | SortBy::Random
                            | SortBy::Album
                            | SortBy::Artist
                            | SortBy::ParentalRating
                    );
                }
            }
            ui.separator();
            if w::entry(
                ui,
                icon::ARROWS_DOWN_UP,
                if self.query.descending {
                    tr("Ascending")
                } else {
                    tr("Descending")
                },
            ) {
                self.query.descending = !self.query.descending;
            }
        });

        let q = &self.query;
        let base = &self.tabs[self.tab].query;
        let active = usize::from(q.genre != base.genre)
            + usize::from(q.year.is_some())
            + usize::from(!q.rating.is_empty())
            + usize::from(q.played != base.played)
            + usize::from(q.favorite != base.favorite)
            + usize::from(q.started)
            + usize::from(!q.tag.is_empty())
            + usize::from(!q.status.is_empty())
            + usize::from(q.min_rating.is_some())
            + usize::from(q.uhd)
            + usize::from(q.subtitles)
            + usize::from(!q.language.is_empty());
        let label = if active > 0 {
            tr_with("Filters · {active}", &[("active", &active)])
        } else {
            tr("Filters").to_owned()
        };
        let button = w::chip_with(ui, icon::FUNNEL, &label, "", active > 0);
        if button.clicked() && self.filters.is_idle() {
            let (client, parent, kinds) = (
                cx.client.clone(),
                self.query.parent.clone(),
                self.query.kinds,
            );
            self.filters = cx
                .rt
                .fetch(async move { client.filters(&parent, kinds).await });
        }
        self.filters.poll();
        motion::menu(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .width(420.0)
            .show(|ui| {
                ui.set_width(420.0);
                ScrollArea::vertical()
                    .max_height(440.0)
                    .min_scrolled_height(440.0)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(8.0)
                            .show(ui, |ui| self.filter_menu(ui))
                    });
            });
        if active > 0
            && w::chip_with(ui, icon::X, "", "", false)
                .on_hover_text(tr("Clear filters"))
                .clicked()
        {
            let base = self.tabs[self.tab].query.clone();
            self.query = ItemQuery {
                sort: self.query.sort,
                descending: self.query.descending,
                ..base
            };
        }
        self.keep(ui, cx, active > 0);
        // Photos start as a show, everything else can be left to chance.
        let kinds = self.query.kinds;
        let parent = Item {
            id: self.query.parent.clone(),
            name: self.title.clone(),
            kind: Kind::PhotoAlbum,
            ..Default::default()
        };
        if (self.has_photos() || kinds == "Photo")
            && w::chip_with(ui, icon::SLIDESHOW, tr("Slideshow"), "", false).clicked()
        {
            cx.act(Action::Photos {
                from: parent,
                slideshow: true,
            });
        }
        if matches!(
            kinds,
            "Movie" | "Series" | "Movie,Series" | "MusicAlbum" | "Book"
        ) && self.total.is_some_and(|t| t > 1)
        {
            let dice = w::round(ui, icon::DICE_FIVE, tr("Surprise me"), 34.0, false);
            if dice.clicked() {
                let (client, q) = (
                    cx.client.clone(),
                    ItemQuery {
                        sort: SortBy::Random,
                        limit: 1,
                        count: false,
                        ..self.query.clone()
                    },
                );
                self.surprise = cx
                    .rt
                    .fetch(async move { Ok(client.items(&q).await?.items) });
            }
        }
        match self.surprise.take() {
            Some(Ok(items)) => {
                if let Some(i) = items.into_iter().next() {
                    cx.go(Route::Detail(i));
                }
            }
            Some(Err(e)) => cx.act(Action::Toast(crate::i18n::error(&e))),
            None => {}
        }
        if self.tabs[self.tab].list && pill(ui, icon::SHUFFLE, tr("Shuffle"), false).clicked() {
            let (client, q) = (
                cx.client.clone(),
                ItemQuery {
                    sort: SortBy::Random,
                    limit: 300,
                    ..self.query.clone()
                },
            );
            self.simple = cx
                .rt
                .fetch(async move { Ok(client.items(&q).await?.items) });
        }
        if self.tabs[self.tab].list
            && let Some(Ok(items)) = self.simple.take()
        {
            cx.act(Action::PlayQueue { items, index: 0 });
        }
        if (self.query.sort, self.query.descending) != (before.sort, before.descending)
            && !self.key.is_empty()
        {
            let order = (self.query.sort, self.query.descending);
            cx.cfg.sorting.insert(self.sort_key(), order);
        }
        if self.query != before {
            self.reset();
        }
    }

    fn has_photos(&self) -> bool {
        let first = self.pages.get(&0).and_then(Load::ready);
        first.is_some_and(|l| l.items.iter().any(|i| i.kind == Kind::Photo))
    }

    /// Keeps the view as a row of the home page. Offered once it differs from the plain list.
    fn keep(&mut self, ui: &mut Ui, cx: &mut Cx, filtered: bool) {
        let q = &self.query;
        let chosen = filtered || !q.genre.is_empty() || q.sort != SortBy::Name || q.descending;
        if self.tabs[self.tab].source != Source::Items || !chosen {
            return;
        }
        let Some(filter) = Filter::of(q) else { return };
        let account = cx.cfg.account_key();
        let at = pins::position(&cx.cfg.pins, &account, &filter);
        let (glyph, text) = match at {
            Some(_) => (icon::CHECK, tr("On Home")),
            None => (icon::PLUS, tr("Keep on Home")),
        };
        if !w::chip_with(ui, glyph, text, "", at.is_some()).clicked() {
            return;
        }
        let said = if let Some(n) = at {
            cx.cfg.pins.remove(n);
            tr("Removed from Home").to_owned()
        } else {
            let pin = Pin {
                account,
                name: self.pin_name(),
                filter,
            };
            if pins::add(&mut cx.cfg.pins, pin) {
                let name = cx
                    .cfg
                    .pins
                    .last()
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                tr_with("On Home: {name}", &[("name", &name)])
            } else {
                tr_with(
                    "Home has room for {count} saved views. Remove one first.",
                    &[("count", &pins::MOST)],
                )
            }
        };
        cx.act(Action::Toast(said));
    }

    /// What the row is called: the library and everything that was chosen.
    fn pin_name(&self) -> String {
        let q = &self.query;
        let mut parts = vec![self.title.clone()];
        if self.tab > 0 {
            parts.push(self.tabs[self.tab].name.into());
        }
        for text in [&q.genre, &q.rating, &q.tag] {
            if !text.is_empty() {
                parts.push(text.clone());
            }
        }
        if let Some(year) = q.year {
            parts.push(year.to_string());
        }
        if let Some(decade) = q.decade {
            parts.push(format!("{decade}+"));
        }
        match q.played {
            Some(true) => parts.push(tr("Watched").into()),
            Some(false) => parts.push(tr("Unwatched").into()),
            None => {}
        }
        if q.favorite {
            parts.push(tr("Favorites").into());
        }
        if q.started {
            parts.push(tr("In progress").into());
        }
        match q.status {
            "Continuing" => parts.push(tr("Continuing").into()),
            "Ended" => parts.push(tr("Ended").into()),
            _ => {}
        }
        if q.subtitles {
            parts.push(tr("Has subtitles").into());
        }
        if let Some(rating) = q.min_rating {
            parts.push(format!("★ {rating}+"));
        }
        if q.uhd {
            parts.push("4K".into());
        }
        if !q.language.is_empty() {
            parts.push(q.language.clone());
        }
        if q.sort != SortBy::Name || q.descending {
            let sorted = SortBy::MENU.iter().find(|s| s.0 == q.sort);
            parts.extend(sorted.map(|s| tr(s.1).to_owned()));
        }
        parts.dedup();
        parts.join(" · ")
    }

    fn filter_menu(&mut self, ui: &mut Ui) {
        let q = &mut self.query;
        let section = |ui: &mut Ui, text: &str| {
            ui.label(RichText::new(text).size(12.0).color(theme::muted()))
        };
        section(ui, tr("Status"));
        ui.horizontal_wrapped(|ui| {
            let video = matches!(q.kinds, "Movie" | "Series" | "Episode" | "Video");
            if q.kinds == "Movie" && chip(ui, tr("In progress"), q.started).clicked() {
                q.started = !q.started;
            }
            let names = if video {
                [tr("Unwatched"), tr("Watched")]
            } else {
                [tr("New to you"), tr("Played")]
            };
            for (name, value) in names.into_iter().zip([Some(false), Some(true)]) {
                if chip(ui, name, q.played == value).clicked() {
                    q.played = if q.played == value { None } else { value };
                }
            }
            if chip(ui, tr("Favorites"), q.favorite).clicked() {
                q.favorite = !q.favorite;
            }
        });
        if q.kinds == "Series" {
            section(ui, tr("Series"));
            ui.horizontal_wrapped(|ui| {
                for (name, status) in [(tr("Continuing"), "Continuing"), (tr("Ended"), "Ended")] {
                    if chip(ui, name, q.status == status).clicked() {
                        q.status = if q.status == status { "" } else { status };
                    }
                }
            });
        }
        if q.kinds == "Movie" {
            section(ui, tr("Media"));
            ui.horizontal_wrapped(|ui| {
                if chip(ui, "4K", q.uhd).clicked() {
                    q.uhd = !q.uhd;
                }
                if chip(ui, tr("Has subtitles"), q.subtitles).clicked() {
                    q.subtitles = !q.subtitles;
                }
            });
        }
        if matches!(q.kinds, "Movie" | "Series" | "Movie,Series") {
            section(ui, tr("Community rating"));
            ui.horizontal_wrapped(|ui| {
                for r in [5, 6, 7, 8, 9] {
                    if chip(ui, &format!("{r}+"), q.min_rating == Some(r)).clicked() {
                        q.min_rating = (q.min_rating != Some(r)).then_some(r);
                    }
                }
            });
        }
        let Some(f) = self.filters.ready() else {
            if self.filters.is_pending() {
                w::spinner_small(ui);
            }
            return;
        };
        let text_filter = |ui: &mut Ui, name: &str, options: &[String], value: &mut String| {
            if options.is_empty() {
                return;
            }
            section(ui, name);
            ui.horizontal_wrapped(|ui| {
                for o in options {
                    if chip(ui, o, value == o).clicked() {
                        *value = if value == o { String::new() } else { o.clone() };
                    }
                }
            });
        };
        text_filter(ui, tr("Genres"), &f.genres, &mut q.genre);
        text_filter(
            ui,
            tr("Parental rating"),
            &f.official_ratings,
            &mut q.rating,
        );
        // Some libraries have thousands of tags.
        text_filter(ui, tr("Tags"), &f.tags[..f.tags.len().min(60)], &mut q.tag);
        if !f.audio_languages.is_empty() {
            section(ui, tr("Audio language"));
            ui.horizontal_wrapped(|ui| {
                for l in &f.audio_languages {
                    let on = q.language == l.value;
                    if chip(ui, &l.name, on).clicked() {
                        q.language = if on { String::new() } else { l.value.clone() };
                    }
                }
            });
        }
        if !f.years.is_empty() {
            section(ui, tr("Year"));
            ui.horizontal_wrapped(|ui| {
                for y in f.years.iter().rev() {
                    if chip(ui, &y.to_string(), q.year == Some(*y)).clicked() {
                        q.year = if q.year == Some(*y) { None } else { Some(*y) };
                    }
                }
            });
        }
    }

    fn paged(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(total) = self.total else {
            spinner(ui);
            return;
        };
        if total == 0 {
            empty(
                ui,
                icon::TRAY,
                tr("Nothing here"),
                tr("Try other filters, or add media to this library on your server."),
            );
            return;
        }
        let mut wanted = Vec::new();
        let t = &self.tabs[self.tab];
        let pages = &self.pages;
        let get = |i: usize| {
            pages
                .get(&(i / PAGE))
                .and_then(Load::ready)
                .and_then(|l| l.items.get(i % PAGE))
        };
        if t.list {
            const ROW: f32 = 60.0;
            let (rect, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), total as f32 * ROW),
                Sense::hover(),
            );
            let clip = ui.clip_rect();
            let first = ((clip.top() - rect.top()) / ROW).max(0.0) as usize;
            let last = (((clip.bottom() - rect.top()) / ROW).max(0.0) as usize + 1).min(total);
            for i in first..last {
                let Some(item) = get(i) else {
                    wanted.push(i / PAGE);
                    continue;
                };
                let cell = egui::Rect::from_min_size(
                    pos2(rect.left(), rect.top() + i as f32 * ROW),
                    vec2(rect.width(), ROW),
                );
                let mut child = ui.new_child(UiBuilder::new().id_salt(("row", i)).max_rect(cell));
                let sub = if item.album.is_empty() {
                    item.artist_line()
                } else {
                    format!("{} · {}", item.artist_line(), item.album)
                };
                let active = cx.playing == Some(item.id.as_str());
                if (Row {
                    item,
                    number: (i + 1).to_string(),
                    sub,
                    art: true,
                    active,
                })
                .show(&mut child, cx)
                .clicked()
                {
                    // Continue with the songs that follow, as far as they are loaded.
                    let start = i / PAGE * PAGE;
                    let items: Vec<Item> = (start..total).map_while(get).cloned().collect();
                    cx.act(Action::PlayQueue {
                        index: i - start,
                        items,
                    });
                }
            }
        } else {
            let kinds = get(0).map(|i| i.kind);
            let art = if t.query.kinds.is_empty() {
                kinds.map_or(t.art, folder_art)
            } else {
                t.art
            };
            grid(ui, cx, total, art, get, |i| wanted.push(i / PAGE));
        }
        for n in wanted {
            self.load_page(cx, n);
        }
    }

    fn alphabet(&mut self, ui: &Ui, full: egui::Rect) {
        let letters: Vec<char> = std::iter::once('#').chain('A'..='Z').collect();
        let step = ((full.height() - 200.0) / letters.len() as f32).min(22.0);
        let top = full.center().y + 20.0 - step * letters.len() as f32 / 2.0;
        for (i, l) in letters.into_iter().enumerate() {
            let edge = if super::TOUCH { 14.0 } else { 22.0 };
            let c = pos2(full.right() - edge, top + i as f32 * step);
            let r = ui.interact(
                egui::Rect::from_center_size(c, vec2(26.0, step)),
                ui.scope_id().with(("letter", l)),
                Sense::click(),
            );
            let on = self.query.letter == Some(l);
            let lit = ui.ctx().animate_bool(r.id, on || r.hovered());
            let color = theme::faint().lerp_to_gamma(theme::text(), lit);
            let font = if on {
                theme::semibold(12.5)
            } else {
                theme::regular(11.5)
            };
            ui.painter()
                .text(c, egui::Align2::CENTER_CENTER, l, font, color);
            r.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    tr_with("Titles starting with {l}", &[("l", &l)]),
                )
            });
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.query.letter = if on { None } else { Some(l) };
                self.reset();
            }
        }
    }
}

fn folder_art(kind: Kind) -> Art {
    match kind {
        Kind::Movie | Kind::Series | Kind::Book => Art::Poster,
        k => Art::of(k),
    }
}

/// Colorful tiles would clash with the theme, so genres are quiet outlined cards.
pub fn genres(ui: &mut Ui, cx: &mut Cx, items: &[Item], parent: &str, music: bool) {
    ui.horizontal_wrapped(|ui| {
        for g in items {
            if pill(ui, "", &g.name, false).clicked() {
                cx.go(Route::Genre {
                    name: g.name.clone(),
                    parent: parent.to_owned(),
                    music,
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shuffle_all_keeps_what_was_filtered() {
        let view = ItemQuery {
            parent: "music".into(),
            genre: "Jazz".into(),
            language: "deu".into(),
            played: Some(false),
            year: Some(1999),
            letter: Some('a'),
            start: 200,
            ..Default::default()
        };
        let drawn = shuffled(&view);
        assert_eq!(
            (drawn.genre.as_str(), drawn.language.as_str()),
            ("Jazz", "deu")
        );
        assert_eq!((drawn.played, drawn.year), (Some(false), Some(1999)));
        assert_eq!(
            (drawn.kinds, drawn.sort, drawn.start, drawn.letter),
            ("Audio", SortBy::Random, 0, None)
        );
    }

    #[test]
    fn every_view_with_cards_can_be_kept() {
        let kinds = [
            "movies",
            "tvshows",
            "music",
            "musicvideos",
            "boxsets",
            "playlists",
            "books",
            "homevideos",
            "",
        ];
        let mut all: Vec<Library> = kinds
            .iter()
            .map(|k| {
                Library::new(&Item {
                    collection_type: (*k).into(),
                    ..Default::default()
                })
            })
            .collect();
        all.extend([
            Library::genre("a", "b", true),
            Library::genre("a", "b", false),
            Library::studio("a", "b"),
            Library::favorites(),
            Library::history(),
        ]);
        for library in &all {
            for tab in library.tabs.iter().filter(|t| t.source == Source::Items) {
                assert!(Filter::of(&tab.query).is_some(), "{}", tab.query.kinds);
            }
        }
    }
}
