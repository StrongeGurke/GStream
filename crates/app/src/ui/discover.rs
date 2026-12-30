//! Cards of titles from outside of the library, the search for one of them, the animation while
//! the server looks for streams, and asking Seerr for what it can't find.

use std::f32::consts::TAU;

use eframe::egui::{
    self, Color32, CursorIcon, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2,
    vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::discover::{Availability, Title};
use gstream_api::models::Item;

use super::widgets::{Art, focus_ring, info, layout, line, pill, shadowed, shelf, wrapped_plain};
use crate::cx::{Action, Cx, Route};
use crate::i18n::{tr, tr_with};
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

fn status(t: &Title) -> Option<(&'static str, Color32)> {
    Some(match t.availability {
        Availability::Unknown => return None,
        Availability::Requested => (tr("Requested"), theme::amber()),
        Availability::Processing => (tr("On its way"), theme::amber()),
        Availability::Partial => (tr("Partly there"), theme::green()),
        Availability::Available => (tr("Available"), theme::green()),
    })
}

/// A cover with its labels; `rank` puts a big number beside it.
pub fn card(ui: &mut Ui, cx: &mut Cx, t: &Title, rank: Option<usize>) {
    let width = Art::Poster.width();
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
    if !cx.images.paint_url(&p, image, &t.poster, 14.0) {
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
    if let Some((text, color)) = status(t) {
        let label = layout(&p, text, semibold(11.5), color, image.width() - 20.0, 1);
        let back = Rect::from_min_size(
            image.left_top() + vec2(6.0, 6.0),
            label.size() + vec2(12.0, 6.0),
        );
        p.rect_filled(back, 9.0, Color32::from_black_alpha(215));
        p.galley(back.min + vec2(6.0, 3.0), label, color);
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
    info(&r, &label);
    if r.clicked() {
        cx.go(Route::Find {
            title: t.clone(),
            missing: false,
        });
    }
    r.on_hover_cursor(CursorIcon::PointingHand);
}

/// A row of outside titles.
pub fn row(ui: &mut Ui, cx: &mut Cx, heading: &str, titles: &[Title], ranked: bool) {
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
                card(ui, cx, &titles[i], ranked.then_some(i + 1));
            });
        },
    );
}

// --- Waiting for streams ---

/// Rings and sparks around a magnifier, and what is being done. `since` is when the wait began.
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
            22.0 + k * 46.0,
            Stroke::new(2.0, alpha(accent, (1.0 - k) * 0.55)),
        );
    }
    // Sparks circling on a tilted path.
    for i in 0..9 {
        let a = phase * 2.1 + i as f32 / 9.0 * TAU;
        let depth = (a.sin() + 1.0) / 2.0;
        let at = center + vec2(a.cos() * 52.0, a.sin() * 17.0);
        p.circle_filled(at, 1.6 + depth * 2.4, alpha(accent, 0.3 + depth * 0.7));
    }
    let wobble = vec2((phase * 2.6).cos(), (phase * 2.6).sin()) * 4.0;
    let lens = center + wobble - vec2(3.0, 3.0);
    p.circle_stroke(lens, 11.0, Stroke::new(3.0, theme::text()));
    p.line_segment(
        [lens + vec2(8.0, 8.0), lens + vec2(17.0, 17.0)],
        Stroke::new(3.5, theme::text()),
    );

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
    ui.ctx().request_repaint();
}

/// The page between a click on an outside title and its page on the server.
pub struct Find {
    pub title: Title,
    /// The server is known to have nothing to play.
    missing: bool,
    since: Option<f64>,
    search: Load<Option<Item>>,
    asked: Load<()>,
    /// Seerr's entry for it, which knows its number there and whether it was asked for.
    seerr: Load<Option<Title>>,
}

/// Seerr's entry for a title.
fn matching(found: Vec<Title>, t: &Title) -> Option<Title> {
    let same = |f: &&Title| f.series == t.series;
    found
        .iter()
        .filter(same)
        .find(|f| t.tmdb.is_some() && f.tmdb == t.tmdb)
        .or_else(|| {
            found.iter().filter(same).find(|f| {
                f.name.to_lowercase() == t.name.to_lowercase()
                    && (t.year.is_none() || f.year.is_none() || f.year == t.year)
            })
        })
        .cloned()
}

