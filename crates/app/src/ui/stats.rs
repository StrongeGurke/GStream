//! What this account watched and listened to, counted from the server's own records.

use crate::i18n::{tr, tr_with};
use std::collections::HashMap;

use eframe::egui::{self, RichText, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, ItemList};
use gstream_api::{Client, Error, ItemQuery, SortBy};

use super::symbol;
use super::widgets::{self as w, Art, carousel, failed, heading, page_title, spinner};
use crate::cx::{Action, Cx, Route};
use crate::task::Load;
use crate::theme::{self, display, regular, semibold};

/// Titles looked at per kind; more would only cost the server time.
const MOST: usize = 5000;

#[derive(Default)]
pub struct Stats {
    data: Load<Numbers>,
}

pub struct Numbers {
    movies: ItemList,
    episodes: ItemList,
    songs: ItemList,
    /// Everything there is: movies, episodes, songs.
    total: [usize; 3],
}

async fn collect(c: Client) -> Result<Numbers, Error> {
    let played = |kinds| ItemQuery {
        kinds,
        played: Some(true),
        sort: SortBy::PlayCount,
        descending: true,
        limit: MOST,
        fields: "Genres,PrimaryImageAspectRatio",
        ..Default::default()
    };
    let count = |kinds| ItemQuery {
        kinds,
        limit: 0,
        ..Default::default()
    };
    let mut total = [0; 3];
    for (n, kinds) in total.iter_mut().zip(["Movie", "Episode", "Audio"]) {
        *n = c.items(&count(kinds)).await?.total_record_count;
    }
    Ok(Numbers {
        movies: c.items(&played("Movie")).await?,
        episodes: c.items(&played("Episode")).await?,
        songs: c.items(&played("Audio")).await?,
        total,
    })
}

/// Hours of everything that was played, counting repeats.
fn hours(items: &[Item]) -> f64 {
    let times = |i: &Item| f64::from(i.user_data.play_count.max(1));
    items
        .iter()
        .map(|i| i.runtime() * times(i))
        .sum::<f64>()
        .max(0.0)
        / 3600.0
}

fn genres(items: &[&[Item]]) -> Vec<(String, usize)> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for g in items.iter().flat_map(|l| l.iter()).flat_map(|i| &i.genres) {
        *count.entry(g).or_default() += 1;
    }
    let mut out: Vec<_> = count.into_iter().map(|(g, n)| (g.to_owned(), n)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(8);
    out
}

/// Series by number of watched episodes.
fn series(items: &[Item]) -> Vec<(Item, usize)> {
    let mut found: HashMap<&str, (Item, usize)> = HashMap::new();
    for e in items.iter().filter(|e| !e.series_id.is_empty()) {
        let entry = found.entry(&e.series_id).or_insert_with(|| {
            let mut s = Item {
                id: e.series_id.clone(),
                name: e.series_name.clone(),
                kind: gstream_api::models::Kind::Series,
                ..Default::default()
            };
            if !e.series_primary_image_tag.is_empty() {
                let tag = e.series_primary_image_tag.clone();
                s.image_tags.insert("Primary".into(), tag);
            }
            (s, 0)
        });
        entry.1 += 1;
    }
    let mut out: Vec<_> = found.into_values().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
    out.truncate(12);
    out
}

fn tile(ui: &mut Ui, width: f32, glyph: &str, number: &str, text: &str, sub: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 128.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 20.0, theme::surface());
    let x = r.left() + 20.0;
    let room = width - 40.0;
    let center = pos2(x + 10.0, r.top() + 28.0);
    symbol::paint(p, center, glyph, regular(20.0), theme::muted());
    let g = w::layout(p, number, display(28.0), theme::text(), room, 1);
    let at = pos2(x, r.top() + 42.0 + g.size().y / 2.0);
    if g.size().x < room - 4.0 {
        let id = egui::Id::unique(("statistic", text));
        super::motion::odometer(p, id, at, number, display(28.0), theme::text(), true);
    } else {
        p.galley(pos2(x, r.top() + 42.0), g, theme::text());
    }
    w::line(
        p,
        pos2(x, r.top() + 80.0),
        text,
        semibold(13.0),
        theme::text(),
        room,
    );
    w::line(
        p,
        pos2(x, r.top() + 98.0),
        sub,
        regular(12.0),
        theme::muted(),
        room,
    );
}

