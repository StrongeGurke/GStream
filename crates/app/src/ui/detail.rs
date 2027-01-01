//! Detail pages for movies, series, albums, people and collections.

use eframe::egui::{self, Color32, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, Kind, MediaSource};
use gstream_api::taste::Ident;
use gstream_api::{ItemQuery, SortBy, from_ticks};

use super::cover;
use super::home::{facts, scrim};
use super::motion;
use super::symbol;
use super::widgets::{
    self as w, Art, Row, card, carousel, chip, clock, empty, failed, focus_ring, grid, heading,
    layout, line, pill, round, runtime, shadowed, shelf, spinner,
};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::i18n::{tr, tr_count, tr_with};
use crate::images::Picture;
use crate::task::Load;
use crate::theme::{self, MARGIN, alpha, display, regular, semibold};

pub struct Detail {
    /// What we were opened with, shown until the full item arrives.
    seed: Item,
    item: Load<Item>,
    children: Load<Vec<Item>>,
    seasons: Load<Vec<Item>>,
    season: Option<String>,
    similar: Load<Vec<Item>>,
    extras: Load<Vec<Item>>,
    trailers: Load<Vec<Item>>,
    songs: Load<Vec<Item>>,
    /// The version somebody picked, `None` leaves it to GStream.
    version: Option<usize>,
    /// Rows of a playlist can be dragged and removed.
    editing: bool,
    /// Row being dragged.
    dragged: Option<usize>,
    edit: Load<()>,
    changed: Load<Vec<Item>>,
    epoch: u64,
    loaded: bool,
    /// When the wait for the item began.
    since: Option<f64>,
    /// Who asked for it.
    who: super::asked::Who,
}

impl Detail {
    pub fn new(seed: Item) -> Self {
        // Seasons are shown inside their series.
        let (seed, season) = if seed.kind == Kind::Season && !seed.series_id.is_empty() {
            let series = Item {
                id: seed.series_id.clone(),
                name: seed.series_name.clone(),
                kind: Kind::Series,
                ..Default::default()
            };
            (series, Some(seed.id))
        } else {
            (seed, None)
        };
        Self {
            seed,
            season,
            who: Default::default(),
            item: Load::Idle,
            children: Load::Idle,
            seasons: Load::Idle,
            similar: Load::Idle,
            extras: Load::Idle,
            trailers: Load::Idle,
            songs: Load::Idle,
            version: None,
            editing: false,
            dragged: None,
            edit: Load::Idle,
            changed: Load::Idle,
            epoch: 0,
            loaded: false,
            since: None,
        }
    }

    pub fn id(&self) -> &str {
        &self.seed.id
    }

    pub fn title(&self) -> &str {
        &self.item.ready().unwrap_or(&self.seed).name
    }

    fn load(&mut self, cx: &Cx) {
        self.loaded = true;
        self.epoch = cx.epoch;
        let id = self.seed.id.clone();
        macro_rules! fetch {
            (|$c:ident, $id:ident| $e:expr) => {{
                let ($c, $id) = (cx.client.clone(), id.clone());
                cx.rt.fetch(async move { $e.await })
            }};
        }
        self.item = fetch!(|c, id| c.item(&id));
        match self.seed.kind {
            Kind::Series => self.seasons = fetch!(|c, id| c.seasons(&id)),
            Kind::Playlist => self.children = fetch!(|c, id| c.playlist_items(&id)),
            Kind::MusicAlbum => {
                self.children = fetch!(|c, id| async {
                    let q = ItemQuery {
                        parent: id,
                        sort: SortBy::Track,
                        limit: 500,
                        ..Default::default()
                    };
                    Ok(c.items(&q).await?.items)
                });
            }
            Kind::BoxSet => {
                self.children = fetch!(|c, id| async { c.collection_items(&id).await });
            }
            Kind::Person => {
                self.children = fetch!(|c, id| async {
                    let q = ItemQuery {
                        person: id,
                        kinds: "Movie,Series",
                        sort: SortBy::ReleaseDate,
                        descending: true,
                        limit: 500,
                        ..Default::default()
                    };
                    Ok(c.items(&q).await?.items)
                });
            }
            Kind::MusicArtist => {
                self.children = fetch!(|c, id| async {
                    let q = ItemQuery {
                        artist: id,
                        kinds: "MusicAlbum",
                        sort: SortBy::ReleaseDate,
                        descending: true,
                        limit: 500,
                        ..Default::default()
                    };
                    Ok(c.items(&q).await?.items)
                });
                self.songs = fetch!(|c, id| async {
                    let q = ItemQuery {
                        artist: id,
                        kinds: "Audio",
                        sort: SortBy::PlayCount,
                        descending: true,
                        limit: 10,
                        ..Default::default()
                    };
                    Ok(c.items(&q).await?.items)
                });
            }
            _ => {}
        }
        if matches!(
            self.seed.kind,
            Kind::Movie | Kind::Series | Kind::MusicArtist | Kind::MusicAlbum
        ) {
            self.similar = fetch!(|c, id| c.similar(&id));
        }
        if matches!(self.seed.kind, Kind::Movie | Kind::Series) {
            self.extras = fetch!(|c, id| c.special_features(&id));
            self.trailers = fetch!(|c, id| c.local_trailers(&id));
        }
    }

    /// The list after it was edited; the old one stays visible until then.
    fn reload_children(&mut self, cx: &Cx) {
        let (c, id, kind) = (cx.client.clone(), self.seed.id.clone(), self.seed.kind);
        self.changed = cx.rt.fetch(async move {
            if kind == Kind::Playlist {
                return c.playlist_items(&id).await;
            }
            let q = ItemQuery {
                parent: id,
                sort: SortBy::ReleaseDate,
                recursive: false,
                limit: 500,
                ..Default::default()
            };
            Ok(c.items(&q).await?.items)
        });
    }

