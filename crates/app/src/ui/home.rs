use crate::i18n::{tr, tr_with};
use crate::services::SeerrState;
use std::time::Duration;

use eframe::egui::{
    Color32, CursorIcon, Direction, Rect, ScrollArea, Sense, Shape, Ui, UiBuilder, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::discover::Title;
use gstream_api::models::{Item, ItemList, Kind, Recommendation, SyncGroup};
use gstream_api::taste::Feedback;
use gstream_api::{Error, ForYou};

use super::motion;
use super::widgets::{Art, carousel, failed, layout, pill, runtime, shadowed, spinner};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::discover::Shelves;
use crate::discovery::RowKind;
use crate::pins::Pin;
use crate::task::Load;
use crate::theme::{self, MARGIN, alpha, display, regular, semibold};

const ROTATE: f64 = 10.0;
/// How long popular titles stay popular.
const SHELVES_FRESH: Duration = Duration::from_secs(6 * 3600);
/// Suggestions take a dozen requests, so not after every episode in a row.
const PINNED_RETRY: Duration = Duration::from_secs(30);
const SUGGEST_REST: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Home {
    /// Saved views with what they found.
    pinned: Vec<(Pin, Load<ItemList>, Vec<Item>)>,
    asked: Option<u64>,
    /// When one of them couldn't be loaded.
    pinned_failed: Option<std::time::Instant>,
    spotlight: Load<Vec<Item>>,
    resume: Load<Vec<Item>>,
    next_up: Load<Vec<Item>>,
    reading: Load<Vec<Item>>,
    /// SyncPlay groups that could be joined.
    groups: Load<Vec<SyncGroup>>,
    for_you: Load<ForYou>,
    /// The suggestions on screen, which stay until better ones have arrived.
    mine: ForYou,
    /// Epoch the suggestions belong to, and when they were last worked out because of one.
    suggested: Option<u64>,
    worked: Option<std::time::Instant>,
    /// Version of the opinions and whether suggestions are personal.
    taste: Option<(u32, bool)>,
    shelves: Load<Shelves>,
    /// What the user wants to see of the shelves and of the server's own rows.
    outside: Shelves,
    server: Vec<Recommendation>,
    loaded: Option<std::time::Instant>,
    /// What the outside lists were loaded with, to load them again after a change in settings.
    source: Option<(bool, bool, bool, String)>,
    recommended: Load<Vec<Recommendation>>,
    // Shown until the refreshed lists arrive, so rows don't flicker.
    shown: (Vec<Item>, Vec<Item>, Vec<Item>),
    epoch: Option<u64>,
    hero: usize,
    hero_since: f64,
    previous: usize,
}

impl Home {
    fn refresh(&mut self, cx: &Cx) {
        let c = cx.client.clone();
        self.resume = cx.rt.fetch(async move { c.resume(24).await });
        if cx.me.policy.sync_play_access != "None" {
            let c = cx.client.clone();
            self.groups = cx.rt.fetch(async move { c.sync_groups().await });
        }
        let c = cx.client.clone();
        self.next_up = cx.rt.fetch(async move { c.next_up(None, 24).await });
        if cx.views.iter().any(|v| v.collection_type == "books") {
            let c = cx.client.clone();
            self.reading = cx.rt.fetch(async move { c.resume_reading(24).await });
        }
    }

    fn load(&mut self, cx: &Cx) {
        let c = cx.client.clone();
        self.spotlight = cx.rt.fetch(async move { c.spotlight().await });
        let wanted = cx.cfg.home.shows(RowKind::Server) && cx.cfg.discovery.personal;
        if wanted && cx.views.iter().any(|v| v.collection_type == "movies") {
            let c = cx.client.clone();
            self.recommended = cx
                .rt
                .fetch(async move { c.recommendations().await.map(worthwhile) });
        }
        self.suggest(cx);
        self.refresh(cx);
    }

    fn suggest(&mut self, cx: &Cx) {
        let c = cx.client.clone();
        let said = cx.cfg.discovery.personal.then(|| cx.cfg.feedback());
        self.for_you = cx.rt.fetch(async move { c.for_you(said).await });
        self.suggested = Some(cx.epoch);
    }

    /// Takes away what the user doesn't want to see. Once per change, not per frame.
    fn sift(&mut self, cx: &Cx) {
        let said = cx.cfg.feedback();
        let items = |list: &mut Vec<Item>| list.retain(|i| said.allows_item(i));
        sift_mine(&mut self.mine, &said);
        for (_, _, list) in &mut self.pinned {
            items(list);
        }
        self.server = self.recommended.ready().cloned().unwrap_or_default();
        for r in &mut self.server {
            items(&mut r.items);
        }
        self.outside = self.shelves.ready().cloned().unwrap_or_default();
        let s = &mut self.outside;
        // Requests stay: asking for something says enough.
        for list in [&mut s.top, &mut s.movies, &mut s.series, &mut s.soon] {
            list.retain(|t| said.allows_title(t));
        }
    }

    /// The saved views of this account: asked again after a change of the server or of the list.
    fn pinned_rows(&mut self, cx: &Cx) {
        let account = cx.cfg.account_key();
        let wanted: Vec<&Pin> = (cx.cfg.pins.iter())
            .filter(|p| p.account == account && cx.cfg.home.shows(RowKind::Pinned))
            .collect();
        let same = wanted.iter().copied().eq(self.pinned.iter().map(|p| &p.0));
        // A row that couldn't be loaded is asked for again when somebody is on the page a while
        // later. No clock for it: an idle app stays idle.
        let again = self
            .pinned_failed
            .is_some_and(|t| t.elapsed() > PINNED_RETRY);
        if !same || again || self.asked != Some(cx.epoch) {
            self.pinned_failed = None;
            let mut old = std::mem::take(&mut self.pinned);
            for pin in wanted {
                let client = cx.client.clone();
                let query = pin.filter.query();
                let load = cx.rt.fetch(async move { client.items(&query).await });
                // What is there stays until the answer is in, so the page doesn't blink.
                let items = (old.iter_mut())
                    .find(|p| p.0 == *pin)
                    .map_or_else(Vec::new, |p| std::mem::take(&mut p.2));
                self.pinned.push((pin.clone(), load, items));
            }
            self.asked = Some(cx.epoch);
        }
        let said = cx.cfg.feedback();
        for (pin, load, items) in &mut self.pinned {
            match load.take() {
                Some(Ok(list)) => {
                    *items = list.items;
                    items.retain(|i| said.allows_item(i));
                }
                Some(Err(e)) => {
                    log::warn!("no saved view of {}: {e}", pin.filter.kinds);
                    self.pinned_failed = Some(std::time::Instant::now());
                }
                None => {}
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.epoch.is_none() {
            self.load(cx);
        } else if self.epoch != Some(cx.epoch) {
            self.refresh(cx);
            // Something was watched, but not every pause is a reason to work it all out again.
            let rested = self.worked.is_none_or(|t| t.elapsed() > SUGGEST_REST);
            if self.suggested != Some(cx.epoch) && rested && !self.for_you.is_pending() {
                self.suggest(cx);
                self.worked = Some(std::time::Instant::now());
            }
        }
        if let Some(status) = cx.services.status() {
            let seerr = status.seerr == SeerrState::SignedIn;
            let popular = crate::discover::popular(cx.cfg, status);
            let address = cx.cfg.requests.address(&cx.me.id).to_owned();
            let source = (cx.cfg.home.outside(), seerr, popular, address);
            // A list that failed is tried again when the page refreshes, and one that was shown
            // for hours isn't what is popular any more.
            let failed = matches!(self.shelves, Load::Failed(_)) && self.epoch != Some(cx.epoch);
            let old = self.loaded.is_some_and(|t| t.elapsed() > SHELVES_FRESH);
            if self.source.as_ref() != Some(&source) || failed || old {
                self.shelves = if source.0 {
                    crate::discover::load_shelves(cx)
                } else {
                    Load::Idle
                };
                self.loaded = Some(std::time::Instant::now());
                self.source = Some(source);
            }
        }
        // Said something about a title, or changed the settings: what is hidden goes at once, and
        // better suggestions follow.
        let taste = (cx.cfg.discovery.version, cx.cfg.discovery.personal);
        if self.epoch.is_some() && self.taste != Some(taste) {
            self.sift(cx);
            self.suggest(cx);
            // What was hidden from the saved views may be wanted again: ask once more.
            self.asked = None;
        }
        self.pinned_rows(cx);
        self.taste = Some(taste);
        self.epoch = Some(cx.epoch);
        if let Some(done) = self.for_you.take() {
            match done {
                Ok(v) => self.mine = v,
                Err(e) => log::warn!("no suggestions: {e}"),
            }
            self.sift(cx);
        }
        if self.shelves.poll() {
            self.sift(cx);
        }
        self.spotlight.poll();
        if let Some(Ok(v)) = self.resume.take() {
            self.shown.0 = v;
        }
        if let Some(Ok(v)) = self.next_up.take() {
            self.shown.1 = v;
        }
        if let Some(Ok(v)) = self.reading.take() {
            self.shown.2 = v;
        }
        if self.recommended.poll() {
            self.sift(cx);
        }
        self.groups.poll();
        let error = match &self.spotlight {
            Load::Failed(e @ (Error::Unreachable | Error::Timeout)) => Some(e.clone()),
            _ => None,
        };
        if let Some(e) = error {
            if failed(ui, &e) {
                self.epoch = None;
            }
            return;
        }
        // What arrives after waiting floats in like a new page.
        let waiting = self.spotlight.is_pending();
        motion::fresh(ui, "home", waiting, vec2(0.0, 16.0), |ui| {
            if waiting {
                spinner(ui);
                return;
            }
            let scrolled = ScrollArea::vertical()
                .id_salt("home")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let rows = cx.cfg.home.clone();
                    let hero =
                        rows.spotlight && self.spotlight.ready().is_some_and(|s| !s.is_empty());
                    if hero {
                        self.hero(ui, cx);
                    } else {
                        ui.add_space(theme::top());
                    }
                    super::hints::show(ui, cx);
                    self.together(ui, cx);
                    for (row, _) in rows.rows.iter().filter(|(_, on)| *on) {
                        self.row(ui, cx, *row);
                    }
                    // More rows are on their way, from the server or from outside.
                    if self.for_you.is_pending()
                        || self.recommended.is_pending()
                        || self.shelves.is_pending()
                    {
                        ui.vertical_centered(super::widgets::spinner_small);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(MARGIN);
                        if pill(ui, icon::COMPASS, tr("Discover more"), false).clicked() {
                            cx.go(Route::Explore);
                        }
                        let text = tr("Choose the rows");
                        if pill(ui, icon::SLIDERS_HORIZONTAL, text, false).clicked() {
                            cx.go(Route::Discovery);
                        }
                    });
                    super::widgets::page_end(ui);
                });
            super::touch::page(ui, &scrolled);
        });
    }

    /// One row, or nothing at all if it is empty.
    fn row(&self, ui: &mut Ui, cx: &mut Cx, row: RowKind) {
        let mine = &self.mine;
        let title = tr(row.name());
        let personal = cx.cfg.discovery.personal;
        if row.is_personal() && !personal {
            return;
        }
        let outside = |ui: &mut Ui, cx: &mut Cx, list: fn(&Shelves) -> &[Title], ranked| {
            super::discover::row(ui, cx, title, list(&self.outside), ranked, false);
        };
        let own = |ui: &mut Ui, cx: &mut Cx, items: &[Item]| {
            carousel(ui, cx, title, items, Art::Poster);
        };
        let named = |ui: &mut Ui, cx: &mut Cx, lists: &[(String, Vec<Item>)], text: &str| {
            for (name, items) in lists {
                let title = text.replace("{base}", name);
                carousel(ui, cx, &title, items, Art::Poster);
            }
        };
        match row {
            RowKind::Continue | RowKind::NextUp => {
                let all = if row == RowKind::Continue {
                    &self.shown.0
                } else {
                    &self.shown.1
                };
                let items = still_listed(cx, all);
                cx.unlisting = true;
                carousel(ui, cx, title, &items, Art::Wide);
                cx.unlisting = false;
            }
            RowKind::Reading => own(ui, cx, &self.shown.2),
            RowKind::ForYou => own(ui, cx, &mine.picks),
            RowKind::Trending => outside(ui, cx, |s| &s.top, true),
            RowKind::PopularMovies => outside(ui, cx, |s| &s.movies, false),
            RowKind::PopularSeries => outside(ui, cx, |s| &s.series, false),
            RowKind::Soon => outside(ui, cx, |s| &s.soon, false),
            RowKind::Requested => outside(ui, cx, |s| &s.requested, false),
            RowKind::Added => own(ui, cx, &mine.added),
            RowKind::Because => named(ui, cx, &mine.because, tr("Because you watched {base}")),
            RowKind::People => named(ui, cx, &mine.people, tr("With {base}")),
            RowKind::Genres => named(ui, cx, &mine.genres, tr("{base} for you")),
            RowKind::MyList => own(ui, cx, &mine.mine),
            RowKind::Streamed => own(ui, cx, &mine.streamed),
            RowKind::Gems => own(ui, cx, &mine.gems),
            RowKind::Best => own(ui, cx, &mine.best),
            RowKind::Again => own(ui, cx, &mine.again),
            RowKind::Pinned => {
                for (pin, _, items) in &self.pinned {
                    let art = match pin.filter.kinds.as_str() {
                        "MusicAlbum" | "MusicArtist" | "Audio" | "Playlist" | "Photo"
                        | "Photo,Video" => Art::Square,
                        _ => Art::Poster,
                    };
                    carousel(ui, cx, &pin.name, items, art);
                }
            }
            RowKind::Server => {
                for r in &self.server {
                    if let Some(title) = reason(r) {
                        carousel(ui, cx, &title, &r.items, Art::Poster);
                    }
                }
            }
        }
    }

    /// Says that others are watching together, where nobody has to look for it.
    fn together(&self, ui: &mut Ui, cx: &mut Cx) {
        let Some(groups) = self.groups.ready().filter(|g| !g.is_empty()) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.add_space(MARGIN);
            for g in groups.iter().take(3) {
                let text = tr_with("Watch together: {name}", &[("name", &g.group_name)]);
                if pill(ui, icon::USERS_THREE, &text, false).clicked() {
                    cx.act(Action::Dialog(Dialog::SyncPlay));
                }
            }
        });
    }

    fn hero(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(items) = self.spotlight.ready() else {
            return;
        };
        let now = ui.input(|i| i.time);
        let view = ui.clip_rect();
        // A phone lying down is lower than that at least: the buttons stay above the dock.
        let height = if super::TOUCH && view.height() < 520.0 {
            (view.height() - super::widgets::above_dock(ui.ctx())).max(250.0)
        } else {
            (view.height() * 0.76).clamp(380.0, 860.0)
        };
        let (rect, area) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if self.hero_since == 0.0 {
            self.hero_since = now;
        }
        let visible = ui.is_rect_visible(rect);
        let focused = ui.input(|i| i.focused);
        if visible && focused && items.len() > 1 && !cx.cfg.reduce_motion && cx.playing.is_none() {
            // Don't switch while the user reads or aims at a button.
            if area.contains_pointer() {
                self.hero_since = self.hero_since.max(now - ROTATE + 3.0);
            }
            if now - self.hero_since > ROTATE {
                self.previous = self.hero;
                self.hero = (self.hero + 1) % items.len();
                self.hero_since = now;
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (ROTATE - (now - self.hero_since)).max(0.05),
                ));
        }
        if !visible {
            return;
        }
        let item = &items[self.hero.min(items.len() - 1)];
        let t = ((now - self.hero_since) / 0.8).clamp(0.0, 1.0) as f32;
        let p = ui.painter_at(rect);
        // A slight parallax while scrolling.
        let shift = (view.top() - rect.top()).max(0.0) * 0.25;
        let image = rect.translate(vec2(0.0, shift));
        if t < 1.0 && self.previous != self.hero {
            if let Some(old) = items.get(self.previous) {
                cx.images
                    .paint(&p, cx.client, image, old.backdrop().as_ref(), 0.0);
            }
            ui.ctx().request_repaint();
        }
        let mut fading = p.clone();
        fading.set_opacity(p.opacity() * theme::ease_out(t));
        cx.images
            .paint(&fading, cx.client, image, item.backdrop().as_ref(), 0.0);
        scrim(&p, rect);

        let left = rect.left() + MARGIN;
        // A phone's width belongs to the text, and the dots go below the buttons there.
        let narrow = super::phone(rect.width(), 600.0);
        let width = if narrow {
            rect.width() - 2.0 * MARGIN
        } else {
            (rect.width() * 0.46).clamp(320.0, 640.0)
        };
        let mut y = rect.bottom() - 40.0;
        // Bottom-up: buttons, overview, facts, title.
        let mut buttons = ui.new_child(
            UiBuilder::new()
                .id_salt("hero")
                .max_rect(Rect::from_min_size(pos2(left, y - 44.0), vec2(width, 44.0))),
        );
        buttons.horizontal(|ui| {
            if pill(ui, icon::PLAY, tr("Play"), true).clicked() {
                cx.act(Action::Play {
                    item: item.clone(),
                    from_start: false,
                    shuffle: false,
                });
            }
            if pill(ui, icon::INFO, tr("Details"), false).clicked() {
                cx.go(Route::Detail(item.clone()));
            }
        });
        y -= 62.0;
        let overview = layout(
            &p,
            &item.overview,
            regular(15.0),
            alpha(theme::text(), 0.86),
            width,
            3,
        );
        y -= overview.size().y;
        shadowed(&p, pos2(left, y), overview, alpha(theme::text(), 0.86));
        let facts = layout(&p, &facts(item), semibold(13.5), theme::muted(), width, 1);
        y -= facts.size().y + 10.0;
        shadowed(&p, pos2(left, y), facts, Color32::from_gray(205));
        y -= 14.0;
        let logo_h = (height * 0.2).min(130.0);
        let logo = Rect::from_min_size(pos2(left, y - logo_h), vec2(width * 0.8, logo_h));
        if !item
            .logo()
            .is_some_and(|l| cx.images.paint_fit(&p, cx.client, logo, &l))
        {
            let g = layout(&p, &item.name, display(46.0), theme::text(), width, 2);
            shadowed(&p, pos2(left, y - g.size().y), g, theme::text());
        }
        // Page dots.
        if items.len() > 1 {
            let mut x = if narrow {
                rect.center().x - items.len() as f32 * 9.0
            } else {
                rect.right() - MARGIN - items.len() as f32 * 18.0
            };
            let up = if narrow { 16.0 } else { 60.0 };
            for (i, item) in items.iter().enumerate() {
                let on = ui
                    .ctx()
                    .animate_bool(ui.scope_id().with(("dot", i)), i == self.hero);
                let dot =
                    Rect::from_center_size(pos2(x, rect.bottom() - up), vec2(8.0 + 14.0 * on, 8.0));
                p.rect_filled(dot, 4.0, Color32::from_white_alpha(80 + (175.0 * on) as u8));
                let r = ui
                    .interact(
                        dot.expand(5.0),
                        ui.scope_id().with(("dot-hit", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                super::widgets::focus_ring(&p, &r, dot, 4.0);
                let label = tr_with("Show {name}", &[("name", &item.name)]);
                r.widget_info(|| {
                    eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, &label)
                });
                if r.clicked() {
                    (self.previous, self.hero, self.hero_since) = (self.hero, i, now);
                }
                x += 18.0 + 14.0 * on;
            }
        }
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
    }
}

