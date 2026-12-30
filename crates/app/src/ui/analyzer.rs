//! Settings → Server: runs the server check and shows what it found.

use crate::i18n::{tr, tr_with};
use eframe::egui::{self, RichText, Ui, vec2};
use egui_phosphor::regular as icon;

use super::settings::{row, switch};
use super::symbol;
use super::widgets::{self as w, busy_pill};
use crate::analyzer::{Facts, Finding, Level, Tuning, collect};
use crate::cx::{Action, Cx};
use crate::task::Load;
use crate::theme::{self, regular, semibold};

#[derive(Default)]
pub struct Analyzer {
    start: bool,
    check: Load<Facts>,
    found: Option<(Facts, Vec<Finding>, Tuning)>,
    error: Option<String>,
}

impl Analyzer {
    pub fn starting() -> Self {
        Self {
            start: true,
            ..Self::default()
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if std::mem::take(&mut self.start) && !self.check.is_pending() {
            self.error = None;
            self.check = cx.rt.load(collect(cx.client.clone()));
        }
        match self.check.take() {
            Some(Ok(facts)) => {
                let tuning = facts.tuning(cx.cfg.max_bitrate);
                tuning.apply(cx.cfg);
                cx.act(Action::Me(Box::new(facts.user.clone())));
                self.found = Some((facts.clone(), facts.findings(), tuning));
            }
            Some(Err(e)) => self.error = Some(crate::i18n::error(&e)),
            None => {}
        }
        self.head(ui, cx);
        if let Some((facts, findings, tuning)) = &self.found {
            for f in findings {
                finding(ui, f);
            }
            list(ui, tr("Optimized for this server"), |ui| {
                for c in &tuning.changes {
                    mark(ui, icon::CHECK, theme::green(), c);
                }
                w::wrapped(
                    ui,
                    tr(
                        "Saved in GStream for this server and account. Nothing on the server was changed.",
                    ),
                    regular(12.5),
                    theme::faint(),
                );
            });
            list(ui, tr("Your permissions"), |ui| {
                table(ui, &facts.permissions())
            });
            list(ui, tr("Server settings"), |ui| {
                let mut rows = vec![("Jellyfin", facts.version.clone())];
                rows.extend(facts.global());
                table(ui, &rows);
            });
            list(ui, tr("Libraries"), |ui| {
                let rows: Vec<(&str, String)> = facts
                    .libraries
                    .iter()
                    .map(|(name, kind)| (name.as_str(), kind_name(kind).to_owned()))
                    .collect();
                table(ui, &rows);
                let text = tr_with(
                    "{titles} playable titles in total.",
                    &[("titles", &facts.titles)],
                );
                w::wrapped(ui, &text, regular(12.5), theme::faint());
            });
        }
        conversion(ui, cx);
    }

    fn head(&mut self, ui: &mut Ui, cx: &Cx) {
        card(ui, |ui| {
            let busy = self.check.is_pending();
            let account = cx.cfg.account();
            let checked = account.and_then(|a| a.checked.clone());
            let title = account.map_or(tr("Server"), |a| a.server_name.as_str());
            let text = match (&self.error, checked, busy) {
                (_, _, true) => {
                    tr("Reading permissions, looking at your library and trying a few files…").into()
                }
                (Some(e), ..) => e.clone(),
                (None, Some(day), _) => tr_with("Last checked on {day}.", &[("day", &day_text(&day))]),
                (None, None, _) => tr("Finds out what this server lets you do and tunes GStream for it. Works with every account.").into(),
            };
            ui.horizontal(|ui| {
                ui.set_min_height(42.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if busy {
                        tr("Analyzing…")
                    } else {
                        tr("Analyze & Optimize")
                    };
                    if busy_pill(ui, icon::STETHOSCOPE, label, true, busy).clicked() && !busy {
                        self.start = true;
                        ui.ctx().request_repaint();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            w::wrapped(ui, title, semibold(16.0), theme::text());
                            w::wrapped(ui, &text, regular(12.5), theme::muted());
                        });
                    });
                });
            });
        });
    }
}