    fn load_season(&mut self, cx: &Cx, id: String) {
        let (c, series, season) = (cx.client.clone(), self.seed.id.clone(), id.clone());
        self.children = cx
            .rt
            .fetch(async move { c.episodes(&series, Some(&season)).await });
        self.season = Some(id);
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !self.loaded
            || (self.epoch != cx.epoch && matches!(self.seed.kind, Kind::Playlist | Kind::BoxSet))
        {
            self.load(cx);
        }
        match self.edit.take() {
            Some(Ok(())) => self.reload_children(cx),
            Some(Err(e)) => {
                cx.act(Action::Toast(crate::i18n::error(&e)));
                self.reload_children(cx);
            }
            None => {}
        }
        self.item.poll();
        if self.seasons.poll()
            && let Some(list) = self.seasons.ready()
        {
            // The asked-for season, else the first one with something left to watch.
            let open = |s: &&Item| s.index_number != Some(0) && !s.user_data.played;
            let pick = self.season.clone().or_else(|| {
                list.iter()
                    .find(open)
                    .or(list.iter().find(|s| s.index_number != Some(0)))
                    .or(list.first())
                    .map(|s| s.id.clone())
            });
            if let Some(id) = pick {
                self.load_season(cx, id);
            }
        }
        if let Some(Ok(list)) = self.changed.take() {
            self.children = Load::Ready(list);
        }
        for l in [
            &mut self.children,
            &mut self.similar,
            &mut self.extras,
            &mut self.trailers,
            &mut self.songs,
        ] {
            l.poll();
        }
        if let Load::Failed(e) = &self.item {
            if failed(ui, &e.clone()) {
                self.loaded = false;
            }
            return;
        }
        let item = self.item.ready().unwrap_or(&self.seed).clone();
        // Opened with little more than its id, only now it turns out not to be released.
        if let find @ Route::Find { .. } = w::page_of(&item) {
            cx.act(Action::Instead(find));
            return;
        }
        // Everything is known, and there is no source: better said now than after "Play".
        if self.item.ready().is_some()
            && !crate::discover::confirmed(&item)
            && let Some(title) = crate::discover::title_of(&item)
        {
            cx.act(Action::Instead(Route::Find {
                title,
                missing: Some(crate::discover::Missing::NoSource),
            }));
            return;
        }
        let scrolled = ScrollArea::vertical()
            .id_salt(("detail", &self.seed.id))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                match item.kind {
                    Kind::MusicAlbum | Kind::Playlist | Kind::Audio => self.album(ui, cx, &item),
                    Kind::Person | Kind::MusicArtist => self.person(ui, cx, &item),
                    _ => self.title_page(ui, cx, &item),
                }
                super::widgets::page_end(ui);
            });
        super::touch::page(ui, &scrolled);
        self.waiting_for_streams(ui);
    }

    /// Opening a title that is streamed makes the server look for it first, which takes a moment.
    fn waiting_for_streams(&mut self, ui: &mut Ui) {
        if !self.item.is_pending() || !crate::discover::is_streamed(&self.seed) {
            self.since = None;
            return;
        }
        let now = ui.input(|i| i.time);
        let since = *self.since.get_or_insert(now);
        if now - since < super::discover::QUIET {
            ui.ctx()
                .request_repaint_after_secs(super::discover::QUIET as f32);
            return;
        }
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, theme::alpha(theme::bg(), 0.88));
        super::discover::wait(ui, rect, &self.seed, since);
    }

    // --- Movies, series, episodes, collections ---

    fn title_page(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        self.hero(ui, cx, item);
        self.who.show(ui, cx, item);
        if item.kind == Kind::Series {
            self.episodes(ui, cx);
        }
        if item.kind == Kind::BoxSet
            && let Some(items) = self.children.ready()
        {
            let policy = &cx.me.policy;
            let may = policy.is_administrator || policy.enable_collection_management;
            margin(ui, |ui| {
                ui.horizontal(|ui| {
                    if may && w::chip_with(ui, icon::PLUS, tr("Add titles"), "", false).clicked() {
                        cx.act(Action::Dialog(Dialog::FillCollection(item.clone())));
                    }
                    if may && !items.is_empty() {
                        let text = if self.editing {
                            tr("Done")
                        } else {
                            tr("Remove titles")
                        };
                        if w::chip_with(ui, icon::MINUS, text, "", self.editing).clicked() {
                            self.editing = !self.editing;
                        }
                    }
                    if (policy.is_administrator || item.can_delete)
                        && w::chip_with(ui, icon::PENCIL_SIMPLE, tr("Edit collection"), "", false)
                            .clicked()
                    {
                        cx.act(Action::Dialog(Dialog::EditCollection(item.clone())));
                    }
                });
                ui.add_space(6.0);
                if items.is_empty() {
                    let text = tr("This collection is empty.");
                    w::wrapped(ui, text, regular(14.0), theme::muted());
                }
                if self.editing {
                    for item in items {
                        let row = |ui: &mut Ui| {
                            let r = Row {
                                item,
                                number: String::new(),
                                sub: w::labels(item).1,
                                art: true,
                                active: false,
                            };
                            if r.show(ui, cx).clicked() {
                                w::activate(cx, item);
                            }
                        };
                        if edit_row(ui, &item.id, false, row).1 {
                            let (c, id, item) =
                                (cx.client.clone(), self.seed.id.clone(), item.id.clone());
                            self.edit = cx
                                .rt
                                .load(async move { c.remove_from_collection(&id, &item).await });
                        }
                    }
                } else {
                    grid(ui, cx, items.len(), Art::Poster, |i| items.get(i), |_| {});
                }
            });
        }
        chapters(ui, cx, item);
        if !item.people.is_empty() {
            let people: Vec<Item> = item
                .people
                .iter()
                .take(40)
                .map(|p| Item {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    kind: Kind::Person,
                    image_tags: p
                        .primary_image_tag
                        .iter()
                        .map(|t| ("Primary".to_owned(), t.clone()))
                        .collect(),
                    ..Default::default()
                })
                .collect();
            const W: f32 = 118.0;
            shelf(ui, tr("Cast & crew"), W + 46.0, W, people.len(), |ui, i| {
                ui.push_id(i, |ui| {
                    let r = card(ui, cx, &people[i], W, Art::Square);
                    let p = &item.people[i];
                    let role = if p.role.is_empty() { &p.kind } else { &p.role };
                    line(
                        ui.painter(),
                        pos2(r.rect.left() + 1.0, r.rect.top() + W + 27.0),
                        role,
                        regular(12.0),
                        theme::muted(),
                        W,
                    );
                });
            });
        }
        if let Some(t) = self.trailers.ready() {
            carousel(ui, cx, tr("Trailers"), t, Art::Wide);
        }
        if let Some(x) = self.extras.ready() {
            carousel(ui, cx, tr("Extras"), x, Art::Wide);
        }
        if let Some(s) = self.similar.ready() {
            carousel(ui, cx, tr("More like this"), s, Art::Poster);
        }
        about(ui, cx, item, self.version.unwrap_or(0));
    }

    fn hero(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        let view = ui.clip_rect();
        // A phone held upright shows the very cover that was tapped, only large.
        let upright = super::phone(view.width(), 600.0)
            && view.height() > view.width()
            && item.kind != Kind::Episode;
        let art = upright
            .then(|| item.poster())
            .flatten()
            .or_else(|| item.backdrop())
            .or_else(|| item.wide());
        // Without a picture there is nothing to leave room for.
        let height = if art.is_some() || item.poster().is_some() {
            (view.height() * 0.8).clamp(430.0, 820.0)
        } else if super::phone(view.width(), 600.0) {
            // Two lines of title and two of buttons below the back button.
            460.0
        } else {
            340.0
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let p = ui.painter_at(rect);
        let shift = (view.top() - rect.top()).max(0.0) * 0.25;
        // The poster only where there is room for it.
        let poster = item
            .poster()
            .filter(|_| rect.width() > 1050.0 && item.kind != Kind::Episode);
        let h = (height * 0.5).min(360.0);
        let at = pos2(rect.left() + MARGIN, rect.bottom() - 30.0 - h);
        let framed = Rect::from_min_size(at, vec2(h / 1.5, h));
        // Where the cover that was clicked goes: into the poster, else into the background.
        let place = match (&poster, &art) {
            (Some(poster), _) => Some((framed, 16.0, poster.clone())),
            (None, Some(art)) => Some((rect, 0.0, art.clone())),
            _ => None,
        };
        let flying = place.and_then(|(rect, radius, image)| {
            let picture = Picture::Server(image);
            cover::page(
                ui.ctx(),
                cover::Place {
                    rect,
                    radius,
                    picture,
                },
            )
        });
        if let Some(art) = &art {
            let behind = rect.translate(vec2(0.0, shift));
            match flying {
                // Out of focus first, sharp as the cover arrives: a tiny picture drawn large is soft.
                Some(at) => {
                    if poster.is_some() {
                        let soft = Picture::Server(art.clone());
                        if let Some(texture) = cx.images.picture(cx.client, &soft, 40.0) {
                            let uv = crate::images::cover(texture.resolution(), behind);
                            let shape = crate::images::textured(
                                behind,
                                Default::default(),
                                &texture,
                                uv,
                                at.clamp(0.0, 1.0),
                            );
                            p.add(shape);
                        }
                        let mut sharp = p.clone();
                        sharp.multiply_opacity((at * 2.0 - 1.0).clamp(0.0, 1.0));
                        cx.images.paint(&sharp, cx.client, behind, Some(art), 0.0);
                    } else {
                        // The cover on its way lies over it and gives way as it arrives.
                        cx.images.paint(&p, cx.client, behind, Some(art), 0.0);
                    }
                }
                None => {
                    cx.images.paint(&p, cx.client, behind, Some(art), 0.0);
                }
            }
            scrim(&p, rect);
        }
        let mut left = rect.left() + MARGIN;
        if let Some(poster) = &poster {
            cx.images.paint(&p, cx.client, framed, Some(poster), 16.0);
            left += framed.width() + 32.0;
        }
        // The parts of the page follow each other, the title first.
        let key = egui::Id::unique(("hero", &item.id));
        let rise = |ui: &Ui, n: u8| {
            let t = super::motion::entrance(ui.ctx(), key.with(n), f32::from(n) * 0.04);
            let mut painter = ui.painter_at(rect);
            painter.multiply_opacity(t);
            (painter, vec2(0.0, 14.0 * (1.0 - t)), t)
        };
        let width = (rect.right() - MARGIN - left).min(720.0);
        let mut y = rect.bottom() - 30.0;

        // On a phone they take two lines.
        let lines = if super::phone(rect.width(), 600.0) {
            2.0
        } else {
            1.0
        };
        y -= (lines - 1.0) * 50.0;
        let mut buttons = ui.new_child(UiBuilder::new().id_salt("actions").max_rect(
            Rect::from_min_size(
                pos2(left, y - 44.0),
                vec2(rect.right() - MARGIN - left, lines * 50.0),
            ),
        ));
        let (_, _, shown) = rise(ui, 4);
        buttons.multiply_opacity(shown);
        buttons.horizontal_wrapped(|ui| self.actions(ui, cx, item));
        y -= 60.0;

        if let Some(s) = item.media_sources.get(self.version.unwrap_or(0)) {
            let mut badges = ui.new_child(
                UiBuilder::new()
                    .id_salt("badges")
                    .max_rect(Rect::from_min_size(pos2(left, y - 24.0), vec2(width, 24.0))),
            );
            badges.multiply_opacity(rise(ui, 3).2);
            badges.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for b in media_badges(s) {
                    badge(ui, &b);
                }
            });
            y -= 38.0;
        }
        let overview = layout(&p, &item.overview, regular(15.0), theme::text(), width, 4);
        let more = overview.elided;
        y -= overview.size().y;
        let text_rect = Rect::from_min_size(pos2(left, y), overview.size());
        let (part, down, _) = rise(ui, 2);
        shadowed(
            &part,
            text_rect.min + down,
            overview,
            alpha(theme::text(), 0.88),
        );
        if more {
            let r = ui
                .interact(text_rect, ui.scope_id().with("overview"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Read the full description"))
            });
            focus_ring(&p, &r, text_rect.expand(4.0), 6.0);
            if r.clicked() {
                cx.act(Action::Dialog(Dialog::Overview(
                    item.name.clone(),
                    item.overview.clone(),
                )));
            }
        }
        if let Some(tag) = item.taglines.first() {
            let g = layout(&p, tag, semibold(15.0), Color32::from_gray(200), width, 1);
            y -= g.size().y + 8.0;
            let (part, down, _) = rise(ui, 2);
            shadowed(&part, pos2(left, y) + down, g, Color32::from_gray(200));
        }
        let g = layout(
            &p,
            &facts(item),
            semibold(13.5),
            Color32::from_gray(205),
            width,
            1,
        );
        y -= g.size().y + 10.0;
        let (part, down, _) = rise(ui, 1);
        shadowed(&part, pos2(left, y) + down, g, Color32::from_gray(205));
        y -= 12.0;

        let logo_h = (height * 0.2).min(130.0);
        let logo = Rect::from_min_size(pos2(left, y - logo_h), vec2(width * 0.8, logo_h));
        let has_logo = item.kind != Kind::Episode
            && item
                .logo()
                .is_some_and(|l| cx.images.paint_fit(&p, cx.client, logo, &l));
        if !has_logo {
            let g = layout(
                &p,
                &item.name,
                display(if item.kind == Kind::Episode {
                    36.0
                } else {
                    44.0
                }),
                theme::text(),
                width,
                2,
            );
            y -= g.size().y;
            let (part, down, _) = rise(ui, 0);
            shadowed(&part, pos2(left, y) + down, g, theme::text());
        }
        if item.kind == Kind::Episode && !item.series_name.is_empty() {
            let g = layout(
                &p,
                &item.series_name,
                semibold(16.0),
                theme::text(),
                width,
                1,
            );
            let r = Rect::from_min_size(pos2(left, y - g.size().y - 4.0), g.size());
            shadowed(&p, r.min, g, Color32::from_gray(215));
            let resp = ui
                .interact(r, ui.scope_id().with("series"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Link, true, &item.series_name)
            });
            if resp.clicked() {
                let series = Item {
                    id: item.series_id.clone(),
                    name: item.series_name.clone(),
                    kind: Kind::Series,
                    ..Default::default()
                };
                cx.go(Route::Detail(series));
            }
        }
    }

    fn actions(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        let data = cx.data_of(item);
        let resume = from_ticks(data.playback_position_ticks);
        let play = |from_start, shuffle| {
            let mut item = item.clone();
            let picked = self.version.and_then(|n| item.media_sources.get(n));
            item.picked = picked.map(|s| s.id.clone());
            Action::Play {
                item,
                from_start,
                shuffle,
            }
        };
        if item.kind == Kind::Book {
            let text = if resume > 0.0 && !data.played {
                tr("Continue reading")
            } else {
                tr("Read")
            };
            if pill(ui, icon::BOOK_OPEN, text, true).clicked() {
                cx.act(Action::Read(item.clone()));
            }
            self.marks(ui, cx, item);
            return;
        }
        let text = if resume > 0.0 && !data.played {
            tr_with("Resume from {clock}", &[("clock", &(clock(resume)))])
        } else {
            tr("Play").into()
        };
        // A phone gives the one thing most come for a line of its own.
        let stacked = super::phone(ui.ctx().content_rect().width(), 600.0);
        let pressed = if stacked {
            let r = w::wide_pill(ui, icon::PLAY, &text);
            ui.end_row();
            r
        } else {
            pill(ui, icon::PLAY, &text, true)
        };
        if pressed.clicked() {
            cx.act(play(false, false));
        }
        if resume > 0.0
            && round(
                ui,
                icon::ARROW_COUNTER_CLOCKWISE,
                tr("Play from the beginning"),
                42.0,
                false,
            )
            .clicked()
        {
            cx.act(play(true, false));
        }
        if matches!(item.kind, Kind::Series | Kind::BoxSet)
            && round(ui, icon::SHUFFLE, tr("Shuffle"), 42.0, false).clicked()
        {
            cx.act(play(true, true));
        }
        if item.media_sources.len() > 1 {
            let automatic = tr("Best version");
            let name = self
                .version
                .and_then(|n| item.media_sources.get(n))
                .map_or(automatic, |s| s.name.as_str());
            motion::menu(&w::chip_with(ui, icon::STACK, name, "", false)).show(|ui| {
                if w::choice(ui, icon::SPARKLE, automatic, self.version.is_none()) {
                    self.version = None;
                }
                for (i, s) in item.media_sources.iter().enumerate() {
                    if w::choice(ui, "", &s.name, self.version == Some(i)) {
                        self.version = Some(i);
                    }
                }
            });
        }
        if let Some(t) = item.remote_trailers.first()
            && self.trailers.ready().is_none_or(Vec::is_empty)
            && pill(ui, icon::FILM_SLATE, tr("Trailer"), false).clicked()
        {
            cx.act(Action::OpenUrl(t.url.clone()));
        }
        self.marks(ui, cx, item);
    }

    /// Watched, favorite and everything else.
    fn marks(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        let data = cx.data_of(item);
        if item.kind != Kind::BoxSet {
            let tip = match (item.kind == Kind::Book, data.played) {
                (false, false) => tr("Mark as watched"),
                (false, true) => tr("Mark as unwatched"),
                (true, false) => tr("Mark as read"),
                (true, true) => tr("Mark as unread"),
            };
            if round(ui, icon::CHECK_CIRCLE, tip, 42.0, data.played).clicked() {
                cx.act(Action::Played(item.clone(), !data.played));
            }
        }
        let tip = if data.is_favorite {
            tr("Remove from favorites")
        } else {
            tr("Add to favorites")
        };
        if round(ui, icon::HEART, tip, 42.0, data.is_favorite).clicked() {
            cx.act(Action::Favorite(item.clone(), !data.is_favorite));
        }
        let about = Ident::of(item);
        if let Some(about) = &about {
            super::taste::thumbs(ui, cx, about, Some(item), &item.genres, 42.0);
        }
        let more = round(ui, icon::DOTS_THREE, tr("More options"), 42.0, false);
        motion::menu(&more).show(|ui| {
            w::menu_of(ui, cx, item, about.is_some());
            let p = &cx.me.policy;
            if (p.is_administrator || p.enable_subtitle_management)
                && matches!(item.kind, Kind::Movie | Kind::Episode)
                && w::entry(ui, icon::SUBTITLES, tr("Find subtitles…"))
            {
                cx.act(Action::Dialog(Dialog::Subtitles(item.clone())));
            }
            for l in &item.external_urls {
                if w::entry(
                    ui,
                    icon::ARROW_SQUARE_OUT,
                    &tr_with("Open on {name}", &[("name", &l.name)]),
                ) {
                    cx.act(Action::OpenUrl(l.url.clone()));
                }
            }
        });
    }

    fn episodes(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut pick = None;
        margin(ui, |ui| {
            if let Some(seasons) = self.seasons.ready() {
                let names: Vec<(Option<String>, &str)> = seasons
                    .iter()
                    .map(|s| (Some(s.id.clone()), s.name.as_str()))
                    .collect();
                let mut season = self.season.clone();
                if motion::tabs(
                    ui,
                    ("seasons", names.first().and_then(|n| n.0.clone())),
                    &mut season,
                    &names,
                ) {
                    pick = season;
                }
                ui.add_space(6.0);
            }
            match &self.children {
                Load::Ready(list) if list.is_empty() => {
                    empty(
                        ui,
                        icon::TELEVISION_SIMPLE,
                        tr("No episodes yet"),
                        tr("They show up once the server has them."),
                    );
                }
                Load::Ready(list) => {
                    motion::fresh(ui, "episodes", &self.season, vec2(0.0, 16.0), |ui| {
                        for e in list {
                            episode_row(ui, cx, e);
                        }
                    });
                }
                Load::Failed(e) => {
                    w::wrapped(ui, &crate::i18n::error(e), regular(14.0), theme::muted())
                }
                _ => {
                    ui.add_space(20.0);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
                    w::spin(ui.painter(), r.center(), 12.0, theme::text());
                }
            }
        });
        ui.add_space(16.0);
        if let Some(id) = pick {
            self.load_season(cx, id);
        }
    }

    // --- Music and playlists ---

    fn album(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        ui.add_space(theme::top());
        margin(ui, |ui| {
            let side = (ui.available_width() * 0.24).clamp(150.0, 260.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                let p = ui.painter().clone();
                if !cx
                    .images
                    .paint(&p, cx.client, r, item.poster().as_ref(), 18.0)
                {
                    symbol::paint(
                        &p,
                        r.center(),
                        w::glyph_of(item.kind),
                        regular(64.0),
                        theme::faint(),
                    );
                }
                ui.add_space(22.0);
                ui.vertical(|ui| {
                    ui.add_space((side - 190.0).max(0.0));
                    let kind = match item.kind {
                        Kind::Playlist => tr("Playlist"),
                        Kind::Audio => tr("Song"),
                        _ => tr("Album"),
                    };
                    ui.label(
                        RichText::new(kind)
                            .font(semibold(12.5))
                            .color(theme::muted()),
                    );
                    w::wrapped(ui, &item.name, display(38.0), theme::text());
                    if let Some(a) = item.album_artists.first()
                        && ui
                            .link(
                                RichText::new(&a.name)
                                    .font(semibold(15.0))
                                    .color(theme::text()),
                            )
                            .clicked()
                    {
                        let artist = Item {
                            id: a.id.clone(),
                            name: a.name.clone(),
                            kind: Kind::MusicArtist,
                            ..Default::default()
                        };
                        cx.go(Route::Detail(artist));
                    }
                    let tracks = self.children.ready().map_or(&[][..], |c| c);
                    let total: f64 = tracks.iter().map(Item::runtime).sum();
                    let mut meta = vec![
                        item.production_year
                            .map(|y| y.to_string())
                            .unwrap_or_default(),
                    ];
                    if !tracks.is_empty() {
                        meta.push(tr_count("{n} item", "{n} items", tracks.len()));
                        meta.push(runtime(total));
                    }
                    meta.push(item.genres.join(", "));
                    meta.retain(|m| !m.is_empty());
                    ui.label(RichText::new(meta.join("  ·  ")).color(theme::muted()));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if pill(ui, icon::PLAY, tr("Play"), true).clicked() {
                            cx.act(Action::Play {
                                item: item.clone(),
                                from_start: false,
                                shuffle: false,
                            });
                        }
                        if item.kind != Kind::Audio
                            && pill(ui, icon::SHUFFLE, tr("Shuffle"), false).clicked()
                        {
                            cx.act(Action::Play {
                                item: item.clone(),
                                from_start: true,
                                shuffle: true,
                            });
                        }
                        let fav = cx.data_of(item).is_favorite;
                        if round(
                            ui,
                            icon::HEART,
                            if fav {
                                tr("Remove from favorites")
                            } else {
                                tr("Add to favorites")
                            },
                            42.0,
                            fav,
                        )
                        .clicked()
                        {
                            cx.act(Action::Favorite(item.clone(), !fav));
                        }
                        if item.kind == Kind::Playlist && !tracks.is_empty() {
                            let tip = tr("Reorder and remove");
                            let glyph = icon::PENCIL_SIMPLE;
                            if round(ui, glyph, tip, 42.0, self.editing).clicked() {
                                self.editing = !self.editing;
                            }
                        }
                        motion::menu(&round(
                            ui,
                            icon::DOTS_THREE,
                            tr("More options"),
                            42.0,
                            false,
                        ))
                        .show(|ui| w::item_menu(ui, cx, item));
                    });
                });
            });
            ui.add_space(22.0);
            match &self.children {
                Load::Ready(list) if list.is_empty() => empty(
                    ui,
                    icon::PLAYLIST,
                    tr("It's empty"),
                    tr("Add items through their “…” menu."),
                ),
                Load::Ready(_) if self.editing => self.edit_list(ui, cx, &item.id),
                Load::Ready(list) => self.tracks(ui, cx, item, list),
                Load::Pending(..) => spinner(ui),
                Load::Failed(e) => {
                    w::wrapped(ui, &crate::i18n::error(e), regular(14.0), theme::muted())
                }
                Load::Idle => {}
            }
            ui.add_space(24.0);
        });
        if let Some(s) = self.similar.ready() {
            carousel(ui, cx, tr("You might also like"), s, Art::Square);
        }
    }

    fn tracks(&self, ui: &mut Ui, cx: &mut Cx, parent: &Item, list: &[Item]) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let playlist = parent.kind == Kind::Playlist;
        let discs = list
            .iter()
            .filter_map(|i| i.parent_index_number)
            .max()
            .unwrap_or(1)
            > 1
            && !playlist;
        let mut disc = None;
        for (i, t) in list.iter().enumerate() {
            if discs && t.parent_index_number != disc {
                disc = t.parent_index_number;
                ui.add_space(10.0);
                ui.label(
                    RichText::new(tr_with("Disc {n}", &[("n", &(disc.unwrap_or(1)))]))
                        .font(semibold(13.0))
                        .color(theme::muted()),
                );
            }
            ui.push_id(i, |ui| {
                let number = if playlist {
                    i + 1
                } else {
                    t.index_number.map_or(i + 1, |n| n as usize)
                };
                let (_, sub) = w::labels(t);
                let sub = if playlist || t.artist_line() != parent.album_artist {
                    sub
                } else {
                    String::new()
                };
                let active = cx.playing == Some(t.id.as_str());
                let row = Row {
                    item: t,
                    number: number.to_string(),
                    sub,
                    art: playlist,
                    active,
                };
                let r = row.show(ui, cx);
                if r.clicked() {
                    cx.act(Action::PlayQueue {
                        items: list.to_vec(),
                        index: i,
                    });
                }
            });
        }
    }

    /// A playlist with handles to drag and buttons to remove.
    fn edit_list(&mut self, ui: &mut Ui, cx: &mut Cx, playlist: &str) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let Load::Ready(list) = &mut self.children else {
            return;
        };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let (mut over, mut dropped, mut removed) = (None, false, None);
        for (i, t) in list.iter().enumerate() {
            let row = |ui: &mut Ui| {
                Row {
                    item: t,
                    number: (i + 1).to_string(),
                    sub: w::labels(t).1,
                    art: true,
                    active: false,
                }
                .show(ui, cx)
                .has_focus()
            };
            let (handle, remove, rect) = {
                let (handle, remove) = edit_row(ui, &t.playlist_item_id, true, row);
                (handle, remove, ui.min_rect())
            };
            let Some(handle) = handle else { continue };
            let height = 60.0;
            let top = rect.bottom() - height;
            if handle.drag_started() {
                self.dragged = Some(i);
            }
            dropped |= handle.drag_stopped();
            if handle.has_focus() {
                let step = ui.input_mut(|k| {
                    let alt = egui::Modifiers::ALT;
                    i32::from(k.consume_key(alt, egui::Key::ArrowDown))
                        - i32::from(k.consume_key(alt, egui::Key::ArrowUp))
                });
                if step != 0 {
                    self.dragged = Some(i);
                    over = Some(i.saturating_add_signed(step as isize));
                    dropped = true;
                }
            }
            if self.dragged.is_some()
                && let Some(p) = pointer.filter(|_| !dropped || over.is_none())
                && p.y >= top
                && p.y < rect.bottom()
            {
                over = Some(i);
            }
            if remove {
                removed = Some(i);
            }
        }
        let Some(from) = self.dragged else {
            if let Some(i) = removed {
                let entry = list.remove(i).playlist_item_id;
                let (c, id) = (cx.client.clone(), playlist.to_owned());
                self.edit = cx
                    .rt
                    .load(async move { c.remove_from_playlist(&id, &entry).await });
            }
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // The list rearranges while dragging, so the result is always what is on screen.
        if let Some(to) = over.filter(|to| *to != from && *to < list.len()) {
            let item = list.remove(from);
            list.insert(to, item);
            self.dragged = Some(to);
            ui.ctx().request_repaint();
        }
        if dropped {
            let to = self.dragged.take().unwrap_or(from);
            let (c, id, entry) = (
                cx.client.clone(),
                playlist.to_owned(),
                list[to].playlist_item_id.clone(),
            );
            self.edit = cx
                .rt
                .load(async move { c.move_in_playlist(&id, &entry, to).await });
        }
    }

    fn person(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        ui.add_space(theme::top());
        margin(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(180.0, 180.0), Sense::hover());
                let p = ui.painter().clone();
                if !cx
                    .images
                    .paint(&p, cx.client, r, item.poster().as_ref(), 90.0)
                {
                    symbol::paint(&p, r.center(), icon::USER, regular(64.0), theme::faint());
                }
                ui.add_space(22.0);
                ui.vertical(|ui| {
                    ui.add_space(20.0);
                    w::wrapped(ui, &item.name, display(38.0), theme::text());
                    if !item.overview.is_empty() {
                        let width = ui.available_width().min(720.0);
                        let g = layout(
                            ui.painter(),
                            &item.overview,
                            regular(14.0),
                            theme::muted(),
                            width,
                            3,
                        );
                        let (r, resp) = ui.allocate_exact_size(g.size(), Sense::click());
                        ui.painter().galley(r.min, g, theme::muted());
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            cx.act(Action::Dialog(Dialog::Overview(
                                item.name.clone(),
                                item.overview.clone(),
                            )));
                        }
                    }
                    ui.horizontal(|ui| {
                        if item.kind == Kind::MusicArtist {
                            if pill(ui, icon::PLAY, tr("Play"), true).clicked() {
                                cx.act(Action::Play {
                                    item: item.clone(),
                                    from_start: false,
                                    shuffle: false,
                                });
                            }
                            if pill(ui, icon::SHUFFLE, tr("Shuffle"), false).clicked() {
                                cx.act(Action::Play {
                                    item: item.clone(),
                                    from_start: true,
                                    shuffle: true,
                                });
                            }
                            if pill(ui, icon::SPARKLE, tr("Instant mix"), false).clicked() {
                                cx.act(Action::Mix(item.clone()));
                            }
                        }
                        let fav = cx.data_of(item).is_favorite;
                        if round(
                            ui,
                            icon::HEART,
                            if fav {
                                tr("Remove from favorites")
                            } else {
                                tr("Add to favorites")
                            },
                            42.0,
                            fav,
                        )
                        .clicked()
                        {
                            cx.act(Action::Favorite(item.clone(), !fav));
                        }
                    });
                });
            });
            ui.add_space(20.0);
            if let Some(songs) = self.songs.ready().filter(|s| !s.is_empty()) {
                heading(ui, tr("Popular songs"));
                self.tracks(ui, cx, item, songs);
                ui.add_space(20.0);
            }
            if let Some(items) = self.children.ready().filter(|c| !c.is_empty()) {
                let music = item.kind == Kind::MusicArtist;
                heading(
                    ui,
                    if music {
                        tr("Albums")
                    } else {
                        tr("Appears in")
                    },
                );
                ui.add_space(4.0);
                grid(
                    ui,
                    cx,
                    items.len(),
                    if music { Art::Square } else { Art::Poster },
                    |i| items.get(i),
                    |_| {},
                );
            }
        });
        if let Some(s) = self.similar.ready() {
            carousel(ui, cx, tr("Similar artists"), s, Art::Square);
        }
    }
}