/// Darkens artwork towards the page so text stays readable and the image melts into black.
pub fn scrim(p: &eframe::egui::Painter, rect: Rect) {
    let bottom = Rect::from_min_max(
        pos2(rect.left(), rect.top() + rect.height() * 0.42),
        rect.right_bottom() + vec2(0.0, 1.0),
    );
    p.add(Shape::gradient_rect(
        bottom,
        Direction::TopDown,
        [Color32::TRANSPARENT, theme::bg()],
    ));
    let left = Rect::from_min_max(
        rect.min,
        pos2(rect.left() + rect.width() * 0.62, rect.bottom()),
    );
    p.add(Shape::gradient_rect(
        left,
        Direction::LeftToRight,
        [Color32::from_black_alpha(200), Color32::TRANSPARENT],
    ));
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), 130.0));
    p.add(Shape::gradient_rect(
        top,
        Direction::TopDown,
        [Color32::from_black_alpha(150), Color32::TRANSPARENT],
    ));
}

/// "2019 · 2h 1m · PG-13 · ★ 7.9 · Drama, Thriller"
pub fn facts(i: &Item) -> String {
    let mut out: Vec<String> = Vec::new();
    if i.kind == Kind::Episode {
        out.push(i.episode_code());
    }
    let (_, years) = super::widgets::labels(i);
    if i.kind == Kind::Series && !years.is_empty() {
        out.push(years);
    } else if let Some(y) = i.production_year {
        out.push(y.to_string());
    }
    if i.run_time_ticks > 0 && !matches!(i.kind, Kind::Series | Kind::Book) {
        out.push(runtime(i.runtime()));
    }
    if !i.official_rating.is_empty() {
        out.push(i.official_rating.clone());
    }
    if let Some(r) = i.community_rating {
        out.push(format!("★ {r:.1}"));
    }
    if let Some(r) = i.critic_rating {
        out.push(tr_with("Critics {r}%", &[("r", &format_args!("{:.0}", r))]));
    }
    if !i.genres.is_empty() {
        out.push(
            i.genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    out.retain(|s| !s.is_empty());
    out.join("  ·  ")
}

/// Heading of a recommendation row; the server decides which kinds there are.
fn reason(r: &Recommendation) -> Option<String> {
    let base = &r.baseline_item_name;
    if base.is_empty() {
        return None;
    }
    Some(match r.recommendation_type.as_str() {
        "SimilarToRecentlyPlayed" => tr_with("Because you watched {base}", &[("base", &base)]),
        "SimilarToLikedItem" => tr_with("Because you like {base}", &[("base", &base)]),
        "HasDirectorFromRecentlyPlayed" | "HasLikedDirector" => {
            tr_with("Directed by {base}", &[("base", &base)])
        }
        "HasActorFromRecentlyPlayed" | "HasLikedActor" => {
            tr_with("With {base}", &[("base", &base)])
        }
        _ => return None,
    })
}

/// Takes what the user doesn't want to see out of the rows made for them. Favourites stay, as they
/// were chosen on purpose.
fn sift_mine(m: &mut ForYou, said: &Feedback) {
    let items = |list: &mut Vec<Item>| list.retain(|i| said.allows_item(i));
    for list in [
        &mut m.picks,
        &mut m.best,
        &mut m.gems,
        &mut m.added,
        &mut m.streamed,
        &mut m.again,
    ] {
        items(list);
    }
    let named = [&mut m.because, &mut m.people, &mut m.genres];
    for (_, list) in named.into_iter().flatten() {
        items(list);
    }
}

/// Every title once, and only rows with enough to choose from.
fn worthwhile(mut rows: Vec<Recommendation>) -> Vec<Recommendation> {
    let mut seen = std::collections::HashSet::new();
    rows.retain_mut(|r| {
        r.items.retain(|i| !seen.contains(&i.id));
        let keep = r.items.len() >= 3 && reason(r).is_some();
        if keep {
            seen.extend(r.items.iter().map(|i| i.id.clone()));
        }
        keep
    });
    rows
}

/// A row without what was taken off it. Told apart in every frame, as watching on anywhere brings a
/// title back; nothing is compared while nothing was taken off.
fn still_listed<'a>(cx: &Cx, row: &'a [Item]) -> Vec<&'a Item> {
    if cx.cfg.unlisted.is_empty() {
        return row.iter().collect();
    }
    let account = cx.cfg.account_key();
    row.iter()
        .filter(|i| {
            let at = cx.data_of(i).playback_position_ticks;
            !crate::unlisted::hides(&cx.cfg.unlisted, &account, &i.id, at)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_reaches_the_watch_again_row_at_once() {
        use crate::discovery::Discovery;
        use gstream_api::taste::{Ident, Opinion};
        let film = |name: &str| Item {
            id: name.into(),
            name: name.into(),
            kind: Kind::Movie,
            ..Item::default()
        };
        let loaded = ForYou {
            again: vec![film("A"), film("B")],
            mine: vec![film("A")],
            ..ForYou::default()
        };
        let about = Ident::of(&film("A")).unwrap();
        let mut d = Discovery::default();
        let shown = |d: &Discovery| {
            let mut rows = loaded.clone();
            sift_mine(&mut rows, &d.of("me"));
            assert_eq!(rows.mine.len(), 1, "favourites stay");
            rows.again.into_iter().map(|i| i.id).collect::<Vec<_>>()
        };
        for (opinion, hidden) in [
            (Opinion::Hidden, true),
            (Opinion::NotInterested, true),
            (Opinion::Seen, true),
            (Opinion::More, false),
            (Opinion::Less, false),
            (Opinion::Ignore, false),
        ] {
            d.change("me", |f| f.say(about.clone(), &[], opinion));
            assert_eq!(!shown(&d).contains(&"A".to_owned()), hidden, "{opinion:?}");
            assert!(d.undo("me"));
            assert_eq!(shown(&d), ["A", "B"], "after undoing {opinion:?}");
        }
    }

    #[test]
    fn recommendations_do_not_repeat() {
        let row = |ids: &[&str]| Recommendation {
            items: ids
                .iter()
                .map(|id| Item {
                    id: (*id).into(),
                    ..Item::default()
                })
                .collect(),
            recommendation_type: "SimilarToRecentlyPlayed".into(),
            baseline_item_name: "X".into(),
        };
        let rows = worthwhile(vec![
            row(&["a"]),
            row(&["a", "b", "c"]),
            row(&["a", "b", "d"]),
            row(&["c", "d", "e", "f"]),
        ]);
        let ids: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.items.iter().map(|i| i.id.as_str()).collect())
            .collect();
        assert_eq!(ids, [vec!["a", "b", "c"], vec!["d", "e", "f"]]);
    }
}
