//! Cards of titles from outside of the library, the search for one of them, the animation while
//! the server looks for streams, and asking Seerr for what it can't find.

use eframe::egui::{
    self, Color32, CursorIcon, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::discover::{Availability, Release, Title};
use gstream_api::models::{Item, Kind};
use gstream_api::services::Presence;
use gstream_api::taste::Ident;

use super::widgets::{
    Art, focus_ring, info, layout, line, pill, shadowed, shelf, wrapped, wrapped_plain,
};
use crate::asking::Stage;
use crate::cx::{Action, Cx, Route};
use crate::discover::{Found, Missing, Reach};
use crate::i18n::{self, tr, tr_with};
use crate::images::Picture;
use crate::task::Load;
use crate::theme::{self, MARGIN, alpha, display, regular, semibold};

/// Below the cover: two lines of text.
const LABEL: f32 = 46.0;
/// Waiting shorter than this needs no explanation.
pub const QUIET: f64 = 0.7;

fn sub(t: &Title) -> String {
    let mut out = vec![if t.series { tr("Series") } else { tr("Movie") }.to_owned()];
    out.extend(t.year.map(|y| y.to_string()));
    out.extend(t.rating.map(|r| format!("★ {r:.1}")));
    out.join("  ·  ")
}

/// How to get to see it, for its cover. `None` where there is nothing to say.
fn status(reach: Reach) -> Option<(&'static str, Color32)> {
    Some(match reach {
        Reach::Library => (tr("In your library"), theme::green()),
        Reach::Streamed => (tr("Through Gelato"), theme::green()),
        Reach::Available => (tr("Available"), theme::green()),
        Reach::Partial => (tr("Partly there"), theme::green()),
        Reach::Processing => (tr("On its way"), theme::amber()),
        Reach::Requested => (tr("Requested"), theme::amber()),
        Reach::Requestable => (tr("Can be requested"), theme::muted()),
        Reach::Coming(_) => (tr("Not released yet"), theme::muted()),
        Reach::Missing => (tr("Not available"), theme::muted()),
        // Only a search tells, and the click starts one.
        Reach::Findable | Reach::Unknown => return None,
    })
}

/// A cover with its labels; `rank` puts a big number beside it.
/// `told` also says who knows it.
pub fn card(ui: &mut Ui, cx: &mut Cx, t: &Title, rank: Option<usize>, width: f32, told: bool) {
    let number = if rank.is_some() { width * 0.42 } else { 0.0 };
    let size = vec2(number + width, width * Art::Poster.ratio() + LABEL);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) && !r.has_focus() {
        return;
    }
    if r.gained_focus() {
        ui.scroll_to_rect(rect.expand(40.0), None);
    }
    let still = Rect::from_min_size(
        rect.min + vec2(number, 0.0),
        vec2(width, width * Art::Poster.ratio()),
    );
    let hover = r.hovered() || r.has_focus();
    let lift = theme::ease_out(ui.ctx().animate_bool_with_time(
        r.id,
        hover,
        super::motion::secs(0.18),
    ));
    let image = still.expand(lift * width * 0.018);
    let p = ui.painter().clone();
    if let Some(n) = rank {
        let text = n.to_string();
        let digits = layout(
            &p,
            &text,
            display(width * 0.62),
            alpha(theme::accent(), 0.85),
            f32::INFINITY,
            1,
        );
        let at = pos2(
            still.left() - digits.size().x * 0.82,
            still.bottom() - digits.size().y * 0.92,
        );
        shadowed(&p, at, digits, alpha(theme::accent(), 0.85));
    }
    let picture = Picture::Web(t.poster.clone());
    if super::cover::card(ui.ctx(), still, &picture) {
        p.rect_filled(image, 14.0, theme::raised());
    } else if !cx.images.paint_url(&p, image, &t.poster, 14.0) {
        let name = layout(
            &p,
            &t.name,
            semibold(14.0),
            theme::muted(),
            image.width() - 16.0,
            4,
        );
        p.galley(
            pos2(image.left() + 8.0, image.center().y - name.size().y / 2.0),
            name,
            theme::muted(),
        );
    }
    p.rect_stroke(
        image,
        14.0,
        Stroke::new(
            1.0 + lift * 0.5,
            Color32::from_white_alpha(14 + (lift * 130.0) as u8),
        ),
        StrokeKind::Inside,
    );
    let reach = status(cx.reach(t));
    if let Some((text, color)) = reach {
        let label = layout(&p, text, semibold(11.5), color, image.width() - 20.0, 1);
        let back = Rect::from_min_size(
            image.left_top() + vec2(6.0, 6.0),
            label.size() + vec2(12.0, 6.0),
        );
        p.rect_filled(back, 9.0, Color32::from_black_alpha(215));
        p.galley(back.min + vec2(6.0, 3.0), label, color);
    }
    // Where it was found is something else than whether it can be watched, so it has another place.
    let origin = told.then(|| origin(t)).flatten();
    if let Some(text) = &origin {
        let label = layout(
            &p,
            text,
            semibold(11.0),
            theme::text(),
            image.width() - 34.0,
            1,
        );
        let size = label.size() + vec2(26.0, 7.0);
        let corner = image.left_bottom() + vec2(6.0, -6.0 - size.y);
        let back = Rect::from_min_size(corner, size);
        p.rect_filled(back, 9.0, Color32::from_black_alpha(215));
        let glyph = if t.origin.seerr {
            icon::PAPER_PLANE_TILT
        } else {
            icon::GLOBE_SIMPLE
        };
        let at = pos2(back.left() + 12.0, back.center().y);
        super::symbol::paint(&p, at, glyph, regular(11.5), theme::muted());
        p.galley(back.min + vec2(21.0, 3.5), label, theme::text());
    }
    let y = still.bottom() + 9.0;
    line(
        &p,
        pos2(still.left() + 1.0, y),
        &t.name,
        semibold(13.5),
        theme::text(),
        width - 2.0,
    );
    line(
        &p,
        pos2(still.left() + 1.0, y + 18.0),
        &sub(t),
        regular(12.5),
        theme::muted(),
        width - 2.0,
    );
    focus_ring(&p, &r, image, 14.0);
    let label = match rank {
        Some(n) => format!("{n}. {}, {}", t.name, sub(t)),
        None => format!("{}, {}", t.name, sub(t)),
    };
    let mut state = reach.map_or(String::new(), |(text, _)| format!(", {text}"));
    if let Some(text) = &origin {
        state = format!("{state}, {text}");
    }
    info(&r, &format!("{label}{state}"));
    if r.clicked() {
        let place = super::cover::Place {
            rect: image,
            radius: 14.0,
            picture,
        };
        super::cover::take_off(ui.ctx(), place);
        open(cx, t);
    }
    super::motion::context_menu(&r).show(|ui| {
        ui.set_width(250.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        if super::widgets::entry(ui, icon::INFO, tr("Details")) {
            open(cx, t);
        }
        super::taste::title_menu(ui, cx, t);
    });
    r.on_hover_cursor(CursorIcon::PointingHand);
}

/// Who knows the title, by the names people know.
fn origin(t: &Title) -> Option<String> {
    match (t.origin.seerr, t.origin.catalogue) {
        (true, true) => Some(format!("Seerr + {}", tr("Catalogue"))),
        (true, false) => Some("Seerr".into()),
        (false, true) => Some(tr("Public catalogue").into()),
        (false, false) => None,
    }
}

/// Straight to its page if the server has it, otherwise to the search for it.
fn open(cx: &mut Cx, t: &Title) {
    let coming = matches!(t.release(crate::discover::today()), Release::Coming(_));
    let held = cx.held(&Ident::from_title(t));
    let held = held.filter(|h| !coming || !h.streamed);
    cx.go(match held.map(|h| h.id.clone()) {
        Some(id) => detail(t, id),
        None => Route::Find {
            title: t.clone(),
            missing: coming.then_some(Missing::NotYet),
        },
    });
}

fn detail(t: &Title, id: String) -> Route {
    Route::Detail(Item {
        id,
        name: t.name.clone(),
        kind: if t.series { Kind::Series } else { Kind::Movie },
        ..Default::default()
    })
}

/// Outside titles in the same grid as those of the library.
pub fn grid(ui: &mut Ui, cx: &mut Cx, titles: &[&Title]) {
    let (columns, width) = super::widgets::grid_layout(ui.available_width(), Art::Poster);
    let height = width * Art::Poster.ratio() + LABEL + 14.0;
    for (n, line) in titles.chunks(columns).enumerate() {
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if !ui.is_rect_visible(rect.expand(height)) {
            continue;
        }
        for (c, t) in line.iter().enumerate() {
            let at = rect.min + vec2(c as f32 * (width + 18.0), 0.0);
            let cell = Rect::from_min_size(at, vec2(width, height - 14.0));
            let builder = egui::UiBuilder::new().id_salt(("title", n, c));
            card(
                &mut ui.new_child(builder.max_rect(cell)),
                cx,
                t,
                None,
                width,
                false,
            );
        }
    }
}

/// A row of outside titles.
pub fn row(ui: &mut Ui, cx: &mut Cx, heading: &str, titles: &[Title], ranked: bool, told: bool) {
    if titles.is_empty() {
        return;
    }
    let width = Art::Poster.width();
    let slot = if ranked { width * 1.42 } else { width };
    shelf(
        ui,
        heading,
        width * Art::Poster.ratio() + LABEL,
        slot,
        titles.len(),
        |ui, i| {
            ui.push_id((heading, i), |ui| {
                card(ui, cx, &titles[i], ranked.then_some(i + 1), width, told);
            });
        },
    );
}

// --- Waiting for streams ---

/// Poring looks for it, or a spinner does, with rings around, and what is being done. `since` is
/// when the wait began.
pub fn searching(ui: &Ui, p: &Painter, center: egui::Pos2, since: f64, name: &str) {
    let now = ui.input(|i| i.time);
    let t = (now - since) as f32;
    let still = ui.style().animation_time == 0.0;
    let phase = if still { 0.0 } else { t };
    let accent = theme::accent();
    // Three rings that leave the middle one after the other.
    for i in 0..3 {
        let k = if still {
            0.35 + i as f32 * 0.25
        } else {
            (phase * 0.55 + i as f32 / 3.0).fract()
        };
        p.circle_stroke(
            center,
            34.0 + k * 60.0,
            Stroke::new(1.5, alpha(accent, (1.0 - k) * 0.28)),
        );
    }
    if crate::pet::pack::HAS_PORING {
        super::poring::wait(p, center + vec2(0.0, 34.0), 100, t);
    } else {
        super::widgets::spin(p, center, 16.0, theme::text());
    }

    let steps = [
        tr("Searching for sources…"),
        tr("Checking what can be played…"),
        tr("Picking the best one…"),
        tr("Almost there…"),
    ];
    let step = ((t / 3.0) as usize).min(steps.len() - 1);
    let text = layout(p, steps[step], semibold(16.0), theme::text(), 420.0, 1);
    let at = center + vec2(-text.size().x / 2.0, 90.0);
    shadowed(p, at, text, theme::text());
    let sub = layout(p, name, regular(13.0), theme::muted(), 420.0, 1);
    p.galley(
        center + vec2(-sub.size().x / 2.0, 116.0),
        sub,
        theme::muted(),
    );
    // A bar that only says that things go on; how long it takes nobody knows.
    let track = Rect::from_center_size(center + vec2(0.0, 144.0), vec2(220.0, 4.0));
    p.rect_filled(track, 2.0, alpha(theme::text(), 0.16));
    let at = if still {
        0.4
    } else {
        ((phase * 1.3).sin() + 1.0) / 2.0
    };
    let knob = Rect::from_min_size(
        pos2(track.left() + at * (track.width() - 70.0), track.top()),
        vec2(70.0, 4.0),
    );
    p.add(Shape::rect_filled(knob, 2.0, accent));
    if !still {
        ui.ctx().request_repaint_after_secs(1.0 / 40.0);
    }
}

/// The page between a click on an outside title and its page on the server. Where nothing can be
/// played, it says why and offers to ask for it.
pub struct Find {
    pub title: Title,
    missing: Option<Missing>,
    since: Option<f64>,
    search: Load<Found>,
    /// Something on the server that may be it.
    similar: Option<Box<Item>>,
    /// Seerr's entry for it, which knows the day and whether it was asked for.
    seerr: Load<Option<Title>>,
    /// The same again after a while, as its state changes on the server.
    news: Load<Option<Title>>,
    asked_at: f64,
    /// Who asked for it.
    who: super::asked::Who,
}

/// Seerr's answer decides whether to look for sources at all, but it isn't waited for longer.
const PATIENCE: f64 = 6.0;
const NEWS: f64 = 60.0;

impl Find {
    pub fn new(title: Title, missing: Option<Missing>) -> Self {
        Self {
            title,
            missing,
            since: None,
            search: Load::Idle,
            similar: None,
            seerr: Load::Idle,
            news: Load::Idle,
            asked_at: 0.0,
            who: Default::default(),
        }
    }

    /// Loads Seerr's entry, and again once a minute while the page is looked at.
    fn ask_seerr(&mut self, ui: &Ui, cx: &Cx, now: f64) {
        let lookup = |cx: &Cx, t: &Title| {
            let s = cx.cfg.requests.session(&cx.me.id)?;
            let t = t.clone();
            Some(cx.rt.fetch(async move { s.lookup(&t).await }))
        };
        if self.seerr.is_idle()
            && let Some(load) = lookup(cx, &self.title)
        {
            (self.seerr, self.asked_at) = (load, now);
        }
        if self.seerr.poll()
            && let Load::Ready(Some(t)) = &self.seerr
        {
            self.title = learn(&self.title, t);
        }
        if matches!(self.seerr, Load::Ready(_)) && super::pet::in_front(ui.ctx()) {
            let left = self.asked_at + NEWS - now;
            if left <= 0.0 && !self.news.is_pending() {
                self.asked_at = now;
                self.news = lookup(cx, &self.title).unwrap_or_default();
            }
            ui.ctx().request_repaint_after_secs(left.max(1.0) as f32);
        }
        // A failure in between isn't worth a word.
        if let Some(Ok(Some(t))) = self.news.take() {
            self.seerr = Load::Ready(Some(t));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.input(|i| i.time);
        let since = *self.since.get_or_insert(now);
        self.ask_seerr(ui, cx, now);
        // A file on the server beats everything. Known without a search, which would be Gelato's.
        let held = cx.held(&Ident::from_title(&self.title));
        if self.missing != Some(Missing::NoSource)
            && let Some(id) = held.filter(|h| !h.streamed).map(|h| h.id.clone())
        {
            cx.act(Action::Instead(detail(&self.title, id)));
            return;
        }
        let release = self.title.release(crate::discover::today());
        // It came out while the page was open or waited behind others.
        self.missing = still_missing(self.missing, release);
        if self.missing.is_none() {
            match release {
                // Whatever turned up now would be something else.
                Release::Coming(_) => self.missing = Some(Missing::NotYet),
                Release::Unknown if self.seerr.is_pending() && now - since < PATIENCE => {
                    // Without motion nothing else asks for the frame that ends this.
                    ui.ctx().request_repaint_after_secs(0.5);
                }
                _ if self.search.is_idle() => {
                    let (c, t) = (cx.client.clone(), self.title.clone());
                    self.search = cx.rt.fetch(crate::discover::find(c, t));
                }
                _ => {}
            }
        }
        self.search.poll();
        match &mut self.search {
            // The server names a later day than the others. Its page would lead back here.
            Load::Ready(Found::Playable(item)) if crate::discover::not_yet(item).is_some() => {
                self.title.released = gstream_api::discover::day(&item.premiere_date);
                self.title.year = item.production_year.or(self.title.year);
                self.missing = Some(Missing::NotYet);
                self.search = Load::Idle;
            }
            Load::Ready(Found::Playable(item)) => {
                cx.act(Action::Instead(Route::Detail((**item).clone())));
                return;
            }
            Load::Ready(Found::NoSource) => self.missing = Some(Missing::NoSource),
            Load::Ready(Found::Nothing(similar)) => {
                self.missing = Some(Missing::NotFound);
                self.similar = similar.take().or(self.similar.take());
            }
            _ => {}
        }
        let failed = matches!(self.search, Load::Failed(_));
        if self.missing.is_none() && !failed {
            let rect = ui.available_rect_before_wrap();
            let p = ui.painter().clone();
            let at = rect.center() - vec2(0.0, 40.0);
            return searching(ui, &p, at, since, &self.title.name);
        }
        let scrolled = egui::ScrollArea::vertical()
            .id_salt("find")
            .auto_shrink(false)
            .show(ui, |ui| {
                self.offer(ui, cx, release);
                super::widgets::page_end(ui);
            });
        super::touch::page(ui, &scrolled);
    }

    fn offer(&mut self, ui: &mut Ui, cx: &mut Cx, release: Release) {
        ui.add_space(theme::top() + 20.0);
        ui.horizontal_top(|ui| {
            ui.add_space(MARGIN);
            let wide = ui.available_width() > 620.0;
            if wide {
                let width = Art::Poster.width() * 1.6;
                let size = vec2(width, width * Art::Poster.ratio());
                let (cover, _) = ui.allocate_exact_size(size, Sense::hover());
                let p = ui.painter().clone();
                let place = super::cover::Place {
                    rect: cover,
                    radius: 18.0,
                    picture: Picture::Web(self.title.poster.clone()),
                };
                if super::cover::page(ui.ctx(), place).is_none()
                    && !cx.images.paint_url(&p, cover, &self.title.poster, 18.0)
                {
                    let font = regular(width * 0.22);
                    super::symbol::paint(
                        &p,
                        cover.center(),
                        icon::FILM_STRIP,
                        font,
                        theme::faint(),
                    );
                }
                ui.add_space(28.0);
            }
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - MARGIN).min(560.0));
                wrapped_plain(ui, &self.title.name, display(32.0), theme::text());
                let mut facts = sub(&self.title);
                if !self.title.genres.is_empty() {
                    let genres: Vec<&str> =
                        self.title.genres.iter().take(3).map(|g| tr(g)).collect();
                    facts = format!("{facts}  ·  {}", genres.join(", "));
                }
                wrapped_plain(ui, &facts, regular(14.0), theme::muted());
                ui.add_space(10.0);
                self.why(ui, cx, release);
                ui.add_space(10.0);
                let color = alpha(theme::text(), 0.85);
                wrapped_plain(ui, &self.title.overview, regular(14.0), color);
                ui.add_space(18.0);
                self.who.of_title(ui, cx, &self.title);
                self.asking(ui, cx, release);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let about = Ident::from_title(&self.title);
                    super::taste::thumbs(ui, cx, &about, None, &self.title.genres, 38.0);
                });
                self.maybe(ui, cx);
            });
        });
    }

    /// What is the matter, each case in its own words.
    fn why(&mut self, ui: &mut Ui, cx: &mut Cx, release: Release) {
        if let Load::Failed(e) = &self.search {
            // Nobody knows yet whether it is there.
            let text = tr("The search for it didn't work.");
            notice(
                ui,
                icon::WIFI_SLASH,
                text,
                &crate::i18n::error(e),
                theme::amber(),
            );
            ui.add_space(4.0);
            if pill(ui, icon::ARROW_CLOCKWISE, tr("Search again"), false).clicked() {
                (self.search, self.since) = (Load::Idle, None);
            }
            return;
        }
        let series = self.title.series;
        match (self.missing, release) {
            (Some(Missing::NotYet), Release::Coming(Some(day))) => {
                let on = [("date", &i18n::day(day) as &dyn std::fmt::Display)];
                let text = tr_with("Coming on {date}", &on);
                notice(
                    ui,
                    icon::CALENDAR_BLANK,
                    tr("Not released yet"),
                    &text,
                    theme::amber(),
                );
            }
            (Some(Missing::NotYet), _) => {
                let text = tr("The day isn't known yet.");
                notice(
                    ui,
                    icon::CALENDAR_BLANK,
                    tr("Not released yet"),
                    text,
                    theme::amber(),
                );
            }
            (Some(Missing::NoSource), _) => {
                let text = tr("Your server knows it, but has nothing that can be played.");
                let title = tr("No confirmed source found");
                notice(ui, icon::FILM_STRIP, title, text, theme::amber());
            }
            _ => {
                let title = if series {
                    tr("Series not found")
                } else {
                    tr("Movie not found")
                };
                let gelato = cx.services.status().map(|s| s.gelato);
                let text = if gelato == Some(Presence::Present) {
                    tr("Neither your library nor Gelato has it.")
                } else {
                    tr("Your library doesn't have it.")
                };
                notice(
                    ui,
                    icon::MAGNIFYING_GLASS_MINUS,
                    title,
                    text,
                    theme::amber(),
                );
            }
        }
    }

    /// Asking for it through Seerr, or how far that is.
    fn asking(&mut self, ui: &mut Ui, cx: &mut Cx, release: Release) {
        if cx.cfg.requests.address(&cx.me.id).is_empty() {
            let text = tr("Connect Seerr to ask for it from here.");
            wrapped(ui, text, regular(13.5), theme::muted());
            ui.add_space(6.0);
            if pill(ui, icon::PLUG, tr("Connect Seerr"), true).clicked() {
                cx.go(Route::Requests);
            }
            return;
        }
        ui.label(egui::RichText::new(tr("Request through Seerr")).font(semibold(15.0)));
        ui.add_space(4.0);
        let entry = match &self.seerr {
            Load::Ready(Some(entry)) => entry.clone(),
            Load::Ready(None) => {
                let name = [("name", &self.title.name as &dyn std::fmt::Display)];
                let text = tr_with("Seerr doesn't know “{name}”.", &name);
                return wrapped(ui, &text, regular(13.5), theme::muted());
            }
            Load::Failed(e) => {
                let ended = matches!(e, gstream_api::Error::Unauthorized);
                let text = if ended {
                    tr("Your sign-in to Seerr has ended. Sign in again to keep requesting.")
                } else {
                    tr("Seerr doesn't answer right now.")
                };
                wrapped(ui, text, regular(13.5), theme::amber());
                ui.add_space(4.0);
                if ended {
                    if pill(ui, icon::PLUG, tr("Connect Seerr"), true).clicked() {
                        cx.go(Route::Requests);
                    }
                } else if pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked() {
                    self.seerr = Load::Idle;
                }
                return;
            }
            _ => return super::widgets::spinner_small(ui),
        };
        let stage = cx.asked.about(&entry).cloned();
        let standing = standing(&entry, release, stage.as_ref());
        if let Some(Stage::Failed(why)) = &stage {
            wrapped(ui, why, regular(13.5), theme::amber());
            ui.add_space(4.0);
        }
        match standing {
            Standing::Asking => {
                ui.add_enabled_ui(false, |ui| {
                    pill(ui, "", tr("Requesting…"), true);
                });
            }
            Standing::Is(reach) => {
                let (text, color) = status(reach).unwrap_or((tr("Requested"), theme::amber()));
                let more = match reach {
                    Reach::Processing => {
                        tr("Seerr passed it on. It appears once your server has it.")
                    }
                    Reach::Available => tr(
                        "Seerr says that your server has it, but nothing certain was found there.",
                    ),
                    _ => tr("It appears once your server has it."),
                };
                notice(ui, icon::CHECK_CIRCLE, text, more, color);
            }
            Standing::Open { rest, doubt } => {
                if rest {
                    let (text, color) = (tr("Partly there"), theme::green());
                    ui.label(egui::RichText::new(text).font(semibold(13.5)).color(color));
                }
                let label = match (entry.series, rest) {
                    (true, true) => tr("Request missing seasons"),
                    (true, false) => tr("Request all seasons"),
                    _ => tr("Request movie"),
                };
                let r = pill(ui, icon::PAPER_PLANE_TILT, label, true);
                if r.clicked() {
                    cx.act(Action::Request(Box::new(entry), r.rect));
                }
                if doubt {
                    ui.add_space(4.0);
                    let text = tr(
                        "Your Seerr believes that the server has it already, because Gelato lists it there. It may close the request without looking for it.",
                    );
                    wrapped(ui, text, regular(12.5), theme::muted());
                }
            }
        }
    }

    /// Something that has the same name, for somebody to decide. Never opened by itself.
    fn maybe(&self, ui: &mut Ui, cx: &mut Cx) {
        let Some(item) = &self.similar else { return };
        ui.add_space(14.0);
        let text = tr("Something with this name is in your library. Is it this one?");
        wrapped(ui, text, regular(13.0), theme::muted());
        let name = match item.production_year {
            Some(y) => format!("{} ({y})", item.name),
            None => item.name.clone(),
        };
        if pill(ui, icon::FILM_STRIP, &name, false).clicked() {
            cx.act(Action::Instead(Route::Detail((**item).clone())));
        }
    }
}

