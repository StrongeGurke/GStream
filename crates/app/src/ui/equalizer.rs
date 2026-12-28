//! The equalizer: ten bands on the curve they add up to, preamp and presets.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, EventFilter, Key, Pos2, Rect, Sense, Shape, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_player::Equalizer;
use gstream_player::equalizer::{BANDS, RANGE};
use serde::{Deserialize, Serialize};

use super::motion;
use super::widgets::{self as w, input, pill, round, toggle};
use crate::cx::{Action, Cx};
use crate::i18n::{mark, tr, tr_with};
use crate::theme::{self, regular, semibold};

/// Saved by the user.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    pub preamp: f32,
    pub bands: [f32; 10],
}

const FLAT: &str = mark("Flat");
#[rustfmt::skip]
const PRESETS: [(&str, [f32; 10]); 14] = [
    (FLAT, [0.0; 10]),
    (mark("More bass"), [6.0, 5.5, 4.5, 2.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    (mark("Less bass"), [-7.0, -6.0, -4.5, -2.5, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    (mark("More treble"), [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 2.0, 4.0, 5.0, 5.5]),
    (mark("Clear voices"), [-4.0, -3.0, -1.5, 0.0, 1.5, 3.0, 4.0, 3.0, 0.5, -1.0]),
    (mark("Quiet listening"), [5.0, 4.0, 2.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.5, 4.0]),
    (mark("Small speakers"), [-9.0, -5.0, 2.0, 3.5, 2.0, 0.0, 0.5, 1.5, 2.0, 1.0]),
    (mark("Rock"), [4.0, 3.5, 2.0, 0.0, -1.5, -0.5, 1.5, 3.0, 3.5, 3.0]),
    (mark("Pop"), [-1.0, 0.0, 1.5, 2.5, 3.0, 2.0, 0.5, -0.5, -0.5, -1.0]),
    (mark("Electronic"), [5.0, 4.5, 2.0, 0.0, -1.5, 0.5, 0.5, 1.5, 3.5, 4.5]),
    (mark("Hip-hop"), [5.5, 5.0, 2.5, 1.5, -1.0, -0.5, 1.0, 0.0, 1.5, 2.5]),
    (mark("Jazz"), [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0]),
    (mark("Classical"), [3.0, 2.5, 1.5, 1.0, -0.5, -0.5, 0.0, 1.5, 2.5, 3.0]),
    (mark("Acoustic"), [3.0, 2.5, 1.5, 0.5, 1.0, 1.0, 2.0, 2.5, 2.0, 1.5]),
];

/// What the current values are called.
pub fn name(e: &Equalizer, own: &[Preset]) -> String {
    if let Some(p) = own
        .iter()
        .find(|p| p.bands == e.bands && p.preamp == e.preamp)
    {
        return p.name.clone();
    }
    let known = PRESETS
        .iter()
        .find(|(_, bands)| *bands == e.bands && e.preamp == 0.0);
    tr(known.map_or(mark("Custom"), |(name, _)| name)).to_owned()
}

/// One line for settings and menus.
pub fn summary(e: &Equalizer, own: &[Preset]) -> String {
    if e.on {
        name(e, own)
    } else {
        tr("Off").to_owned()
    }
}

#[derive(Default)]
pub struct Panel {
    /// Name of the preset being saved.
    naming: Option<String>,
}

impl Panel {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut e = cx.cfg.player.equalizer;
        let before = e;
        let untouched = cx.cfg.player.passthrough;
        if untouched {
            let text = tr(
                "Bitstream passthrough is on, so the receiver gets the sound untouched and the equalizer has no effect.",
            );
            w::wrapped(ui, text, regular(13.0), theme::muted());
        }
        ui.horizontal(|ui| {
            toggle(ui, &mut e.on, tr("Equalizer"));
            ui.add_space(6.0);
            self.presets(ui, cx, &mut e);
            if round(ui, icon::FLOPPY_DISK, tr("Save as preset"), 34.0, false).clicked() {
                self.naming = match self.naming {
                    None => Some(String::new()),
                    Some(_) => None,
                };
            }
            let changed = e.bands != [0.0; 10] || e.preamp != 0.0;
            ui.add_enabled_ui(changed, |ui| {
                let tip = tr("Set everything to 0 dB");
                if round(ui, icon::ARROW_COUNTER_CLOCKWISE, tip, 34.0, false).clicked() {
                    e.bands = [0.0; 10];
                    e.preamp = 0.0;
                }
            });
        });
        self.save(ui, cx, &e);
        ui.add_space(8.0);
        // Touching a band means wanting to hear it.
        if bands(ui, &mut e) {
            e.on = true;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            toggle(ui, &mut e.headroom, tr("Prevent distortion"));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                w::wrapped(ui, tr("Prevent distortion"), regular(14.0), theme::text());
                let lower = e.volume() - e.preamp;
                let text = if e.headroom && lower < -0.05 {
                    let db = format!("{:.1}", -lower);
                    tr_with(
                        "Everything is {db} dB quieter to make room for the boost.",
                        &[("db", &db)],
                    )
                } else {
                    tr("Lowers the overall volume as much as you raise a band.").to_owned()
                };
                w::wrapped(ui, &text, regular(12.0), theme::muted());
            });
        });
        if e != before {
            cx.cfg.player.equalizer = e.sane();
            cx.act(Action::ApplyPlayer);
        }
    }

    fn presets(&mut self, ui: &mut Ui, cx: &mut Cx, e: &mut Equalizer) {
        let own = &mut cx.cfg.presets;
        let current = name(e, own);
        let button = w::chip_with(ui, "", &current, icon::CARET_DOWN, false);
        let mut remove = None;
        motion::menu(&button).width(230.0).show(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            egui::ScrollArea::vertical()
                .max_height(330.0)
                .show(ui, |ui| {
                    for (i, p) in own.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.set_max_width(218.0);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui(vec2(184.0, 34.0), |ui| {
                                if w::choice(ui, icon::USER, &p.name, p.name == current) {
                                    (e.bands, e.preamp, e.on) = (p.bands, p.preamp, true);
                                }
                            });
                            let tip = tr("Delete this preset");
                            if round(ui, icon::TRASH, tip, 30.0, false).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if !own.is_empty() {
                        ui.separator();
                    }
                    for (name, bands) in PRESETS {
                        if w::choice(ui, "", tr(name), tr(name) == current) {
                            (e.bands, e.preamp, e.on) = (bands, 0.0, true);
                        }
                    }
                });
        });
        if let Some(i) = remove {
            own.remove(i);
        }
    }

    fn save(&mut self, ui: &mut Ui, cx: &mut Cx, e: &Equalizer) {
        let Some(name) = &mut self.naming else { return };
        let mut done = false;
        ui.horizontal(|ui| {
            let hint = tr("Name of the preset");
            let field = input(ui, "preset-name", name, hint, false, 260.0);
            if name.is_empty() && !field.lost_focus() {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let label = name.trim();
            if (pill(ui, icon::CHECK, tr("Save"), true).clicked() || enter) && !label.is_empty() {
                // The same name replaces the old one.
                cx.cfg.presets.retain(|p| p.name != label);
                cx.cfg.presets.push(Preset {
                    name: label.chars().take(40).collect(),
                    preamp: e.preamp,
                    bands: e.bands,
                });
                done = true;
            }
        });
        if done {
            self.naming = None;
        }
    }
}