/// What the user wants the server to do, within the permissions.
fn conversion(ui: &mut Ui, cx: &mut Cx) {
    let p = &cx.me.policy;
    let (may_remux, may_convert) = (
        p.enable_playback_remuxing,
        p.enable_video_playback_transcoding,
    );
    let Some(mut wish) = cx.cfg.account().map(|a| a.conversion) else {
        return;
    };
    let before = wish;
    let denied = |ui: &mut Ui, title: &str| {
        row(
            ui,
            title,
            tr("Turned off by the server for your account."),
            |ui| {
                ui.label(
                    RichText::new(tr("Not allowed"))
                        .size(13.0)
                        .color(theme::faint()),
                );
            },
        );
    };
    if may_remux {
        switch(
            ui,
            tr("Repackage files if needed"),
            tr(
                "Costs the server little. Used only for files that can't be read directly, like disc folders.",
            ),
            &mut wish.remux,
        );
    } else {
        denied(ui, tr("Repackage files if needed"));
    }
    if may_convert {
        switch(
            ui,
            tr("Convert video as a last resort"),
            tr(
                "Heavy work for the server. Off means GStream never asks for it, except when you pick a lower quality.",
            ),
            &mut wish.transcode,
        );
    } else {
        denied(ui, tr("Convert video as a last resort"));
    }
    if wish != before
        && let Some(a) = cx.cfg.account_mut()
    {
        a.conversion = wish;
    }
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(theme::surface())
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn list(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 7.0;
        w::wrapped(ui, title, semibold(14.5), theme::text());
        add(ui);
    });
}

fn mark(ui: &mut Ui, glyph: &str, color: egui::Color32, text: &str) {
    ui.horizontal_top(|ui| {
        symbol::label(ui, glyph, regular(13.0), color, regular(12.5));
        w::wrapped(ui, text, regular(12.5), theme::muted());
    });
}

fn table(ui: &mut Ui, rows: &[(&str, String)]) {
    for (name, value) in rows {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(160.0, 16.0), |ui| {
                ui.set_min_width(160.0);
                ui.label(RichText::new(*name).size(12.5).color(theme::faint()));
            });
            w::wrapped(ui, value, regular(12.5), theme::text());
        });
    }
}

fn finding(ui: &mut Ui, f: &Finding) {
    let (glyph, color) = match f.level {
        Level::Good => (icon::CHECK_CIRCLE, theme::green()),
        Level::Note => (icon::INFO, theme::amber()),
        Level::Problem => (icon::WARNING_CIRCLE, theme::red()),
    };
    card(ui, |ui| {
        ui.horizontal_top(|ui| {
            symbol::label(ui, glyph, regular(20.0), color, semibold(14.5));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                w::wrapped(ui, &f.title, semibold(14.5), theme::text());
                w::wrapped(ui, &f.detail, regular(12.5), theme::muted());
            });
        });
    });
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "movies" => tr("Movies"),
        "tvshows" => tr("Shows"),
        "music" => tr("Music"),
        "musicvideos" => tr("Music videos"),
        "books" => tr("Books"),
        "homevideos" | "photos" => tr("Photos and home videos"),
        "boxsets" => tr("Collections"),
        "playlists" => tr("Playlists"),
        "livetv" => tr("Live TV"),
        "trailers" => tr("Trailers"),
        _ => tr("Mixed"),
    }
}

/// The stored day in the way of the chosen language.
fn day_text(day: &str) -> String {
    let parsed = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok();
    let noon = parsed.and_then(|d| d.and_hms_opt(12, 0, 0));
    noon.map_or(day.to_owned(), |t| {
        crate::i18n::date(&t.and_utc(), crate::i18n::Date::Day)
    })
}