pub(super) fn margin(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(MARGIN as i8, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn episode_row(ui: &mut Ui, cx: &mut Cx, e: &Item) {
    // A phone's width belongs to the title, so the picture gets smaller there and the text
    // about the episode goes below both.
    let wide = ui.available_width();
    let narrow = super::phone(wide, 440.0);
    let side = if narrow { wide * 0.34 } else { 185.0 };
    let size = vec2(side, (side * 104.0 / 185.0).round());
    let about = (narrow && !e.overview.is_empty()).then(|| {
        let color = alpha(theme::text(), 0.75);
        layout(
            ui.painter(),
            &e.overview,
            regular(13.5),
            color,
            wide - 20.0,
            2,
        )
    });
    let height = match (narrow, &about) {
        (false, _) => 124.0,
        (true, None) => size.y + 20.0,
        (true, Some(g)) => size.y + 28.0 + g.size().y,
    };
    let (rect, r) = ui.allocate_exact_size(vec2(wide, height), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter().clone();
    let t = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus());
    p.rect_filled(rect, 18.0, alpha(theme::raised(), t * 0.8));
    let still = Rect::from_min_size(rect.min + vec2(10.0, 10.0), size);
    cx.images
        .paint(&p, cx.client, still, e.wide().as_ref(), 12.0);
    let data = cx.data_of(e);
    if data.played {
        let c = still.right_top() + vec2(-18.0, 18.0);
        p.circle_filled(c, 11.0, Color32::from_black_alpha(190));
        symbol::paint(&p, c, icon::CHECK, regular(13.0), Color32::WHITE);
    }
    let shown = Item {
        user_data: data.clone(),
        run_time_ticks: e.run_time_ticks,
        ..Default::default()
    };
    if let Some(f) = shown.progress() {
        let track = Rect::from_min_size(
            still.left_bottom() + vec2(8.0, -11.0),
            vec2(still.width() - 16.0, 4.0),
        );
        p.rect_filled(track, 2.0, Color32::from_black_alpha(160));
        p.rect_filled(
            Rect::from_min_size(track.min, vec2(track.width() * f, 4.0)),
            2.0,
            Color32::WHITE,
        );
    }
    if t > 0.0 {
        p.circle_filled(still.center(), 20.0, alpha(Color32::WHITE, t));
        symbol::paint(
            &p,
            still.center(),
            icon::PLAY,
            theme::filled(18.0),
            alpha(Color32::BLACK, t),
        );
    }
    let x = still.right() + if narrow { 12.0 } else { 20.0 };
    let width = rect.right() - x - if narrow { 48.0 } else { 60.0 };
    let title = match e.index_number {
        Some(n) => format!("{n}. {}", e.name),
        None => e.name.clone(),
    };
    let color = if cx.playing == Some(e.id.as_str()) {
        theme::green()
    } else {
        theme::text()
    };
    line(
        &p,
        pos2(x, rect.top() + 13.0),
        &title,
        semibold(15.0),
        color,
        width,
    );
    let mut meta = vec![super::live::date(&e.premiere_date)];
    if e.run_time_ticks > 0 {
        meta.push(runtime(e.runtime()));
    }
    meta.retain(|m| !m.is_empty());
    line(
        &p,
        pos2(x, rect.top() + 35.0),
        &meta.join("  ·  "),
        regular(12.5),
        theme::muted(),
        width,
    );
    if let Some(g) = about {
        let at = pos2(rect.left() + 10.0, still.bottom() + 8.0);
        p.galley(at, g, theme::text());
    } else if !narrow {
        let color = alpha(theme::text(), 0.75);
        let g = layout(&p, &e.overview, regular(13.5), color, width, 3);
        p.galley(pos2(x, rect.top() + 56.0), g, theme::text());
    }
    if data.is_favorite {
        symbol::paint(
            &p,
            pos2(
                rect.right() - 28.0,
                rect.top() + if narrow { 14.0 } else { 24.0 },
            ),
            icon::HEART,
            theme::filled(15.0),
            theme::red(),
        );
    }
    focus_ring(&p, &r, rect.shrink(3.0), 15.0);
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            tr_with("Play {title}", &[("title", &title)]),
        )
    });
    // Beside the title on a phone, at the corner of the picture's height.
    let low = if narrow {
        still.center().y
    } else {
        rect.bottom() - 28.0
    };
    let hit = if super::TOUCH { 44.0 } else { 38.0 };
    let info = Rect::from_center_size(pos2(rect.right() - 28.0, low), vec2(hit, hit));
    let mut child = ui.new_child(UiBuilder::new().id_salt(("info", &e.id)).max_rect(info));
    let details = round(&mut child, icon::INFO, tr("Episode details"), 38.0, false).clicked();
    if details {
        cx.go(Route::Detail(e.clone()));
    } else if r.clicked() {
        cx.act(Action::Play {
            item: e.clone(),
            from_start: false,
            shuffle: false,
        });
    }
    motion::context_menu(&r).show(|ui| w::item_menu(ui, cx, e));
}

