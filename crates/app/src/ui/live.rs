//! Live TV: channels, programme guide, recordings and scheduled timers.

use crate::i18n::{tr, tr_with};
use std::collections::HashMap;

use chrono::{DateTime, Local, SecondsFormat, TimeDelta, Timelike, Utc};
use eframe::egui::{self, Color32, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, Timer};

use super::motion;
use super::symbol;
use super::widgets::{
    self as w, Art, chip, empty, failed, grid, layout, line, page_title, pill, round, spinner,
};
use crate::cx::{Action, Cx};
use crate::i18n;
use crate::task::Load;
use crate::theme::{self, regular, semibold};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Channels,
    Guide,
    Recordings,
    Scheduled,
}

const HOURS: i64 = 4;

#[derive(Default)]
pub struct Live {
    tab: Tab,
    channels: Load<Vec<Item>>,
    programs: Load<Vec<Item>>,
    recordings: Load<Vec<Item>>,
    timers: Load<(Vec<Timer>, Vec<Timer>)>,
    from: Option<DateTime<Utc>>,
    fetched_at: f64,
    changing: Load<&'static str>,
}

pub fn time(iso: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

fn hm(t: DateTime<Utc>) -> String {
    t.with_timezone(&Local).format("%H:%M").to_string()
}

/// A moment in the past, like `Dec 27, 2026, 14:05`.
pub fn moment(iso: &str) -> String {
    time(iso)
        .map(|t| {
            let day = i18n::date(&t.with_timezone(&Local), i18n::Date::Day);
            format!("{day}, {}", hm(t))
        })
        .unwrap_or_default()
}

/// Air dates are calendar days, so no time zone conversion.
pub fn date(iso: &str) -> String {
    time(iso)
        .map(|t| i18n::date(&t, i18n::Date::Day))
        .unwrap_or_default()
}

fn half_hour(t: DateTime<Utc>) -> DateTime<Utc> {
    t - TimeDelta::seconds(i64::from(t.minute() % 30 * 60 + t.second()))
        - TimeDelta::nanoseconds(i64::from(t.nanosecond()))
}

/// Horizontal position of a programme inside the visible window, as fractions.
fn span(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    from: DateTime<Utc>,
    hours: i64,
) -> Option<(f32, f32)> {
    let total = (hours * 3600) as f32;
    let at = |t: DateTime<Utc>| ((t - from).num_seconds() as f32 / total).clamp(0.0, 1.0);
    let (a, b) = (at(start), at(end));
    (b > a).then_some((a, b))
}

impl Live {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.input(|i| i.time);
        // Current programmes change; refresh them now and then while the page is open.
        if self.channels.is_idle() || (now - self.fetched_at > 300.0 && !self.channels.is_pending())
        {
            self.fetched_at = now;
            let c = cx.client.clone();
            self.channels = cx.rt.load(async move { c.channels().await });
        }
        self.channels.poll();
        self.programs.poll();
        self.recordings.poll();
        self.timers.poll();
        match self.changing.take() {
            Some(Ok(msg)) => {
                cx.act(Action::Toast(msg.into()));
                self.timers = Load::Idle;
                self.programs = Load::Idle;
            }
            Some(Err(e)) => cx.act(Action::Toast(crate::i18n::error(&e))),
            None => {}
        }
        w::page(ui, "live", |ui| {
            page_title(ui, tr("Live TV"));
            let tabs = [
                (Tab::Channels, tr("Channels")),
                (Tab::Guide, tr("Guide")),
                (Tab::Recordings, tr("Recordings")),
                (Tab::Scheduled, tr("Scheduled")),
            ];
            motion::tabs(ui, "live", &mut self.tab, &tabs);
            ui.add_space(12.0);
            if let Load::Failed(e) = &self.channels {
                if failed(ui, &e.clone()) {
                    self.channels = Load::Idle;
                }
                return;
            }
            let Some(channels) = self.channels.ready() else {
                spinner(ui);
                return;
            };
            if channels.is_empty() && matches!(self.tab, Tab::Channels | Tab::Guide) {
                empty(
                    ui,
                    icon::BROADCAST,
                    tr("No channels"),
                    tr("Set up a tuner on your Jellyfin server to watch live TV here."),
                );
                return;
            }
            match self.tab {
                Tab::Channels => grid(
                    ui,
                    cx,
                    channels.len(),
                    Art::Square,
                    |i| channels.get(i),
                    |_| {},
                ),
                Tab::Guide => self.guide(ui, cx),
                Tab::Recordings => self.recordings(ui, cx),
                Tab::Scheduled => self.scheduled(ui, cx),
            }
        });
    }

    fn recordings(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.recordings.is_idle() {
            let c = cx.client.clone();
            self.recordings = cx.rt.load(async move { c.recordings().await });
        }
        match &self.recordings {
            Load::Ready(r) if r.is_empty() => empty(
                ui,
                icon::RECORD,
                tr("No recordings"),
                tr("Record a programme from the guide."),
            ),
            Load::Ready(r) => grid(ui, cx, r.len(), Art::Wide, |i| r.get(i), |_| {}),
            Load::Failed(e) => {
                if failed(ui, &e.clone()) {
                    self.recordings = Load::Idle;
                }
            }
            _ => spinner(ui),
        }
    }

    fn scheduled(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.timers.is_idle() {
            let c = cx.client.clone();
            self.timers = cx
                .rt
                .load(async move { Ok((c.timers().await?, c.series_timers().await?)) });
        }
        let (timers, series) = match &self.timers {
            Load::Ready(t) => t,
            Load::Failed(e) => {
                if failed(ui, &e.clone()) {
                    self.timers = Load::Idle;
                }
                return;
            }
            _ => return spinner(ui),
        };
        if timers.is_empty() && series.is_empty() {
            empty(
                ui,
                icon::CLOCK,
                tr("Nothing scheduled"),
                tr("Record a programme from the guide."),
            );
            return;
        }
        let mut cancel = None;
        for (title, list, is_series) in [
            (tr("Upcoming"), timers, false),
            (tr("Series"), series, true),
        ] {
            if list.is_empty() {
                continue;
            }
            w::heading(ui, title);
            for t in list {
                ui.push_id(&t.id, |ui| {
                    ui.horizontal(|ui| {
                        symbol::alone(ui, icon::RECORD, regular(18.0), theme::red());
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(&t.name).font(semibold(14.5)));
                            let when = match (time(&t.start_date), time(&t.end_date)) {
                                (Some(a), Some(b)) if !is_series => {
                                    format!(
                                        "{} {} – {}  ·  ",
                                        i18n::date(&a.with_timezone(&Local), i18n::Date::Short),
                                        hm(a),
                                        hm(b)
                                    )
                                }
                                _ => String::new(),
                            };
                            ui.label(
                                RichText::new(format!("{when}{}", t.channel_name))
                                    .size(12.5)
                                    .color(theme::muted()),
                            );
                        });
                        if cx.me.policy.enable_live_tv_management
                            && ui
                                .with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        round(ui, icon::X, tr("Cancel recording"), 36.0, false)
                                            .clicked()
                                    },
                                )
                                .inner
                        {
                            cancel = Some((t.id.clone(), is_series));
                        }
                    });
                });
            }
            ui.add_space(14.0);
        }
        if let Some((id, is_series)) = cancel {
            let c = cx.client.clone();
            self.changing = cx.rt.load(async move {
                c.cancel_timer(&id, is_series)
                    .await
                    .map(|()| tr("Recording cancelled"))
            });
        }
    }

    fn guide(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = Utc::now();
        let from = *self.from.get_or_insert_with(|| half_hour(now));
        let mut shift = 0;
        ui.horizontal(|ui| {
            if round(ui, icon::CARET_LEFT, tr("Earlier"), 34.0, false).clicked() {
                shift = -2;
            }
            let day = i18n::date(&from.with_timezone(&Local), i18n::Date::Weekday);
            let day = format!("{day} · {}", hm(from));
            ui.label(RichText::new(day).font(semibold(14.5)));
            if round(ui, icon::CARET_RIGHT, tr("Later"), 34.0, false).clicked() {
                shift = 2;
            }
            if chip(ui, tr("Now"), false).clicked() {
                self.from = None;
                self.programs = Load::Idle;
            }
        });
        if shift != 0 {
            self.from = Some(from + TimeDelta::hours(shift));
            self.programs = Load::Idle;
        }
        if self.programs.is_idle() {
            let iso = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Secs, true);
            let from = self.from.unwrap_or_else(|| half_hour(now));
            let (c, a, b) = (
                cx.client.clone(),
                iso(from),
                iso(from + TimeDelta::hours(HOURS)),
            );
            self.programs = cx.rt.load(async move { c.guide(&a, &b).await });
        }
        let Some(channels) = self.channels.ready() else {
            return;
        };
        let programs = match &self.programs {
            Load::Ready(p) => p,
            Load::Failed(e) => {
                if failed(ui, &e.clone()) {
                    self.programs = Load::Idle;
                }
                return;
            }
            _ => return spinner(ui),
        };
        let mut by_channel: HashMap<&str, Vec<&Item>> = HashMap::new();
        for p in programs {
            by_channel.entry(&p.channel_id).or_default().push(p);
        }

        const SIDE: f32 = 190.0;
        const ROW: f32 = 64.0;
        let width = ui.available_width();
        let lane = width - SIDE;
        let (head, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        for i in 0..HOURS * 2 {
            let x = head.left() + SIDE + lane * i as f32 / (HOURS * 2) as f32;
            ui.painter().text(
                pos2(x + 6.0, head.center().y),
                egui::Align2::LEFT_CENTER,
                hm(from + TimeDelta::minutes(30 * i)),
                regular(12.5),
                theme::faint(),
            );
        }
        let mut record = None;
        let scrolled = ScrollArea::vertical()
            .id_salt("guide")
            .auto_shrink(false)
            .max_height((ui.clip_rect().bottom() - ui.cursor().top() - 20.0).max(300.0))
            .show_rows(
                ui,
                ROW - ui.spacing().item_spacing.y,
                channels.len(),
                |ui, range| {
                    for ch in &channels[range] {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(width, ROW - ui.spacing().item_spacing.y),
                            Sense::hover(),
                        );
                        let side = Rect::from_min_size(rect.min, vec2(SIDE - 10.0, rect.height()));
                        let r = ui
                            .interact(side, ui.scope_id().with(&ch.id), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let p = ui.painter().clone();
                        let lit = ui.ctx().animate_bool(r.id, r.hovered());
                        p.rect_filled(side, 12.0, theme::raised().gamma_multiply(lit));
                        let logo = Rect::from_center_size(
                            side.left_center() + vec2(28.0, 0.0),
                            vec2(38.0, 38.0),
                        );
                        let art = ch.poster();
                        if !cx.images.paint(&p, cx.client, logo, art.as_ref(), 8.0) {
                            let glyph = w::glyph_of(ch.kind);
                            symbol::paint(&p, logo.center(), glyph, regular(18.0), theme::faint());
                        }
                        line(
                            &p,
                            side.min + vec2(56.0, 10.0),
                            &ch.name,
                            semibold(13.0),
                            theme::text(),
                            SIDE - 74.0,
                        );
                        line(
                            &p,
                            side.min + vec2(56.0, 28.0),
                            &ch.channel_number,
                            regular(12.0),
                            theme::muted(),
                            SIDE - 74.0,
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                tr_with("Watch {name}", &[("name", &ch.name)]),
                            )
                        });
                        if r.clicked() {
                            cx.act(Action::Play {
                                item: ch.clone(),
                                from_start: false,
                                shuffle: false,
                            });
                        }
                        for pr in by_channel.get(ch.id.as_str()).into_iter().flatten() {
                            let (Some(a), Some(b)) = (time(&pr.start_date), time(&pr.end_date))
                            else {
                                continue;
                            };
                            let Some((fa, fb)) = span(a, b, from, HOURS) else {
                                continue;
                            };
                            let cell = Rect::from_min_max(
                                pos2(rect.left() + SIDE + lane * fa, rect.top()),
                                pos2(rect.left() + SIDE + lane * fb - 4.0, rect.bottom()),
                            );
                            if cell.width() < 4.0 {
                                continue;
                            }
                            let on_air = a <= now && b > now;
                            let r = ui
                                .interact(cell, ui.scope_id().with(&pr.id), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let fill = if on_air {
                                theme::hover()
                            } else {
                                theme::raised()
                            };
                            let lit = ui.ctx().animate_bool(r.id, r.hovered());
                            let lit = fill.lerp_to_gamma(Color32::from_gray(58), lit);
                            p.rect_filled(cell, 12.0, lit);
                            let clip = p.with_clip_rect(cell.shrink2(vec2(10.0, 0.0)));
                            let recording =
                                !pr.timer_id.is_empty() || !pr.series_timer_id.is_empty();
                            let title = if recording {
                                format!("● {}", pr.name)
                            } else {
                                pr.name.clone()
                            };
                            line(
                                &clip,
                                cell.min + vec2(12.0, 9.0),
                                &title,
                                semibold(13.0),
                                if recording {
                                    theme::red()
                                } else {
                                    theme::text()
                                },
                                cell.width() - 20.0,
                            );
                            line(
                                &clip,
                                cell.min + vec2(12.0, 28.0),
                                &format!("{} – {}", hm(a), hm(b)),
                                regular(12.0),
                                theme::muted(),
                                cell.width() - 20.0,
                            );
                            w::focus_ring(&p, &r, cell.shrink(3.0), 9.0);
                            r.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format!("{}, {}", pr.name, hm(a)),
                                )
                            });
                            motion::menu(&r).width(360.0).show(|ui| {
                                egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                                    ui.set_width(340.0);
                                    ui.label(RichText::new(&pr.name).font(semibold(16.0)));
                                    if !pr.episode_title.is_empty() {
                                        ui.label(
                                            RichText::new(&pr.episode_title).color(theme::muted()),
                                        );
                                    }
                                    let g = layout(
                                        ui.painter(),
                                        &pr.overview,
                                        regular(13.0),
                                        theme::muted(),
                                        330.0,
                                        6,
                                    );
                                    let (o, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                                    ui.painter().galley(o.min, g, theme::muted());
                                    ui.horizontal_wrapped(|ui| {
                                        if on_air
                                            && pill(ui, icon::PLAY, tr("Watch"), true).clicked()
                                        {
                                            cx.act(Action::Play {
                                                item: ch.clone(),
                                                from_start: false,
                                                shuffle: false,
                                            });
                                            ui.close();
                                        }
                                        if !cx.me.policy.enable_live_tv_management {
                                            return;
                                        }
                                        if recording {
                                            if pill(ui, icon::X, tr("Cancel recording"), false)
                                                .clicked()
                                            {
                                                let series = pr.timer_id.is_empty();
                                                record = Some((
                                                    if series {
                                                        pr.series_timer_id.clone()
                                                    } else {
                                                        pr.timer_id.clone()
                                                    },
                                                    series,
                                                    true,
                                                ));
                                                ui.close();
                                            }
                                            return;
                                        }
                                        if b > now
                                            && pill(ui, icon::RECORD, tr("Record"), false).clicked()
                                        {
                                            record = Some((pr.id.clone(), false, false));
                                            ui.close();
                                        }
                                        if pr.is_series
                                            && pill(ui, icon::STACK, tr("Record series"), false)
                                                .clicked()
                                        {
                                            record = Some((pr.id.clone(), true, false));
                                            ui.close();
                                        }
                                    });
                                });
                            });
                        }
                        if let Some((x, _)) = span(now, from + TimeDelta::hours(HOURS), from, HOURS)
                            .filter(|_| now >= from)
                        {
                            p.vline(
                                rect.left() + SIDE + lane * x,
                                rect.y_range().expand(5.0),
                                egui::Stroke::new(1.5, theme::red()),
                            );
                        }
                    }
                },
            );
        super::touch::page(ui, &scrolled);
        if let Some((id, series, cancel)) = record {
            let c = cx.client.clone();
            self.changing = cx.rt.load(async move {
                if cancel {
                    c.cancel_timer(&id, series)
                        .await
                        .map(|()| tr("Recording cancelled"))
                } else {
                    c.record(&id, series)
                        .await
                        .map(|()| tr("Recording scheduled"))
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_geometry() {
        let t = |s| time(s).unwrap();
        let from = half_hour(t("2026-01-01T20:47:31.5Z"));
        assert_eq!(from, t("2026-01-01T20:30:00Z"));
        // Starts before the window, ends one hour in.
        assert_eq!(
            span(
                t("2026-01-01T19:00:00Z"),
                t("2026-01-01T21:30:00Z"),
                from,
                4
            ),
            Some((0.0, 0.25))
        );
        assert_eq!(
            span(
                t("2026-01-01T19:00:00Z"),
                t("2026-01-01T20:00:00Z"),
                from,
                4
            ),
            None
        );
    }

    #[test]
    fn dates() {
        assert_eq!(date("2010-06-16T00:00:00.0000000Z"), "Jun 16, 2010");
        assert_eq!(date(""), "");
    }
}