impl Stats {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.data.is_idle() {
            self.data = cx.rt.fetch(collect(cx.client.clone()));
        }
        self.data.poll();
        w::page(ui, "stats", |ui| {
            page_title(ui, tr("Your statistics"));
            let n = match &self.data {
                Load::Ready(n) => n,
                Load::Failed(e) => {
                    if failed(ui, &e.clone()) {
                        self.data = Load::Idle;
                    }
                    return;
                }
                _ => return spinner(ui),
            };
            let part = |list: &ItemList, total: usize| {
                let share = list.total_record_count * 100 / total.max(1);
                tr_with(
                    "of {total} · {share}%",
                    &[("total", &total), ("share", &share)],
                )
            };
            let time = hours(&n.movies.items) + hours(&n.episodes.items);
            let music = hours(&n.songs.items);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                let columns = (ui.available_width() / 230.0).floor().clamp(2.0, 5.0);
                let width = (ui.available_width() - 12.0 * (columns - 1.0)) / columns - 0.5;
                let whole = |h: f64| {
                    if h < 1.0 {
                        format!("{:.0} min", h * 60.0)
                    } else if h < 10.0 {
                        format!("{h:.1} h")
                    } else {
                        format!("{h:.0} h")
                    }
                };
                let days = if time < 24.0 {
                    String::new()
                } else {
                    tr_with(
                        "{time} days",
                        &[("time", &format_args!("{:.1}", time / 24.0))],
                    )
                };
                tile(ui, width, icon::CLOCK, &whole(time), tr("Watched"), &days);
                for (glyph, list, text, total) in [
                    (icon::FILM_STRIP, &n.movies, tr("Movies"), n.total[0]),
                    (
                        icon::TELEVISION_SIMPLE,
                        &n.episodes,
                        tr("Episodes"),
                        n.total[1],
                    ),
                    (icon::MUSIC_NOTES, &n.songs, tr("Songs"), n.total[2]),
                ] {
                    let number = list.total_record_count.to_string();
                    tile(ui, width, glyph, &number, text, &part(list, total));
                }
                tile(
                    ui,
                    width,
                    icon::HEADPHONES,
                    &whole(music),
                    tr("Listened"),
                    "",
                );
            });
            ui.add_space(20.0);
            let top = genres(&[&n.movies.items, &n.episodes.items]);
            if let Some(most) = top.first().map(|g| g.1) {
                heading(ui, tr("Favorite genres"));
                for (name, count) in &top {
                    let width = ui.available_width().min(720.0);
                    let (r, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
                    let p = ui.painter();
                    let y = r.center().y;
                    w::line(
                        p,
                        pos2(r.left(), y - 9.0),
                        name,
                        regular(13.5),
                        theme::text(),
                        150.0,
                    );
                    let room = width - 160.0 - 50.0;
                    let mut bar = r;
                    bar.min = pos2(r.left() + 160.0, y - 5.0);
                    bar.max = pos2(bar.left() + room, y + 5.0);
                    p.rect_filled(bar, 5.0, theme::surface());
                    bar.set_width((room * *count as f32 / most as f32).max(10.0));
                    p.rect_filled(bar, 5.0, theme::accent());
                    let at = pos2(r.left() + 160.0 + room + 12.0, y - 9.0);
                    w::line(
                        p,
                        at,
                        &count.to_string(),
                        semibold(13.0),
                        theme::muted(),
                        40.0,
                    );
                }
                ui.add_space(20.0);
            }
            let shows = series(&n.episodes.items).into_iter().map(|s| s.0);
            let shows: Vec<Item> = shows.collect();
            let again = |l: &ItemList| -> Vec<Item> {
                let often = l.items.iter().filter(|i| i.user_data.play_count > 1);
                often.take(12).cloned().collect()
            };
            // Rows bring their own margin, so that they can scroll to the edge.
            let whole = egui::Margin::symmetric(-(theme::MARGIN as i8), 0);
            egui::Frame::NONE.outer_margin(whole).show(ui, |ui| {
                carousel(ui, cx, tr("Most watched series"), &shows, Art::Poster);
                carousel(ui, cx, tr("Watched again"), &again(&n.movies), Art::Poster);
                carousel(ui, cx, tr("Songs on repeat"), &again(&n.songs), Art::Square);
            });
            ui.add_space(8.0);
            let text = tr(
                "Counted from what your server remembers about this account. GStream itself records nothing.",
            );
            ui.label(RichText::new(text).size(12.5).color(theme::muted()));
            if w::pill(ui, icon::CLOCK_COUNTER_CLOCKWISE, tr("History"), false).clicked() {
                cx.act(Action::Go(Route::History));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstream_api::models::Kind;

    #[test]
    fn counts_repeats_genres_and_series() {
        let e = |series: &str, plays, genre: &str| {
            let mut i = Item {
                kind: Kind::Episode,
                series_id: series.into(),
                series_name: series.into(),
                run_time_ticks: 36_000_000_000,
                genres: vec![genre.into()],
                ..Default::default()
            };
            i.user_data.play_count = plays;
            i
        };
        let list = [e("a", 1, "Drama"), e("a", 2, "Drama"), e("b", 0, "Crime")];
        assert_eq!(hours(&list), 4.0);
        assert_eq!(genres(&[&list])[0], ("Drama".into(), 2));
        let s = series(&list);
        assert_eq!((s[0].0.id.as_str(), s[0].1), ("a", 2));
    }
}
