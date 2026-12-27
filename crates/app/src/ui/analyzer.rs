//! Settings → Server: runs the server check and shows what it found.

use eframe::egui::{self, RichText, Ui, vec2};
use egui_phosphor::regular as icon;

use super::settings::{row, switch};
use super::widgets::{self as w, pill};
use crate::analyzer::{Facts, Finding, Level, Tuning, collect};
use crate::cx::{Action, Cx};
use crate::task::Load;
use crate::theme::{self, AMBER, FAINT, GREEN, MUTED, RED, TEXT, regular, semibold};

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
            Some(Err(e)) => self.error = Some(e.to_string()),
            None => {}
        }
        self.head(ui, cx);
        if let Some((facts, findings, tuning)) = &self.found {
            for f in findings {
                finding(ui, f);
            }
            list(ui, "Optimized for this server", |ui| {
                for c in &tuning.changes {
                    mark(ui, icon::CHECK, GREEN, c);
                }
                w::wrapped(
                    ui,
                    "Saved in GStream for this server and account. Nothing on the server was changed.",
                    regular(12.5),
                    FAINT,
                );
            });
            list(ui, "Your permissions", |ui| table(ui, &facts.permissions()));
            list(ui, "Server settings", |ui| {
                let mut rows = vec![("Jellyfin", facts.version.clone())];
                rows.extend(facts.global());
                table(ui, &rows);
            });
            list(ui, "Libraries", |ui| {
                let rows: Vec<(&str, String)> = facts
                    .libraries
                    .iter()
                    .map(|(name, kind)| (name.as_str(), kind_name(kind).to_owned()))
                    .collect();
                table(ui, &rows);
                let text = format!("{} playable titles in total.", facts.titles);
                w::wrapped(ui, &text, regular(12.5), FAINT);
            });
        }
        conversion(ui, cx);
    }

    fn head(&mut self, ui: &mut Ui, cx: &Cx) {
        card(ui, |ui| {
            let busy = self.check.is_pending();
            let account = cx.cfg.account();
            let checked = account.and_then(|a| a.checked.clone());
            let title = account.map_or("Server", |a| a.server_name.as_str());
            let text = match (&self.error, checked, busy) {
                (_, _, true) => {
                    "Reading permissions, looking at your library and trying a few files…".into()
                }
                (Some(e), ..) => e.clone(),
                (None, Some(day), _) => format!("Last checked on {day}."),
                (None, None, _) => "Finds out what this server lets you do and tunes GStream for it. Works with every account.".into(),
            };
            ui.horizontal(|ui| {
                ui.set_min_height(42.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if busy {
                        "Analyzing…"
                    } else {
                        "Analyze & Optimize"
                    };
                    if pill(ui, icon::STETHOSCOPE, label, true).clicked() && !busy {
                        self.start = true;
                        ui.ctx().request_repaint();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            w::wrapped(ui, title, semibold(16.0), TEXT);
                            w::wrapped(ui, &text, regular(12.5), MUTED);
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
            "Turned off by the server for your account.",
            |ui| {
                ui.label(RichText::new("Not allowed").size(13.0).color(FAINT));
            },
        );
    };
    if may_remux {
        switch(
            ui,
            "Repackage files if needed",
            "Costs the server little. Used only for files that can't be read directly, like disc folders.",
            &mut wish.remux,
        );
    } else {
        denied(ui, "Repackage files if needed");
    }
    if may_convert {
        switch(
            ui,
            "Convert video as a last resort",
            "Heavy work for the server. Off means GStream never asks for it, except when you pick a lower quality.",
            &mut wish.transcode,
        );
    } else {
        denied(ui, "Convert video as a last resort");
    }
    if wish != before
        && let Some(a) = cx.cfg.account_mut()
    {
        a.conversion = wish;
    }
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(theme::SURFACE)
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
        w::wrapped(ui, title, semibold(14.5), TEXT);
        add(ui);
    });
}

fn mark(ui: &mut Ui, glyph: &str, color: egui::Color32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(glyph).size(13.0).color(color));
        w::wrapped(ui, text, regular(12.5), MUTED);
    });
}

fn table(ui: &mut Ui, rows: &[(&str, String)]) {
    for (name, value) in rows {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(160.0, 16.0), |ui| {
                ui.set_min_width(160.0);
                ui.label(RichText::new(*name).size(12.5).color(FAINT));
            });
            w::wrapped(ui, value, regular(12.5), TEXT);
        });
    }
}

fn finding(ui: &mut Ui, f: &Finding) {
    let (glyph, color) = match f.level {
        Level::Good => (icon::CHECK_CIRCLE, GREEN),
        Level::Note => (icon::INFO, AMBER),
        Level::Problem => (icon::WARNING_CIRCLE, RED),
    };
    card(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(glyph).font(regular(20.0)).color(color));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                w::wrapped(ui, &f.title, semibold(14.5), TEXT);
                w::wrapped(ui, &f.detail, regular(12.5), MUTED);
            });
        });
    });
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "movies" => "Movies",
        "tvshows" => "Shows",
        "music" => "Music",
        "musicvideos" => "Music videos",
        "books" => "Books",
        "homevideos" | "photos" => "Photos and home videos",
        "boxsets" => "Collections",
        "playlists" => "Playlists",
        "livetv" => "Live TV",
        "trailers" => "Trailers",
        _ => "Mixed",
    }
}
