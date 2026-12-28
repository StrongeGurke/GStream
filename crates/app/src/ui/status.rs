//! How something outside of GStream is doing: a ring with a symbol, and a card around it.

use eframe::egui::{self, Color32, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use super::widgets::{self as w, toggle};
use super::{motion, symbol};
use crate::theme::{self, display, regular};

pub struct Sign {
    pub color: Color32,
    pub glyph: &'static str,
    /// Part of the ring that is drawn strong.
    pub progress: f32,
    /// Turns instead.
    pub busy: bool,
}

/// Fades to a new color. Only paints again while it moves.
fn fade(p: &Painter, id: Id, goal: Color32) -> Color32 {
    let t = motion::secs(0.35);
    let part = |i: usize, v: u8| {
        let id = id.with(("color", i));
        p.ctx().animate_value_with_time(id, f32::from(v), t) as u8
    };
    let [r, g, b, _] = goal.to_array();
    Color32::from_rgb(part(0, r), part(1, g), part(2, b))
}

/// Progress as a ring around the symbol.
pub fn ring(p: &Painter, id: Id, center: Pos2, radius: f32, s: &Sign) {
    let color = fade(p, id, s.color);
    let width = (radius * 0.09).max(1.6);
    p.circle_filled(center, radius, theme::alpha(color, 0.09));
    p.circle_stroke(
        center,
        radius,
        Stroke::new(width, theme::alpha(color, 0.18)),
    );
    let k = p
        .ctx()
        .animate_value_with_time(id.with("arc"), s.progress, motion::secs(0.6));
    if s.busy && !motion::still() {
        w::spin(p, center, radius, color);
    } else if k > 0.005 {
        let steps = (k * 64.0).ceil() as usize;
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = std::f32::consts::TAU * k * i as f32 / steps as f32;
                center + radius * vec2(a.sin(), -a.cos())
            })
            .collect();
        p.add(Shape::line(points, Stroke::new(width, color)));
    }
    symbol::paint(p, center, s.glyph, regular(radius * 0.95), color);
}

/// State and explanation, with buttons below.
pub fn headline(
    ui: &mut Ui,
    id: &str,
    sign: &Sign,
    title: &str,
    detail: &str,
    buttons: impl FnOnce(&mut Ui),
) {
    egui::Frame::NONE
        .fill(theme::surface())
        .corner_radius(22.0)
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            let width = ui.available_width();
            let room = width - 74.0;
            let p = ui.painter().clone();
            let head = w::layout(&p, title, display(18.0), theme::text(), room, 2);
            let text = w::layout(&p, detail, regular(13.0), theme::muted(), room, 6);
            let block = head.size().y + 4.0 + text.size().y;
            let (rect, r) = ui.allocate_exact_size(vec2(width, block.max(58.0)), Sense::hover());
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{title}. {detail}"))
            });
            let at = pos2(rect.left() + 28.0, rect.center().y);
            ring(&p, Id::unique(id), at, 26.0, sign);
            let at = pos2(rect.left() + 74.0, rect.center().y - block / 2.0);
            let below = at + vec2(0.0, head.size().y + 4.0);
            p.galley(at, head, theme::text());
            p.galley(below, text, theme::muted());
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(74.0);
                buttons(ui);
            });
        });
}

/// State, explanation and the switch.
pub fn card(
    ui: &mut Ui,
    id: &str,
    sign: &Sign,
    title: &str,
    detail: &str,
    on: &mut bool,
    label: &str,
) {
    egui::Frame::NONE
        .fill(theme::surface())
        .corner_radius(22.0)
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            // The panel and the settings can be there at the same time.
            let id = ui.scope_id().with(id);
            let width = ui.available_width();
            let room = width - 74.0 - 66.0;
            let p = ui.painter().clone();
            let head = w::layout(&p, title, display(18.0), theme::text(), room, 2);
            let text = w::layout(&p, detail, regular(13.0), theme::muted(), room, 6);
            let block = head.size().y + 4.0 + text.size().y;
            let (rect, _) = ui.allocate_exact_size(vec2(width, block.max(58.0)), Sense::hover());
            ring(
                &p,
                id,
                pos2(rect.left() + 28.0, rect.center().y),
                26.0,
                sign,
            );
            let at = pos2(rect.left() + 74.0, rect.center().y - block / 2.0);
            let below = at + vec2(0.0, head.size().y + 4.0);
            p.galley(at, head, theme::text());
            p.galley(below, text, theme::muted());
            let spoken = format!("{title}. {detail}");
            ui.interact(rect.with_max_x(rect.right() - 60.0), id, Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &spoken));
            let right = Rect::from_min_max(pos2(rect.right() - 60.0, rect.top()), rect.max);
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(layout));
            toggle(&mut side, on, label);
        });
}
