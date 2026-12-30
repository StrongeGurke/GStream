//! What the Playback Recovery Assistant shows when it ran out of things to try.

use crate::i18n::tr;
use eframe::egui::{self, Align2, Color32, RichText, Ui, UiBuilder, vec2};
use egui_phosphor::regular as icon;

use super::symbol;
use super::video::Outcome;
use super::widgets::{self as w, pill};
use crate::cx::{Action, Cx, Route};
use crate::discover::Missing;
use crate::playback::Playback;
use crate::theme::{self, regular};

pub fn show(ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, out: &mut Outcome) {
    let (Some(f), Some(c)) = (pb.failure.clone(), &pb.current) else {
        return;
    };
    let playing = c.stream.source.id.clone();
    let title = crate::discover::title_of(c.detail.ready().unwrap_or(&c.item));
    let versions: Vec<(String, String)> = c
        .versions()
        .iter()
        // A request that failed never got as far as choosing one.
        .filter(|v| v.id != playing && !(playing.is_empty() && c.versions().len() == 1))
        .map(|v| (v.id.clone(), v.name.clone()))
        .collect();
    let screen = ui.max_rect();
    let width = (screen.width() - 48.0).min(540.0);
    let id = ui.scope_id().with("failure");
    let height = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(300.0);
    let rect = Align2::CENTER_CENTER.align_size_within_rect(vec2(width, height), screen);
    let mut panel = ui.new_child(UiBuilder::new().id_salt("failure").max_rect(rect));
    let shown = egui::Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(12, 12, 14, 245))
        .stroke(egui::Stroke::new(1.0, theme::line()))
        .corner_radius(26.0)
        .inner_margin(egui::Margin::same(26))
        .show(&mut panel, |ui| {
            ui.set_width(width - 52.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new(tr("This can't be played right now"))
                    .font(theme::display(21.0))
                    .color(theme::text()),
            );
            w::wrapped(ui, &f.why, regular(14.5), theme::text());
            w::wrapped(ui, &f.advice, regular(13.0), theme::muted());
            if !f.tried.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr("Already tried"))
                        .size(12.5)
                        .color(theme::faint()),
                );
                for t in &f.tried {
                    ui.horizontal(|ui| {
                        symbol::label(
                            ui,
                            icon::CHECK,
                            regular(12.5),
                            theme::green(),
                            regular(12.5),
                        );
                        ui.label(RichText::new(t).size(12.5).color(theme::muted()));
                    });
                }
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), true).clicked() {
                    pb.try_again(cx.client, cx.cfg, None);
                }
                for (id, name) in versions.iter().take(3) {
                    let name = if name.is_empty() {
                        tr("Other version")
                    } else {
                        name
                    };
                    if pill(ui, icon::STACK, name, false).clicked() {
                        pb.try_again(cx.client, cx.cfg, Some(id.clone()));
                    }
                }
                if f.missing
                    && let Some(title) = title.clone()
                    && pill(ui, icon::PAPER_PLANE_TILT, tr("Request it"), false).clicked()
                {
                    out.close = true;
                    cx.act(Action::Go(Route::Find {
                        title,
                        missing: Some(Missing::NoSource),
                    }));
                }
                if pill(ui, icon::STETHOSCOPE, tr("Analyze server"), false).clicked() {
                    out.close = true;
                    cx.act(Action::Go(Route::Analyzer));
                }
                if pill(ui, icon::X, tr("Close"), false).clicked() {
                    out.close = true;
                }
            });
        });
    ui.data_mut(|d| d.insert_temp(id, shown.response.rect.height()));
}