impl Find {
    pub fn new(title: Title, missing: bool) -> Self {
        Self {
            title,
            missing,
            since: None,
            search: Load::Idle,
            asked: Load::Idle,
            seerr: Load::Idle,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.input(|i| i.time);
        let since = *self.since.get_or_insert(now);
        if self.search.is_idle() && !self.missing {
            let (c, t) = (cx.client.clone(), self.title.clone());
            self.search = cx.rt.fetch(crate::discover::find(c, t));
        }
        self.search.poll();
        self.seerr.poll();
        self.asked.poll();
        match &self.search {
            Load::Ready(Some(item)) => {
                cx.act(Action::Found(Box::new(item.clone())));
                return;
            }
            Load::Ready(None) => self.missing = true,
            Load::Failed(e) => {
                if super::widgets::failed(ui, e) {
                    self.search = Load::Idle;
                    self.since = None;
                }
                return;
            }
            _ => {}
        }
        let rect = ui.available_rect_before_wrap();
        if !self.missing {
            let p = ui.painter().clone();
            searching(
                ui,
                &p,
                rect.center() - vec2(0.0, 40.0),
                since,
                &self.title.name,
            );
            return;
        }
        self.offer(ui, cx);
    }

    /// Nothing to play: asking for it is what is left.
    fn offer(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let session = cx.cfg.requests.session(&cx.me.id);
        if let Some(s) = &session
            && self.seerr.is_idle()
        {
            let (s, t) = (s.clone(), self.title.clone());
            self.seerr = cx
                .rt
                .fetch(async move { s.search(&t.name).await.map(|f| matching(f, &t)) });
        }
        ui.add_space(theme::TOP + 20.0);
        ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            let width = Art::Poster.width() * 1.3;
            let (cover, _) =
                ui.allocate_exact_size(vec2(width, width * Art::Poster.ratio()), Sense::hover());
            let p = ui.painter().clone();
            cx.images.paint_url(&p, cover, &self.title.poster, 18.0);
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - MARGIN).min(560.0));
                wrapped_plain(ui, &self.title.name, display(30.0), theme::text());
                ui.label(egui::RichText::new(sub(&self.title)).color(theme::muted()));
                ui.add_space(6.0);
                wrapped_plain(
                    ui,
                    &self.title.overview,
                    regular(14.0),
                    alpha(theme::text(), 0.85),
                );
                ui.add_space(14.0);
                self.asking(ui, cx, session.is_some());
            });
        });
    }

    fn asking(&mut self, ui: &mut Ui, cx: &mut Cx, connected: bool) {
        super::widgets::wrapped(
            ui,
            tr("There is nothing to play for this yet."),
            semibold(16.0),
            theme::amber(),
        );
        if !connected {
            super::widgets::wrapped(
                ui,
                tr("Connect Seerr to ask for it from here."),
                regular(13.5),
                theme::muted(),
            );
            ui.add_space(6.0);
            if pill(ui, icon::PLUG, tr("Connect Seerr"), true).clicked() {
                cx.go(Route::Requests);
            }
            return;
        }
        if matches!(self.asked, Load::Ready(())) {
            super::widgets::wrapped(
                ui,
                tr("Requested. It appears once your server has it."),
                regular(14.0),
                theme::green(),
            );
            return;
        }
        if let Load::Failed(e) = &self.asked {
            let text = crate::i18n::error(e);
            super::widgets::wrapped(ui, &text, regular(13.5), theme::amber());
        }
        match &self.seerr {
            Load::Ready(Some(found)) => {
                if let Some((text, color)) = status(found) {
                    ui.label(egui::RichText::new(text).color(color));
                }
                // Partly there: a series may miss seasons.
                let open = matches!(found.availability, Availability::Unknown)
                    || (found.series && found.availability == Availability::Partial);
                let Some(tmdb) = found.tmdb.filter(|_| open) else {
                    return;
                };
                let busy = self.asked.is_pending();
                let label = if found.series {
                    tr("Request all seasons")
                } else {
                    tr("Request it")
                };
                ui.add_space(6.0);
                ui.add_enabled_ui(!busy, |ui| {
                    if pill(ui, icon::PAPER_PLANE_TILT, label, true).clicked()
                        && let Some(s) = cx.cfg.requests.session(&cx.me.id)
                    {
                        let series = found.series;
                        self.asked = cx.rt.load(async move { s.ask_for(tmdb, series).await });
                    }
                });
            }
            Load::Ready(None) => {
                let text = tr_with(
                    "Seerr doesn't know “{name}”.",
                    &[("name", &self.title.name)],
                );
                super::widgets::wrapped(ui, &text, regular(13.5), theme::muted());
            }
            Load::Failed(e) => {
                let text = crate::i18n::error(e);
                super::widgets::wrapped(ui, &text, regular(13.5), theme::amber());
                if pill(ui, icon::PLUG, tr("Connect Seerr"), false).clicked() {
                    cx.go(Route::Requests);
                }
            }
            _ => {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                super::widgets::spin(ui.painter(), r.center(), 12.0, theme::text());
            }
        }
    }
}

/// The wait for streams of an item that is on the server already, over `rect`.
pub fn wait(ui: &Ui, rect: Rect, item: &Item, since: f64) {
    let p = ui.painter_at(rect);
    searching(ui, &p, rect.center() - vec2(0.0, 40.0), since, &item.name);
}