fn chapters(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    // One generic chapter carries no information.
    if item.chapters.len() < 2 {
        return;
    }
    const W: f32 = 210.0;
    let still = vec2(W, W * 0.5625);
    shelf(
        ui,
        tr("Chapters"),
        still.y + 46.0,
        W,
        item.chapters.len(),
        |ui, i| {
            let c = &item.chapters[i];
            let (rect, r) = ui
                .push_id(i, |ui| {
                    ui.allocate_exact_size(still + vec2(0.0, 46.0), Sense::click())
                })
                .inner;
            let image = Rect::from_min_size(rect.min, still);
            let p = ui.painter().clone();
            p.rect_filled(image, 12.0, theme::raised());
            if let Some(tag) = &c.image_tag {
                let path = format!(
                    "/Items/{id}/Images/Chapter/{i}?maxWidth=420&quality=85&tag={tag}",
                    id = item.id
                );
                if let Some((tex, _)) = cx.images.get(cx.client, path) {
                    let uv = crate::images::cover(tex.resolution(), image);
                    p.add(crate::images::textured(
                        image,
                        egui::CornerRadius::same(12),
                        &tex,
                        uv,
                        1.0,
                    ));
                }
            } else {
                symbol::paint(
                    &p,
                    image.center(),
                    icon::BOOKMARK_SIMPLE,
                    regular(26.0),
                    theme::faint(),
                );
            }
            let lit = ui.ctx().animate_bool(r.id, r.hovered());
            if lit > 0.0 {
                p.rect_stroke(
                    image,
                    12.0,
                    egui::Stroke::new(1.5, Color32::from_white_alpha(150).gamma_multiply(lit)),
                    egui::StrokeKind::Inside,
                );
            }
            focus_ring(&p, &r, image, 12.0);
            let name = if c.name.is_empty() {
                tr_with("Chapter {i}", &[("i", &(i + 1))])
            } else {
                c.name.clone()
            };
            line(
                &p,
                image.left_bottom() + vec2(1.0, 8.0),
                &name,
                semibold(13.0),
                theme::text(),
                W,
            );
            line(
                &p,
                image.left_bottom() + vec2(1.0, 26.0),
                &clock(from_ticks(c.start_position_ticks)),
                regular(12.0),
                theme::muted(),
                W,
            );
            r.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    tr_with("Play from {name}", &[("name", &name)]),
                )
            });
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                let mut item = item.clone();
                item.user_data.playback_position_ticks = c.start_position_ticks;
                item.user_data.played = false;
                cx.act(Action::PlayQueue {
                    items: vec![item],
                    index: 0,
                });
            }
        },
    );
}