/// "Not yet" only holds until the day has come. Then it is looked for like anything else.
fn still_missing(missing: Option<Missing>, release: Release) -> Option<Missing> {
    missing.filter(|m| *m != Missing::NotYet || release != Release::Out)
}

/// How far asking for a title is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// It can be asked for. `rest` for a series that is partly there, `doubt` if Seerr is wrong
    /// about having it.
    Open {
        rest: bool,
        doubt: bool,
    },
    Asking,
    Is(Reach),
}

fn standing(entry: &Title, release: Release, stage: Option<&Stage>) -> Standing {
    let coming = matches!(release, Release::Coming(_));
    match stage {
        Some(Stage::Asking) => return Standing::Asking,
        Some(Stage::Asked(Availability::Processing)) => return Standing::Is(Reach::Processing),
        Some(Stage::Asked(_)) if entry.availability != Availability::Processing => {
            return Standing::Is(Reach::Requested);
        }
        _ => {}
    }
    match entry.availability {
        Availability::Processing => Standing::Is(Reach::Processing),
        Availability::Requested => Standing::Is(Reach::Requested),
        // Before it is out, that is only Gelato's entry.
        Availability::Available | Availability::Partial if coming && entry.asked => {
            Standing::Is(Reach::Requested)
        }
        Availability::Available | Availability::Partial if coming => Standing::Open {
            rest: false,
            doubt: true,
        },
        Availability::Available => Standing::Is(Reach::Available),
        Availability::Partial if entry.series => Standing::Open {
            rest: true,
            doubt: false,
        },
        Availability::Partial => Standing::Is(Reach::Partial),
        Availability::Unknown if entry.asked => Standing::Is(Reach::Requested),
        Availability::Unknown => Standing::Open {
            rest: false,
            doubt: false,
        },
    }
}