/// Sliders with the resulting curve behind them. Returns whether one was moved.
fn bands(ui: &mut Ui, e: &mut Equalizer) -> bool {
    const HEIGHT: f32 = 190.0;
    const NUMBERS: f32 = 24.0;
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), HEIGHT + 2.0 * NUMBERS),
        Sense::hover(),
    );
    let step = area.width() / 11.6;
    let slot = |n: usize| {
        // The preamp stands apart.
        let x = area.left() + step * (n as f32 + if n == 0 { 0.5 } else { 1.1 });
        Rect::from_center_size(pos2(x, area.center().y), vec2(step - 4.0, HEIGHT))
    };
    let graph = Rect::from_min_max(slot(1).left_top(), slot(10).right_bottom());
    let y = |db: f32| {
        let k = (db / RANGE).clamp(-1.0, 1.0);
        graph.center().y - k * (HEIGHT / 2.0 - 12.0)
    };
    let p = ui.painter().clone();
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let color = Color32::from_white_alpha(if db == 0.0 { 40 } else { 14 });
        p.hline(graph.x_range(), y(db), Stroke::new(1.0, color));
    }
    let under = p.add(Shape::Noop);
    let mut seen = *e;
    let mut moved = false;
    for n in 0..=10 {
        let rect = slot(n);
        let (title, label) = match n {
            0 => (tr("Preamp").to_owned(), tr("Preamp").to_owned()),
            _ if BANDS[n - 1] < 1000.0 => {
                let hz = format!("{:.0}", BANDS[n - 1]);
                (format!("{hz} Hz"), hz)
            }
            _ => {
                let khz = format!("{:.0}", BANDS[n - 1] / 1000.0);
                (format!("{khz} kHz"), format!("{khz}k"))
            }
        };
        let value = if n == 0 {
            &mut e.preamp
        } else {
            &mut e.bands[n - 1]
        };
        let old = *value;
        let id = ui.scope_id().with(("band", n));
        let r = ui.interact(rect.expand2(vec2(2.0, 6.0)), id, Sense::click_and_drag());
        // The arrow keys then continue where the mouse left off.
        if r.clicked() || r.drag_started() {
            r.request_focus();
            // Keys are only kept from moving the focus once a frame saw it.
            ui.ctx().request_repaint();
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                let filter = EventFilter {
                    vertical_arrows: true,
                    ..Default::default()
                };
                m.set_focus_lock_filter(id, filter);
            });
            ui.input(|i| {
                let turn =
                    i.num_presses(Key::ArrowUp) as f32 - i.num_presses(Key::ArrowDown) as f32;
                *value += turn * 0.5;
                if i.key_pressed(Key::Num0) || i.key_pressed(Key::Delete) {
                    *value = 0.0;
                }
            });
        }
        if r.double_clicked() {
            *value = 0.0;
        } else if (r.dragged() || r.clicked())
            && let Some(at) = r.interact_pointer_pos()
        {
            let db = (graph.center().y - at.y) / (HEIGHT / 2.0 - 12.0) * RANGE;
            *value = (db * 2.0).round() / 2.0;
        } else if r.hovered() {
            let wheel = ui.input(|i| {
                i.events.iter().fold(0.0, |sum, e| match e {
                    egui::Event::MouseWheel { delta, .. } => sum + delta.y.signum(),
                    _ => sum,
                })
            });
            *value += wheel * 0.5;
        }
        *value = value.clamp(-RANGE, RANGE);
        moved |= *value != old;
        // A preset lets the knobs travel, the hand has them at once.
        let time = if r.dragged() { 0.0 } else { motion::secs(0.22) };
        let shown = ui
            .ctx()
            .animate_value_with_time(id.with("at"), *value, time);
        if n > 0 {
            seen.bands[n - 1] = shown;
        }
        let lit = ui
            .ctx()
            .animate_bool(id, r.hovered() || r.dragged() || r.has_focus());
        let at = pos2(rect.center().x, y(shown));
        let track = Rect::from_center_size(rect.center(), vec2(3.0, HEIGHT - 24.0));
        p.rect_filled(track, 1.5, Color32::from_white_alpha(26));
        let on = if e.on {
            theme::accent()
        } else {
            theme::faint()
        };
        let fill = Rect::from_two_pos(pos2(track.left(), y(0.0)), pos2(track.right(), at.y));
        p.rect_filled(fill, 1.5, on);
        p.circle_filled(at, 7.0 + 2.0 * lit, on);
        w::focus_ring(&p, &r, Rect::from_center_size(at, vec2(14.0, 14.0)), 7.0);
        let value = if n == 0 { e.preamp } else { e.bands[n - 1] };
        let (top, bottom) = (area.top() + NUMBERS / 2.0, area.bottom() - NUMBERS / 2.0);
        let number = if value == 0.0 {
            "0".to_owned()
        } else {
            format!("{value:+.1}").replace(".0", "")
        };
        let strong = theme::muted().lerp_to_gamma(theme::text(), lit);
        let center = Align2::CENTER_CENTER;
        p.text(pos2(at.x, top), center, number, semibold(12.5), strong);
        p.text(pos2(at.x, bottom), center, label, regular(12.0), strong);
        r.widget_info(|| WidgetInfo::slider(true, f64::from(value), &title));
        r.on_hover_cursor(CursorIcon::ResizeVertical);
    }
    let points: Vec<Pos2> = (0..=140)
        .map(|n| {
            let t = n as f32 / 140.0;
            // Columns are an octave apart, like the bands.
            let octave = t * graph.width() / step - (slot(1).width() / 2.0) / step;
            let hz = (31.25 * 2_f32.powf(octave)).min(22_000.0);
            pos2(graph.left() + graph.width() * t, y(seen.response(hz)))
        })
        .collect();
    let tint = if e.on { 26 } else { 8 };
    let mut mesh = egui::Mesh::default();
    for q in &points {
        mesh.colored_vertex(*q, Color32::from_white_alpha(tint));
        mesh.colored_vertex(pos2(q.x, y(0.0)), Color32::from_white_alpha(tint));
    }
    for i in 0..points.len() as u32 - 1 {
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
        mesh.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
    }
    let line = if e.on { theme::muted() } else { theme::line() };
    p.set(
        under,
        Shape::Vec(vec![
            Shape::mesh(mesh),
            Shape::line(points, Stroke::new(2.0, line)),
        ]),
    );
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_recognized() {
        let mut e = Equalizer {
            bands: PRESETS[1].1,
            ..Default::default()
        };
        assert_eq!(name(&e, &[]), "More bass");
        assert_eq!(summary(&e, &[]), "Off");
        e.preamp = -2.0;
        assert_eq!(name(&e, &[]), "Custom");
        let own = Preset {
            name: "Mine".into(),
            preamp: -2.0,
            bands: e.bands,
        };
        assert_eq!(name(&e, &[own]), "Mine");
        for (name, bands) in PRESETS {
            assert!(bands.iter().all(|b| b.abs() <= RANGE), "{name}");
        }
    }
}