fn badge(ui: &mut Ui, text: &str) {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(11.5), theme::text());
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 24.0), Sense::hover());
    ui.painter().rect(
        r,
        7.0,
        Color32::from_black_alpha(120),
        egui::Stroke::new(1.0, Color32::from_white_alpha(60)),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(r.center() - g.size() / 2.0, g, theme::text());
}

fn media_badges(s: &MediaSource) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(v) = s.streams("Video").next() {
        out.extend(v.resolution().map(str::to_owned));
        out.extend(v.range().map(str::to_owned));
        out.push(v.codec.to_uppercase());
    }
    let audio = s
        .streams("Audio")
        .find(|a| Some(a.index) == s.default_audio_stream_index)
        .or(s.streams("Audio").next());
    if let Some(a) = audio {
        let codec = if a.profile.contains("Atmos") {
            "Dolby Atmos".into()
        } else {
            match a.codec.as_str() {
                "eac3" => "Dolby Digital+".into(),
                "ac3" => "Dolby Digital".into(),
                "truehd" => "Dolby TrueHD".into(),
                "dts" if a.profile.contains("MA") => "DTS-HD MA".into(),
                c => c.to_uppercase(),
            }
        };
        out.push(codec);
        out.extend(a.channels_label().map(|l| tr(l).to_owned()));
    }
    if s.streams("Subtitle").next().is_some() {
        out.push("CC".into());
    }
    out.retain(|b| !b.is_empty());
    out
}