/// Fills in what the first source didn't know.
fn learn(known: &Title, seerr: &Title) -> Title {
    let mut t = known.clone();
    // The day of the source that also says how far it is.
    t.released = seerr.released.or(t.released);
    t.unfinished = seerr.unfinished;
    t.year = t.year.or(seerr.year);
    t.rating = t.rating.or(seerr.rating);
    t.tmdb = t.tmdb.or(seerr.tmdb);
    t.imdb = t.imdb.or_else(|| seerr.imdb.clone());
    for (mine, other) in [
        (&mut t.poster, &seerr.poster),
        (&mut t.overview, &seerr.overview),
    ] {
        if mine.is_empty() {
            mine.clone_from(other);
        }
    }
    if t.genres.is_empty() {
        t.genres.clone_from(&seerr.genres);
    }
    t
}

fn notice(ui: &mut Ui, glyph: &str, title: &str, text: &str, color: Color32) {
    egui::Frame::NONE
        .fill(alpha(color, 0.09))
        .corner_radius(16.0)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                super::symbol::alone(ui, glyph, regular(22.0), color);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    wrapped(ui, title, semibold(15.0), color);
                    wrapped(ui, text, regular(13.0), alpha(theme::text(), 0.8));
                });
            });
        });
}

/// The wait for streams of an item that is on the server already, over `rect`.
pub fn wait(ui: &Ui, rect: Rect, item: &Item, since: f64) {
    let p = ui.painter_at(rect);
    searching(ui, &p, rect.center() - vec2(0.0, 40.0), since, &item.name);
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn entry(availability: Availability, asked: bool, series: bool) -> Title {
        Title {
            name: "Film".into(),
            tmdb: Some(1),
            availability,
            asked,
            series,
            ..Default::default()
        }
    }

    #[test]
    fn every_state_of_seerr_is_told_apart() {
        use Availability::*;
        let out = |a, asked, series| standing(&entry(a, asked, series), Release::Out, None);
        let open = |rest, doubt| Standing::Open { rest, doubt };
        assert_eq!(out(Unknown, false, false), open(false, false));
        assert_eq!(out(Unknown, true, false), Standing::Is(Reach::Requested));
        assert_eq!(out(Requested, true, false), Standing::Is(Reach::Requested));
        assert_eq!(
            out(Processing, true, false),
            Standing::Is(Reach::Processing)
        );
        assert_eq!(out(Available, false, false), Standing::Is(Reach::Available));
        assert_eq!(out(Partial, false, false), Standing::Is(Reach::Partial));
        // Seasons may be missing.
        assert_eq!(out(Partial, true, true), open(true, false));
    }

    #[test]
    fn before_the_release_seerr_is_not_believed_to_have_it() {
        use Availability::*;
        let soon = Release::Coming(NaiveDate::from_ymd_opt(2027, 4, 28));
        let see = |a, asked| standing(&entry(a, asked, false), soon, None);
        let doubt = Standing::Open {
            rest: false,
            doubt: true,
        };
        assert_eq!(see(Available, false), doubt);
        // Asked already: not a second time.
        assert_eq!(see(Available, true), Standing::Is(Reach::Requested));
        assert_eq!(see(Processing, false), Standing::Is(Reach::Processing));
    }

    #[test]
    fn a_click_counts_at_once_and_a_failure_offers_it_again() {
        let e = entry(Availability::Unknown, false, false);
        let see = |s: &Stage| standing(&e, Release::Out, Some(s));
        assert_eq!(see(&Stage::Asking), Standing::Asking);
        let asked = Stage::Asked(Availability::Requested);
        assert_eq!(see(&asked), Standing::Is(Reach::Requested));
        let approved = Stage::Asked(Availability::Processing);
        assert_eq!(see(&approved), Standing::Is(Reach::Processing));
        assert!(matches!(
            see(&Stage::Failed("no".into())),
            Standing::Open { .. }
        ));
        // Later the server knows more than the answer back then.
        let later = entry(Availability::Processing, true, false);
        let standing = standing(&later, Release::Out, Some(&asked));
        assert_eq!(standing, Standing::Is(Reach::Processing));
    }

    #[test]
    fn not_yet_ends_on_the_day_of_release() {
        let day = NaiveDate::from_ymd_opt(2027, 4, 28).unwrap();
        let film = Title {
            released: Some(day),
            ..Default::default()
        };
        let not_yet = Some(Missing::NotYet);
        let before = film.release(day.pred_opt().unwrap());
        assert_eq!(still_missing(not_yet, before), not_yet);
        assert_eq!(still_missing(not_yet, film.release(day)), None);
        // What the search found out has nothing to do with the day.
        for other in [Missing::NotFound, Missing::NoSource] {
            assert_eq!(still_missing(Some(other), Release::Out), Some(other));
        }
    }

    #[test]
    fn seerrs_day_wins_and_gaps_are_filled() {
        let known = Title {
            name: "Film".into(),
            poster: "mine".into(),
            year: Some(2027),
            ..Default::default()
        };
        let seerr = Title {
            released: NaiveDate::from_ymd_opt(2027, 4, 28),
            poster: "theirs".into(),
            overview: "About it".into(),
            ..entry(Availability::Unknown, false, false)
        };
        let t = learn(&known, &seerr);
        assert_eq!((t.released, t.tmdb), (seerr.released, Some(1)));
        assert_eq!(
            (t.poster.as_str(), t.overview.as_str()),
            ("mine", "About it")
        );
    }
}
