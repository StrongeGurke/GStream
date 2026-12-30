use crate::i18n::{mark, tr, tr_with};
use std::time::Instant;

use eframe::egui::{Id, RichText, ScrollArea, Ui};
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
use crate::theme::{self, MARGIN};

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
        if let Some(e) = self.finder.error.clone() {
            if failed(ui, &e) {
                self.finder.retry();
            }
            return;
        }
        if query.is_empty() {
            self.idle(ui, cx);
            return;
        }
        self.look_beyond(ui, cx, query);
        if self.groups.iter().all(Vec::is_empty) && self.outside.is_empty() {
            if self.finder.busy() || self.beyond.busy() {
                spinner(ui);
            } else {
                empty(
                    ui,
                    icon::MAGNIFYING_GLASS,
                    tr("No results"),
                    &tr_with(
                        "Nothing on your server matches “{query}”.",
                        &[("query", &query)],
                    ),
                );
                self.sources(ui, cx);
            }
            return;
        }
        ScrollArea::vertical()
            .id_salt("search")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add_space(theme::TOP + 6.0);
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
                super::discover::row(ui, cx, tr("Beyond your library"), &self.outside, false);
                self.sources(ui, cx);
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
                !here.iter().any(|h| h.same(&ident))
            });
        }
    }

    /// Who was asked besides the server, and what became of it.
    fn sources(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let sources = self.beyond.sources();
        if sources.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(MARGIN);
            ui.label(RichText::new(tr("Also asked:")).color(theme::muted()));
            let mut failed = false;
            for (name, state) in sources {
                let (text, color) = match state {
                    State::Asking => (tr("searching…"), theme::muted()),
                    State::Answered => (tr("answered"), theme::green()),
                    State::SignedOut => (tr("signed out"), theme::amber()),
                    State::Failed => (tr("doesn't answer"), theme::amber()),
                };
                ui.label(RichText::new(format!("{} · {text}", tr(name))).color(color));
                failed |= state == State::Failed;
                if state == State::SignedOut
                    && pill(ui, icon::PLUG, tr("Sign in to Seerr again"), false).clicked()
                {
                    cx.go(Route::Requests);
                }
            }
            if failed && pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked() {
                self.beyond.retry(cx.rt);
            }
        });
        ui.add_space(8.0);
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
