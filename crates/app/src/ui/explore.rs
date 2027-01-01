//! Everything there is to find in one place: the library and, with Gelato, Seerr or the public
//! catalogue, what lies beyond it. A filter only applies where the source knows the answer, and
//! the page says what it left out because of that.

use eframe::egui::{RichText, ScrollArea, Ui, vec2};
use egui_phosphor::regular as icon;
use gstream_api::discover::Title;
use gstream_api::models::{Filters, Item};
use gstream_api::taste::Ident;
use gstream_api::{Client, Error, ItemQuery, SortBy};

use super::widgets::{self as w, Art, chip_with, empty, failed, grid, page_title, spinner};
use super::{discover, motion};
use crate::cx::{Cx, Route};
use crate::discover::{Reach, Shelves, merge};
use crate::i18n::{tr, tr_count, tr_with};
use crate::task::Load;
use crate::theme::{self, regular};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kinds {
    #[default]
    All,
    Movies,
    Series,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Where {
    #[default]
    Everywhere,
    Library,
    Gelato,
    Requested,
    Requestable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sharpness {
    #[default]
    Any,
    Hd,
    Uhd,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Wish {
    kinds: Kinds,
    place: Where,
    genre: String,
    decade: Option<i32>,
    sharpness: Sharpness,
    hdr: bool,
    language: String,
    played: Option<bool>,
}

impl Wish {
    /// Asks for something only a file has, which nobody knows of a title from elsewhere.
    fn about_files(&self) -> bool {
        self.sharpness != Sharpness::Any || self.hdr || !self.language.is_empty()
    }

    fn library(&self) -> bool {
        matches!(
            self.place,
            Where::Everywhere | Where::Library | Where::Gelato
        )
    }

    fn query(&self) -> ItemQuery {
        ItemQuery {
            kinds: match self.kinds {
                Kinds::All => "Movie,Series",
                Kinds::Movies => "Movie",
                Kinds::Series => "Series",
            },
            sort: SortBy::Rating,
            descending: true,
            genre: self.genre.clone(),
            decade: self.decade,
            hd: self.sharpness == Sharpness::Hd,
            uhd: self.sharpness == Sharpness::Uhd,
            language: self.language.clone(),
            played: self.played,
            limit: MOST,
            fields: if self.hdr {
                "PrimaryImageAspectRatio,ProviderIds,Genres,MediaStreams"
            } else {
                "PrimaryImageAspectRatio,ProviderIds,Genres"
            },
            count: false,
            ..Default::default()
        }
    }

    /// Whether a title from outside belongs here. Its state is what `reach` found out.
    fn fits(&self, t: &Title, reach: Reach, played: bool) -> bool {
        let kind = match self.kinds {
            Kinds::All => true,
            Kinds::Movies => !t.series,
            Kinds::Series => t.series,
        };
        let genre =
            self.genre.is_empty() || t.genres.iter().any(|g| g.eq_ignore_ascii_case(&self.genre));
        let decade = self
            .decade
            .is_none_or(|d| t.year.is_some_and(|y| (d..d + 10).contains(&y)));
        let place = match self.place {
            // What the server has is in the grid of the library.
            Where::Everywhere => !matches!(reach, Reach::Library | Reach::Streamed),
            Where::Library | Where::Gelato => false,
            Where::Requested => reach.asked(),
            Where::Requestable => matches!(reach, Reach::Requestable | Reach::Findable),
        };
        // Outside of the library nothing was watched, as far as anybody knows.
        let seen = self.played.is_none_or(|p| p == played);
        kind && genre && decade && place && seen && !self.about_files()
    }
}

/// The server can't filter by HDR and Gelato, so this many of the best rated are looked through.
const MOST: usize = 600;

fn is_hdr(item: &Item) -> bool {
    let known = |r: &str| !matches!(r, "" | "SDR" | "Unknown");
    item.media_streams
        .iter()
        .chain(item.media_sources.iter().flat_map(|s| &s.media_streams))
        .any(|s| s.kind == "Video" && known(&s.video_range_type))
}

#[derive(Default)]
pub struct Explore {
    wish: Wish,
    /// What `items` were loaded for.
    asked: Option<Wish>,
    items: Load<Vec<Item>>,
    /// As many as were looked through at most.
    full: bool,
    filters: Load<Filters>,
    shelves: Load<Shelves>,
    outside: Vec<Title>,
    version: Option<u32>,
}

async fn collect(client: Client, wish: Wish) -> Result<Vec<Item>, Error> {
    let mut items = client.items(&wish.query()).await?.items;
    items.retain(|i| {
        (!wish.hdr || is_hdr(i)) && (wish.place != Where::Gelato || gstream_api::is_streamed(i))
    });
    Ok(items)
}

impl Explore {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.load(cx);
        let error = match &self.items {
            Load::Failed(e) => Some(e.clone()),
            _ => None,
        };
        let scrolled = ScrollArea::vertical()
            .id_salt("explore")
            .auto_shrink(false)
            .show(ui, |ui| {
                eframe::egui::Frame::NONE
                    .inner_margin(eframe::egui::Margin {
                        left: theme::MARGIN as i8,
                        right: theme::MARGIN as i8,
                        top: theme::top() as i8,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        page_title(ui, tr("Discover"));
                        self.controls(ui, cx);
                        ui.add_space(10.0);
                        if let Some(e) = &error {
                            if failed(ui, e) {
                                self.asked = None;
                            }
                            return;
                        }
                        let key = format!("{:?}", self.wish);
                        motion::fresh(ui, "explore", key, vec2(0.0, 14.0), |ui| {
                            self.results(ui, cx);
                        });
                    });
                w::page_end(ui);
            });
        super::touch::page(ui, &scrolled);
    }

    fn load(&mut self, cx: &mut Cx) {
        if self.filters.is_idle() {
            let c = cx.client.clone();
            self.filters = cx.rt.fetch(async move {
                let mut all = c.filters("", "Movie,Series").await?;
                // Languages are only known for one kind at a time.
                all.audio_languages = c.filters("", "Movie").await?.audio_languages;
                Ok(all)
            });
        }
        self.filters.poll();
        if self.shelves.is_idle() && cx.services.status().is_some() {
            self.shelves = crate::discover::load_shelves(cx);
        }
        let arrived = self.shelves.poll();
        if arrived || self.version != Some(cx.cfg.discovery.version) {
            self.version = Some(cx.cfg.discovery.version);
            let said = cx.cfg.feedback();
            self.outside = self.shelves.ready().map_or_else(Vec::new, |s| {
                let all = [&s.requested, &s.top, &s.movies, &s.series, &s.soon];
                let mut all = merge(all.map(Clone::clone));
                all.retain(|t| said.allows_title(t));
                all
            });
            if !arrived {
                // Also what was hidden before may be back, for example after an undo.
                self.asked = None;
            }
        }
        if self.asked.as_ref() != Some(&self.wish) {
            self.asked = Some(self.wish.clone());
            self.items = if self.wish.library() {
                cx.rt.fetch(collect(cx.client.clone(), self.wish.clone()))
            } else {
                Load::Ready(Vec::new())
            };
        }
        if self.items.poll()
            && let Load::Ready(items) = &mut self.items
        {
            self.full = items.len() >= MOST;
            let said = cx.cfg.feedback();
            items.retain(|i| said.allows_item(i));
        }
    }

    fn controls(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let gelato = cx
            .services
            .status()
            .is_some_and(|s| s.gelato == gstream_api::services::Presence::Present);
        let seerr = !cx.cfg.requests.address(&cx.me.id).is_empty();
        let wish = &mut self.wish;
        ui.horizontal_wrapped(|ui| {
            let kinds = [
                (Kinds::All, tr("Movies and shows")),
                (Kinds::Movies, tr("Movies")),
                (Kinds::Series, tr("Shows")),
            ];
            motion::tabs_in_row(ui, "explore-kinds", &mut wish.kinds, &kinds);
            ui.add_space(10.0);
            let mut places = vec![
                (tr("Everywhere"), Where::Everywhere),
                (tr("In your library"), Where::Library),
            ];
            if gelato {
                places.push((tr("Available through Gelato"), Where::Gelato));
            }
            if seerr {
                places.push((tr("Requested"), Where::Requested));
            }
            if gelato || seerr {
                places.push((tr("Not there yet"), Where::Requestable));
            }
            pick(
                ui,
                icon::MAP_PIN,
                tr("Everywhere"),
                &mut wish.place,
                &places,
            );
            let known = self.filters.ready();
            let genres: Vec<(&str, String)> = known
                .iter()
                .flat_map(|f| &f.genres)
                .map(|g| (g.as_str(), g.clone()))
                .collect();
            pick(ui, icon::MASK_HAPPY, tr("Genre"), &mut wish.genre, &genres);
            let mut decades: Vec<i32> = known
                .iter()
                .flat_map(|f| &f.years)
                .map(|y| y.div_euclid(10) * 10)
                .collect();
            decades.sort_unstable();
            decades.dedup();
            let decades: Vec<(String, Option<i32>)> = decades
                .into_iter()
                .rev()
                .map(|d| (format!("{d}–{}", d + 9), Some(d)))
                .collect();
            let decades: Vec<(&str, Option<i32>)> =
                decades.iter().map(|(n, d)| (n.as_str(), *d)).collect();
            pick(
                ui,
                icon::CALENDAR_BLANK,
                tr("Year"),
                &mut wish.decade,
                &decades,
            );
            let sizes = [("HD", Sharpness::Hd), ("4K", Sharpness::Uhd)];
            pick(
                ui,
                icon::MONITOR,
                tr("Resolution"),
                &mut wish.sharpness,
                &sizes,
            );
            let languages: Vec<(&str, String)> = known
                .iter()
                .flat_map(|f| &f.audio_languages)
                .map(|l| (l.name.as_str(), l.value.clone()))
                .collect();
            if !languages.is_empty() {
                pick(
                    ui,
                    icon::WAVEFORM,
                    tr("Audio language"),
                    &mut wish.language,
                    &languages,
                );
            }
            let seen = [(tr("Unwatched"), Some(false)), (tr("Watched"), Some(true))];
            pick(ui, icon::EYE, tr("Watched or not"), &mut wish.played, &seen);
            if w::chip(ui, "HDR", wish.hdr).clicked() {
                wish.hdr = !wish.hdr;
            }
            let plain = Wish {
                kinds: wish.kinds,
                ..Default::default()
            };
            if *wish != plain && chip_with(ui, icon::X, tr("Clear filters"), "", false).clicked() {
                *wish = plain;
            }
            if w::round(
                ui,
                icon::SLIDERS_HORIZONTAL,
                tr("Discovery settings"),
                32.0,
                false,
            )
            .clicked()
            {
                cx.go(Route::Discovery);
            }
        });
    }

    fn results(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(items) = self.items.ready() else {
            spinner(ui);
            return;
        };
        let outside: Vec<&Title> = self
            .outside
            .iter()
            .filter(|t| {
                let played = cx.held(&Ident::from_title(t)).is_some_and(|h| h.played);
                self.wish.fits(t, cx.reach(t), played)
            })
            .collect();
        let note = |ui: &mut Ui, text: &str| {
            w::wrapped(ui, text, regular(12.5), theme::muted());
        };
        let elsewhere = matches!(
            self.wish.place,
            Where::Everywhere | Where::Requested | Where::Requestable
        );
        if elsewhere && self.wish.about_files() && !self.outside.is_empty() {
            note(
                ui,
                tr(
                    "Resolution, HDR and languages are only known for files on your server, so titles from elsewhere are left out.",
                ),
            );
        }
        if self.full {
            let text = tr_with(
                "These are the {n} best rated. More filters show others.",
                &[("n", &MOST)],
            );
            note(ui, &text);
        }
        if items.is_empty() && outside.is_empty() {
            if elsewhere && self.shelves.is_pending() {
                spinner(ui);
            } else {
                empty(
                    ui,
                    icon::COMPASS,
                    tr("Nothing fits"),
                    tr("Take a filter away to see more."),
                );
            }
            return;
        }
        if !outside.is_empty() {
            if self.wish.place == Where::Everywhere {
                w::heading(ui, tr("Beyond your library"));
            }
            discover::grid(ui, cx, &outside);
            ui.add_space(12.0);
        }
        if !items.is_empty() {
            if self.wish.place == Where::Everywhere {
                ui.horizontal(|ui| {
                    w::heading(ui, tr("On your server"));
                    let count = tr_count("{n} title", "{n} titles", items.len());
                    ui.label(RichText::new(count).color(theme::muted()));
                });
            }
            grid(ui, cx, items.len(), Art::Poster, |i| items.get(i), |_| {});
        }
    }
}

/// A chip that opens a list. The first click on what is chosen takes it away again.
fn pick<T: PartialEq + Clone + Default>(
    ui: &mut Ui,
    glyph: &str,
    name: &str,
    value: &mut T,
    options: &[(&str, T)],
) {
    let chosen = options.iter().find(|(_, v)| v == value).map(|(n, _)| *n);
    let on = *value != T::default();
    let label = chosen.filter(|_| on).unwrap_or(name);
    let r = chip_with(ui, glyph, label, icon::CARET_DOWN, on);
    let long = options.len() > w::LONG_LIST;
    if r.clicked() {
        w::new_search(ui.ctx(), name);
    }
    let mut menu = motion::menu(&r);
    if long {
        use eframe::egui::PopupCloseBehavior::CloseOnClickOutside;
        menu = menu.close_behavior(CloseOnClickOutside);
    }
    menu.show(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let mut entries = |ui: &mut Ui, typed: &str| {
            for (n, v) in options {
                if w::matches(n, typed) && w::choice(ui, "", n, v == value) {
                    *value = if v == value { T::default() } else { v.clone() };
                }
            }
        };
        if long {
            w::search_list(ui, name, entries);
        } else {
            entries(ui, "");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::MediaStream;

    fn title(series: bool, genre: &str, year: Option<i32>) -> Title {
        Title {
            name: "T".into(),
            series,
            genres: vec![genre.into()],
            year,
            ..Default::default()
        }
    }

    #[test]
    fn filters_never_guess() {
        let t = title(false, "Drama", Some(2015));
        let fits = |w: Wish| w.fits(&t, Reach::Requestable, false);
        assert!(fits(Wish::default()));
        let genre = |g: &str| Wish {
            genre: g.into(),
            ..Default::default()
        };
        assert!(fits(genre("drama")) && !fits(genre("Comedy")));
        let decade = |d| Wish {
            decade: Some(d),
            ..Default::default()
        };
        assert!(fits(decade(2010)) && !fits(decade(2020)));
        // Unknown isn't the same as fitting.
        let undated = title(false, "Drama", None);
        assert!(!decade(2010).fits(&undated, Reach::Requestable, false));
        for w in [
            Wish {
                hdr: true,
                ..Default::default()
            },
            Wish {
                sharpness: Sharpness::Uhd,
                ..Default::default()
            },
            Wish {
                language: "ger".into(),
                ..Default::default()
            },
        ] {
            assert!(!fits(w));
        }
    }

    #[test]
    fn places_follow_the_state_of_a_title() {
        let t = title(true, "Drama", Some(2015));
        let at = |place, reach| {
            let w = Wish {
                place,
                ..Default::default()
            };
            w.fits(&t, reach, false)
        };
        assert!(at(Where::Requested, Reach::Processing));
        assert!(!at(Where::Requested, Reach::Requestable));
        assert!(at(Where::Requestable, Reach::Findable));
        assert!(!at(Where::Everywhere, Reach::Library));
        assert!(at(Where::Everywhere, Reach::Missing));
        assert!(!at(Where::Library, Reach::Library));
    }

    #[test]
    fn hdr_is_only_what_the_server_measured() {
        let with = |range: &str| Item {
            media_streams: vec![MediaStream {
                kind: "Video".into(),
                video_range_type: range.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for hdr in ["HDR10", "HLG", "DOVIWithHDR10"] {
            assert!(is_hdr(&with(hdr)), "{hdr}");
        }
        for other in ["", "SDR", "Unknown"] {
            assert!(!is_hdr(&with(other)), "{other}");
        }
    }
}
