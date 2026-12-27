//! Colors, fonts and motion. AMOLED: the background is true black, everything else is light.

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    Visuals,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::BLACK;
pub const SURFACE: Color32 = Color32::from_rgb(12, 12, 14);
pub const RAISED: Color32 = Color32::from_rgb(24, 24, 27);
pub const HOVER: Color32 = Color32::from_rgb(38, 38, 43);
pub const LINE: Color32 = Color32::from_rgb(34, 34, 38);
pub const TEXT: Color32 = Color32::from_rgb(245, 245, 247);
pub const MUTED: Color32 = Color32::from_rgb(163, 163, 170);
pub const FAINT: Color32 = Color32::from_rgb(112, 112, 120);
pub const ACCENT: Color32 = Color32::WHITE;
pub const RED: Color32 = Color32::from_rgb(255, 82, 97);
pub const AMBER: Color32 = Color32::from_rgb(255, 190, 92);
pub const GREEN: Color32 = Color32::from_rgb(76, 217, 130);

/// Height reserved for the island at the top of pages without a hero.
pub const TOP: f32 = 92.0;
/// Horizontal page margin.
pub const MARGIN: f32 = 44.0;

/// Symbols are moved down by this much of the font size, to the middle of Inter's capitals. Only
/// matters where a symbol appears inside of text; everything else is centered by `ui::symbol`.
pub const SYMBOL_DROP: f32 = 0.074;

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
/// Filled icon variants; outlined icons are part of every text font.
pub fn filled(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons-fill".into()))
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, bytes) in [
        (
            "inter",
            include_bytes!("../../../assets/fonts/Inter-Regular.ttf").as_slice(),
        ),
        (
            "inter-semibold",
            include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (
            "inter-display",
            include_bytes!("../../../assets/fonts/InterDisplay-Bold.ttf"),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    for (name, variant) in [
        ("icons", egui_phosphor::Variant::Regular),
        ("icons-fill", egui_phosphor::Variant::Fill),
    ] {
        let data = FontData::from_static(variant.font_bytes()).tweak(egui::FontTweak {
            y_offset_factor: SYMBOL_DROP,
            ..Default::default()
        });
        fonts.font_data.insert(name.into(), Arc::new(data));
    }
    let mut family = |f: FontFamily, first: &str| {
        // Scripts beyond Inter's coverage fall back to the system's fonts (eframe's provider).
        fonts.families.insert(
            f,
            vec![first.to_owned(), "icons".to_owned(), "inter".to_owned()],
        );
    };
    family(FontFamily::Proportional, "inter");
    family(FontFamily::Monospace, "inter");
    family(FontFamily::Name("semibold".into()), "inter-semibold");
    family(FontFamily::Name("display".into()), "inter-display");
    family(FontFamily::Name("icons-fill".into()), "icons-fill");
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
    });
    ctx.global_style_mut(|s| {
        for (style, size) in [
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Heading, 22.0),
        ] {
            s.text_styles.insert(style, regular(size));
        }
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;
        s.animation_time = 0.16;
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(14.0, 8.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.menu_width = 250.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 7.0,
            ..s.spacing.scroll
        };
        s.visuals = visuals();
    });
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(24);
    v.menu_corner_radius = CornerRadius::same(16);
    v.extreme_bg_color = RAISED;
    v.faint_bg_color = SURFACE;
    v.selection.bg_fill = Color32::from_white_alpha(56);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.hyperlink_color = TEXT;
    v.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(200),
    };
    v.window_shadow = v.popup_shadow;
    v.slider_trailing_fill = true;
    for (w, fill, text) in [
        (&mut v.widgets.noninteractive, SURFACE, TEXT),
        (&mut v.widgets.inactive, RAISED, TEXT),
        (&mut v.widgets.hovered, HOVER, Color32::WHITE),
        (&mut v.widgets.active, HOVER, Color32::WHITE),
        (&mut v.widgets.open, HOVER, Color32::WHITE),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0, text);
        w.corner_radius = CornerRadius::same(10);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v
}

/// Damped spring; slightly under-damped, which gives the island its elastic feel.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub pos: f32,
    vel: f32,
}

impl Spring {
    pub fn at(pos: f32) -> Self {
        Self { pos, vel: 0.0 }
    }

    /// Advances towards `target`; returns true while still moving.
    pub fn step(&mut self, target: f32, dt: f32) -> bool {
        const STIFFNESS: f32 = 420.0;
        const DAMPING: f32 = 33.0;
        let mut left = dt.min(0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            self.vel += (STIFFNESS * (target - self.pos) - DAMPING * self.vel) * h;
            self.pos += self.vel * h;
            left -= h;
        }
        if (target - self.pos).abs() < 0.15 && self.vel.abs() < 2.0 {
            *self = Self::at(target);
            return false;
        }
        true
    }
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_regardless_of_frame_rate() {
        for fps in [10.0, 60.0, 165.0] {
            let mut s = Spring::at(0.0);
            let mut frames = 0;
            while s.step(400.0, 1.0 / fps) {
                frames += 1;
                assert!(s.pos < 440.0, "overshoot at {fps} fps");
                assert!(frames as f32 / fps < 1.5, "too slow at {fps} fps");
            }
            assert_eq!(s.pos, 400.0);
        }
    }
}
