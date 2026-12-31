//! "Detect & Optimize": shows what the PC can do and which profile is in use.

use crate::i18n::{tr, tr_with};
use eframe::egui::{self, RichText, Ui, vec2};
use egui_phosphor::regular as icon;
use gstream_api::Error;

use super::symbol;
use super::widgets::{self as w, busy_pill};
use crate::config::Config;
use crate::hardware::{Hardware, Plan, Profile, detect};
use crate::task::{Load, Rt};
use crate::theme::{self, regular, semibold};

#[derive(Default)]
pub struct Optimizer {
    check: Load<Hardware>,
    found: Option<(Hardware, Plan)>,
}

impl Optimizer {
    pub fn start(&mut self, rt: &Rt) {
        if !self.check.is_pending() {
            self.check = rt.load(async {
                tokio::task::spawn_blocking(detect)
                    .await
                    .map_err(|_| Error::Playback(tr("The hardware check failed.").into()))
            });
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rt: &Rt, cfg: &mut Config) {
        match self.check.take() {
            Some(Ok(hw)) => {
                let plan = hw.plan();
                plan.apply(cfg);
                self.found = Some((hw, plan));
            }
            Some(Err(_)) => self.found = None,
            None => {}
        }
        egui::Frame::NONE
            .fill(theme::surface())
            .stroke(egui::Stroke::new(1.0, theme::line()))
            .corner_radius(22.0)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let busy = self.check.is_pending();
                let label = if busy { tr("Checking…") } else { tr("Detect & Optimize") };
                let about = |ui: &mut Ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        w::wrapped(ui, tr("Performance profile"), semibold(16.0), theme::text());
                        let text = tr("Checks your graphics card, decoders and screen, then picks the settings that fit.");
                        w::wrapped(ui, text, regular(12.5), theme::muted());
                    });
                };
                // Side by side where there is room, the button below on a phone.
                if ui.available_width() < 440.0 {
                    about(ui);
                    if busy_pill(ui, icon::MAGIC_WAND, label, true, busy).clicked() {
                        self.start(rt);
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.set_min_height(42.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if busy_pill(ui, icon::MAGIC_WAND, label, true, busy).clicked() {
                                self.start(rt);
                            }
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), about);
                        });
                    });
                }
                ui.add_space(6.0);
                profiles(ui, cfg);
                if let Some((hw, plan)) = &self.found {
                    ui.add_space(6.0);
                    report(ui, hw, plan);
                }
            });
    }
}

/// Three cards, one of them selected.
fn profiles(ui: &mut Ui, cfg: &mut Config) {
    let current = Profile::current(cfg);
    let gap = 10.0;
    let wide = ui.available_width() > 560.0;
    let columns = if wide { 3 } else { 1 };
    let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
    let height = if wide { 88.0 } else { 78.0 };
    let mut add = |ui: &mut Ui, p: Profile| {
        let on = current == Some(p);
        let (rect, r) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
        let hover = ui.ctx().animate_bool(r.id, r.hovered());
        let t = ui.ctx().animate_bool(r.id.with("on"), on);
        let painter = ui.painter();
        painter.rect(
            rect,
            16.0,
            theme::raised().lerp_to_gamma(theme::hover(), hover),
            egui::Stroke::new(1.5, theme::alpha(theme::accent(), t)),
            egui::StrokeKind::Inside,
        );
        let at = rect.min + vec2(16.0, 13.0);
        let title = w::layout(
            painter,
            p.name(),
            semibold(14.0),
            theme::text(),
            width - 54.0,
            1,
        );
        let hint = w::layout(
            painter,
            p.hint(),
            regular(12.0),
            theme::muted(),
            width - 32.0,
            3,
        );
        let below = at + vec2(0.0, title.size().y + 5.0);
        painter.galley(at, title, theme::text());
        painter.galley(below, hint, theme::muted());
        let at = rect.right_top() + vec2(-22.0, 22.0);
        super::motion::check(painter, r.id, at, 8.0, on, theme::accent());
        w::focus_ring(painter, &r, rect, 16.0);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, p.name()));
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            p.apply(cfg);
        }
    };
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    if wide {
        ui.horizontal(|ui| Profile::ALL.into_iter().for_each(|p| add(ui, p)));
    } else {
        Profile::ALL.into_iter().for_each(|p| add(ui, p));
    }
    if current.is_none() {
        ui.label(
            RichText::new(tr("Custom: the options below differ from all profiles."))
                .size(12.5)
                .color(theme::faint()),
        );
    }
}

fn report(ui: &mut Ui, hw: &Hardware, plan: &Plan) {
    let mut facts: Vec<(&str, String)> = vec![(
        tr("Processor"),
        tr_with(
            "{cpu} · {threads} threads · {memory_gb} GB memory",
            &[
                ("cpu", &hw.cpu),
                ("threads", &hw.threads),
                ("memory_gb", &format_args!("{:.0}", hw.memory_gb)),
            ],
        ),
    )];
    for g in &hw.gpus {
        let memory = if g.video_memory_gb >= 0.9 {
            format!(" · {:.0} GB", g.video_memory_gb)
        } else {
            String::new()
        };
        facts.push((
            tr("Graphics"),
            tr_with(
                "{name}{memory} · driver {driver}",
                &[
                    ("name", &g.name),
                    ("memory", &memory),
                    ("driver", &g.driver),
                ],
            ),
        ));
        let codecs: Vec<String> = g
            .codecs
            .iter()
            .map(|c| format!("{}{}", c.name, if c.uhd { "" } else { " (HD)" }))
            .collect();
        let codecs = if codecs.is_empty() {
            tr("None").into()
        } else {
            codecs.join(", ")
        };
        facts.push((tr("Decodes"), codecs));
    }
    for s in &hw.screens {
        let hdr = if s.hdr { tr("HDR on") } else { tr("HDR off") };
        facts.push((
            tr("Screen"),
            format!(
                "{} × {} · {} Hz · {}-bit · {hdr}",
                s.width, s.height, s.hz, s.bits
            ),
        ));
    }
    if !cfg!(target_os = "android") {
        facts.push((
            tr("Renderer"),
            tr("Direct3D 12 interface, Direct3D 11 video").into(),
        ));
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    for (name, value) in facts {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(90.0, 16.0), |ui| {
                ui.set_min_width(90.0);
                ui.label(RichText::new(name).size(12.5).color(theme::faint()));
            });
            w::wrapped(ui, &value, regular(12.5), theme::text());
        });
    }
    ui.add_space(4.0);
    for r in &plan.reasons {
        ui.horizontal_top(|ui| {
            symbol::label(
                ui,
                icon::CHECK,
                regular(13.0),
                theme::green(),
                regular(12.5),
            );
            w::wrapped(ui, r, regular(12.5), theme::muted());
        });
    }
}