fn about(ui: &mut Ui, cx: &mut Cx, item: &Item, version: usize) {
    margin(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if !item.genre_items.is_empty() || !item.studios.is_empty() {
            heading(ui, tr("About"));
            ui.horizontal_wrapped(|ui| {
                for g in &item.genre_items {
                    if chip(ui, &g.name, false).clicked() {
                        cx.go(Route::Genre {
                            name: g.name.clone(),
                            parent: String::new(),
                            music: false,
                        });
                    }
                }
                for s in item.studios.iter().take(6) {
                    if w::chip_with(ui, icon::BUILDINGS, &s.name, "", false).clicked() {
                        cx.go(Route::Studio(s.id.clone(), s.name.clone()));
                    }
                }
            });
        }
        let Some(s) = item.media_sources.get(version) else {
            return;
        };
        // A title that is only streamed has nothing to tell before it was played.
        if s.container.is_empty() && s.media_streams.is_empty() {
            return;
        }
        ui.add_space(14.0);
        heading(ui, tr("Media"));
        let mut facts = vec![s.container.to_uppercase()];
        if s.container.eq_ignore_ascii_case("strm") {
            // The size would be that of the link.
            facts = vec![tr("Linked file").into()];
        } else if let Some(size) = s.size.filter(|s| *s > 50_000) {
            // Smaller is the link of a plugin that knows the container of the film.
            let size = size as f64;
            facts.push(if size < 1e8 {
                format!("{:.1} MB", size / 1e6)
            } else {
                format!("{:.2} GB", size / 1e9)
            });
        }
        if let Some(b) = s.bitrate {
            facts.push(format!("{:.1} Mbps", b as f64 / 1e6));
        }
        facts.retain(|f| !f.is_empty());
        ui.label(RichText::new(facts.join("  ·  ")).color(theme::muted()));
        for (kind, name) in [
            ("Video", tr("Video")),
            ("Audio", tr("Audio")),
            ("Subtitle", tr("Subtitles")),
        ] {
            let streams: Vec<_> = s.streams(kind).map(|s| s.display_title.as_str()).collect();
            if !streams.is_empty() {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(vec2(90.0, 18.0), |ui| {
                        ui.set_width(90.0);
                        ui.label(RichText::new(name).color(theme::faint()));
                    });
                    w::wrapped(ui, &streams.join("\n"), regular(13.5), theme::muted());
                });
            }
        }
    });
}

