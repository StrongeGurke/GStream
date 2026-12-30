use crate::i18n::{mark, tr, tr_with};
use std::time::Instant;

use eframe::egui::{Id, RichText, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::discover::{Seerr, Title};
use gstream_api::models::{Item, Kind};
use gstream_api::taste::Ident;

use super::widgets::{Art, carousel, empty, failed, pill, spinner};
use crate::beyond::{Allowed, Beyond, State};
use crate::cx::{Cx, Route};
use crate::finder::Finder;
use crate::services::SeerrState;
use crate::task::Load;
use crate::theme::{self, MARGIN, regular, semibold};

/// The query text itself lives in the island.
#[derive(Default)]
pub struct Search {
    finder: Finder,
    groups: [Vec<Item>; GROUPS.len()],
    genres: Load<Vec<Item>>,
    beyond: Beyond,
    /// Whether Seerr is signed in, and the session then.
    seerr: Option<(bool, Option<Seerr>)>,
    /// Titles of `beyond` that the rows above don't show already.
    outside: Vec<Title>,
    /// Versions of the titles and of the rows `outside` was made of.
    made_of: (u64, u64),
}

const GROUPS: [(&str, &[Kind], Art); 11] = [
    (mark("Movies"), &[Kind::Movie], Art::Poster),
    (mark("Shows"), &[Kind::Series], Art::Poster),
    (mark("Episodes"), &[Kind::Episode], Art::Wide),
    (mark("People"), &[Kind::Person], Art::Square),
    (mark("Collections"), &[Kind::BoxSet], Art::Poster),
    (mark("Artists"), &[Kind::MusicArtist], Art::Square),
    (mark("Albums"), &[Kind::MusicAlbum], Art::Square),
    (mark("Songs"), &[Kind::Audio], Art::Square),
    (mark("Books"), &[Kind::Book, Kind::AudioBook], Art::Poster),
    (mark("Photos"), &[Kind::Photo, Kind::PhotoAlbum], Art::Wide),
    (
        mark("Videos & more"),
        &[
            Kind::Video,
            Kind::MusicVideo,
            Kind::Playlist,
            Kind::TvChannel,
        ],
        Art::Wide,
    ),
];

impl Search {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, query: &str) {
        let query = query.trim();
        let version = self.finder.version;
        if let Some(wait) = self.finder.update(cx.client, cx.rt, query, Instant::now()) {
            ui.ctx().request_repaint_after(wait);
        }
        if self.finder.version != version {
            self.sort();
        }
        if query.is_empty() {
            self.idle(ui, cx);
            return;
        }
        self.look_beyond(ui, cx, query);
        let nothing = self.groups.iter().all(Vec::is_empty) && self.outside.is_empty();
        if nothing && let Some(e) = self.finder.error.clone() {
            // Not the same as finding nothing. The others may still have something.
            if !self.beyond.busy() && failed(ui, &e) {
                self.finder.retry();
            }
            if self.beyond.busy() {
                spinner(ui);
            }
            return;
        }
        if nothing {
            ui.add_space(theme::TOP + 6.0);
            self.sources(ui, cx);
            if self.finder.busy() || self.beyond.busy() {
                spinner(ui);
                return;
            }
            let unsure = self.beyond.sources().iter().any(|s| s.1 != State::Answered);
            let text = if unsure {
                tr("Not every source answered, so there may be more.").to_owned()
            } else {
                tr_with(
                    "Nothing matches “{query}”, neither on your server nor beyond it.",
                    &[("query", &query)],
                )
            };
            empty(ui, icon::MAGNIFYING_GLASS, tr("No results"), &text);
            return;
        }
        ScrollArea::vertical()
            .id_salt("search")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add_space(theme::TOP + 2.0);
                self.sources(ui, cx);
                for (n, (title, _, art)) in GROUPS.iter().enumerate() {
                    let items = &self.groups[n];
                    // Rows fade in as they arrive.
                    let id = Id::unique(("search-row", *title));
                    let k = ui.ctx().animate_bool_with_time(
                        id,
                        !items.is_empty(),
                        crate::ui::motion::secs(0.18),
                    );
                    if !items.is_empty() {
                        ui.scope(|ui| {
                            ui.multiply_opacity(k.max(0.05));
                            carousel(ui, cx, tr(title), items, *art);
                        });
                    }
                }
                let beyond = tr("Beyond your library");
                super::discover::row(ui, cx, beyond, &self.outside, false, true);
                super::widgets::page_end(ui);
            });
    }

    fn look_beyond(&mut self, ui: &Ui, cx: &mut Cx, query: &str) {
        let signed_in = cx
            .services
            .status()
            .is_some_and(|s| s.seerr == SeerrState::SignedIn);
        if self.seerr.as_ref().map(|(on, _)| *on) != Some(signed_in) {
            // The sign-in is in the Credential Manager, which isn't asked in every frame.
            let session = cx.cfg.requests.session(&cx.me.id).filter(|_| signed_in);
            self.seerr = Some((signed_in, session));
        }
        let allowed = Allowed {
            seerr: self.seerr.as_ref().and_then(|(_, s)| s.clone()),
            catalogue: cx
                .cfg
                .discovery
                .search_outside
                .then(|| gstream_api::discover::CINEMETA.to_owned()),
        };
        if let Some(wait) = self.beyond.update(cx.rt, query, allowed, Instant::now()) {
            ui.ctx().request_repaint_after(wait);
        }
        cx.catalogue.want();
        let made_of = (self.beyond.version, self.finder.version);
        if self.made_of != made_of {
            self.made_of = made_of;
            let here: Vec<Ident> = self.groups[..2]
                .iter()
                .flatten()
                .filter_map(Ident::of)
                .collect();
            self.outside.clone_from(&self.beyond.titles);
            self.outside.retain(|t| {
                let ident = Ident::from_title(t);
                !here.iter().any(|h| h.surely(&ident))
            });
        }
    }

    /// Who was asked, how far each is and how much it found.
    fn sources(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let beyond = self.beyond.sources();
        if beyond.is_empty() && self.finder.error.is_none() {
            return;
        }
        let server = if self.finder.error.is_some() {
            State::Failed
        } else if self.finder.busy() {
            State::Asking
        } else {
            State::Answered
        };
        let here = self.groups.iter().map(Vec::len).sum();
        let mut all = vec![(mark("Your server"), server, here)];
        all.extend(beyond);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(MARGIN);
            ui.spacing_mut().item_spacing.x = 8.0;
            for (name, state, count) in &all {
                source(ui, tr(name), *state, *count);
            }
            let has = |wanted| all.iter().any(|(_, s, _)| *s == wanted);
            if has(State::SignedOut)
                && pill(ui, icon::PLUG, tr("Sign in to Seerr again"), false).clicked()
            {
                cx.go(Route::Requests);
            }
            if has(State::Failed)
                && pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked()
            {
                self.beyond.retry(cx.rt);
                if server == State::Failed {
                    self.finder.retry();
                }
            }
        });
        ui.add_space(6.0);
    }

    /// Once per answer instead of once per frame.
    fn sort(&mut self) {
        for (group, (_, kinds, _)) in self.groups.iter_mut().zip(GROUPS) {
            group.clear();
            group.extend(
                self.finder
                    .items()
                    .filter(|i| kinds.contains(&i.kind))
                    .cloned(),
            );
        }
    }

    fn idle(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.genres.is_idle() {
            let client = cx.client.clone();
            self.genres = cx.rt.fetch(async move { client.genres("").await });
        }
        self.genres.poll();
        ui.add_space(theme::TOP + 20.0);
        ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            ui.vertical(|ui| {
                super::widgets::page_title(ui, tr("Search"));
                ui.label(
                    RichText::new(tr("Start typing, or browse by genre.")).color(theme::muted()),
                );
                ui.add_space(14.0);
                ui.set_max_width(ui.available_width() - MARGIN);
                if let Some(g) = self.genres.ready() {
                    super::library::genres(ui, cx, g, "", false);
                }
            });
        });
    }
}

