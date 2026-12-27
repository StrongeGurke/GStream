use std::time::Duration;

use eframe::egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, Kind};
use gstream_api::{Error, ItemQuery, SortBy};

use super::widgets::{Art, carousel, empty, failed, spinner};
use crate::cx::Cx;
use crate::task::Load;
use crate::theme::{self, MARGIN, MUTED};

/// The query text itself lives in the island.
#[derive(Default)]
pub struct Search {
    shown_for: String,
    typed_at: f64,
    results: Load<Vec<Item>>,
    shown: Vec<Item>,
    genres: Load<Vec<Item>>,
}

const GROUPS: [(&str, &[Kind], Art); 9] = [
    ("Movies", &[Kind::Movie], Art::Poster),
    ("Shows", &[Kind::Series], Art::Poster),
    ("Episodes", &[Kind::Episode], Art::Wide),
    ("People", &[Kind::Person], Art::Square),
    ("Collections", &[Kind::BoxSet], Art::Poster),
    ("Artists", &[Kind::MusicArtist], Art::Square),
    ("Albums", &[Kind::MusicAlbum], Art::Square),
    ("Songs", &[Kind::Audio], Art::Square),
    (
        "Videos & more",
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
        let now = ui.input(|i| i.time);
        if query != self.shown_for {
            self.shown_for = query.to_owned();
            self.typed_at = now;
            self.results = Load::Idle;
        }
        let waiting = !query.is_empty() && self.results.is_idle();
        if waiting {
            let left = 0.28 - (now - self.typed_at);
            if left <= 0.0 {
                self.start(cx, query);
            } else {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(left));
            }
        }
        if self.results.poll()
            && let Load::Ready(r) = &mut self.results
        {
            self.shown = std::mem::take(r);
        }
        if let Load::Failed(e) = &self.results {
            if failed(ui, &e.clone()) {
                self.results = Load::Idle;
            }
            return;
        }
        if query.is_empty() {
            self.shown.clear();
            self.idle(ui, cx);
            return;
        }
        let busy = waiting || self.results.is_pending();
        if self.shown.is_empty() {
            if busy {
                spinner(ui);
            } else {
                empty(
                    ui,
                    icon::MAGNIFYING_GLASS,
                    "No results",
                    &format!("Nothing on your server matches “{query}”."),
                );
            }
            return;
        }
        if busy {
            // Old results stay visible, but step back.
            ui.set_opacity(0.55);
        }
        eframe::egui::ScrollArea::vertical()
            .id_salt("search")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add_space(theme::TOP + 6.0);
                for (title, kinds, art) in GROUPS {
                    let items: Vec<Item> = self
                        .shown
                        .iter()
                        .filter(|i| kinds.contains(&i.kind))
                        .cloned()
                        .collect();
                    carousel(ui, cx, title, &items, art);
                }
                super::widgets::page_end(ui);
            });
    }

    fn start(&mut self, cx: &Cx, query: &str) {
        let (client, term) = (cx.client.clone(), query.to_owned());
        self.results = cx.rt.load(async move {
            let find = |kinds, limit| {
                let q = ItemQuery {
                    search: term.clone(),
                    kinds,
                    limit,
                    sort: SortBy::Name,
                    ..Default::default()
                };
                let client = client.clone();
                async move { client.items(&q).await.map(|l| l.items) }
            };
            let (video, episodes, music, people, artists) = tokio::join!(
                find(
                    "Movie,Series,BoxSet,Video,MusicVideo,Playlist,TvChannel",
                    80
                ),
                find("Episode", 24),
                find("MusicAlbum,Audio", 60),
                client.search_people(&term),
                client.search_artists(&term),
            );
            // Only fail if the main search did; the rest is a bonus.
            let mut out = video?;
            for extra in [episodes, music, people, artists] {
                out.extend(extra.unwrap_or_else(|e: Error| {
                    log::warn!("partial search result: {e}");
                    Vec::new()
                }));
            }
            Ok(out)
        });
    }

    fn idle(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.genres.is_idle() {
            let client = cx.client.clone();
            self.genres = cx.rt.load(async move { client.genres("").await });
        }
        self.genres.poll();
        ui.add_space(theme::TOP + 20.0);
        ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            ui.vertical(|ui| {
                super::widgets::page_title(ui, "Search");
                ui.label(RichText::new("Start typing, or browse by genre.").color(MUTED));
                ui.add_space(14.0);
                ui.set_max_width(ui.available_width() - MARGIN);
                if let Some(g) = self.genres.ready() {
                    super::library::genres(ui, cx, g, "", false);
                }
            });
        });
    }
}
