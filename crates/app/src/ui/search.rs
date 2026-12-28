use crate::i18n::{mark, tr, tr_with};
use std::time::Instant;

use eframe::egui::{Id, RichText, ScrollArea, Ui};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, Kind};

use super::widgets::{Art, carousel, empty, failed, spinner};
use crate::cx::Cx;
use crate::finder::Finder;
use crate::task::Load;
use crate::theme::{self, MARGIN};

/// The query text itself lives in the island.
#[derive(Default)]
pub struct Search {
    finder: Finder,
    groups: [Vec<Item>; GROUPS.len()],
    genres: Load<Vec<Item>>,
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
        if self.groups.iter().all(Vec::is_empty) {
            if self.finder.busy() {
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
                super::widgets::page_end(ui);
            });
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