/// One source as a small capsule: a ring while it is asked, then the number of titles it knows.
fn source(ui: &mut Ui, name: &str, state: State, count: usize) {
    let (text, color) = match state {
        State::Asking => (String::new(), theme::muted()),
        State::Answered => (count.to_string(), theme::text()),
        State::SignedOut => (tr("signed out").into(), theme::amber()),
        State::Failed => (tr("doesn't answer").into(), theme::amber()),
    };
    let p = ui.painter();
    let label = p.layout_no_wrap(name.to_owned(), regular(12.5), theme::muted());
    let value = p.layout_no_wrap(text.clone(), semibold(12.5), color);
    let width = label.size().x + value.size().x.max(14.0) + 32.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 14.0, theme::surface());
    let y = rect.center().y;
    let at = pos2(rect.left() + 12.0, y - label.size().y / 2.0);
    let x = at.x + label.size().x + 8.0;
    p.galley(at, label, theme::muted());
    if state == State::Asking {
        super::widgets::spin(p, pos2(x + 6.0, y), 5.0, theme::muted());
    } else {
        super::motion::odometer(p, r.id, pos2(x, y), &text, semibold(12.5), color, false);
    }
    let known = if state == State::Asking {
        tr("searching…")
    } else {
        &text
    };
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {known}")));
}