/// A row with a handle to drag it and a button to take it out. Returns both.
fn edit_row<R>(
    ui: &mut Ui,
    id: &str,
    movable: bool,
    row: impl FnOnce(&mut Ui) -> R,
) -> (Option<egui::Response>, bool) {
    ui.push_id(("edit", id), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let handle = movable.then(|| {
                let (r, _) = ui.allocate_exact_size(vec2(26.0, 58.0), Sense::hover());
                // Automatic ids contain the position, which changes while dragging.
                let own = egui::Id::unique(("edit-handle", id));
                let handle = ui.interact(r, own, Sense::click_and_drag());
                let color = if handle.hovered() || handle.dragged() {
                    theme::text()
                } else {
                    theme::faint()
                };
                symbol::paint(
                    ui.painter(),
                    r.center(),
                    icon::DOTS_SIX_VERTICAL,
                    regular(18.0),
                    color,
                );
                focus_ring(ui.painter(), &handle, r.shrink(4.0), 6.0);
                handle.widget_info(|| {
                    let text = tr("Move, with Alt and the arrow keys");
                    egui::WidgetInfo::labeled(egui::Role::Button, true, text)
                });
                handle.on_hover_cursor(egui::CursorIcon::Grab)
            });
            let width = ui.available_width() - 46.0;
            ui.allocate_ui(vec2(width, 58.0), |ui| {
                ui.set_width(width);
                row(ui);
            });
            (
                handle,
                round(ui, icon::X, tr("Remove"), 34.0, false).clicked(),
            )
        })
        .inner
    })
    .inner
}
