//! Colors, fonts and motion. Two looks: AMOLED (true black, the default) and Nekora.

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    Visuals,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// The looks GStream comes with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Theme {
    /// True black and white, the default.
    #[default]
    Amoled,
    /// Plum black with pink and lavender.
    Nekora,
    /// Warm browns and caramel, with dog ears.
    Biscuit,
}

#[derive(Debug)]
struct Palette {
    bg: Color32,
    surface: Color32,
    raised: Color32,
    hover: Color32,
    line: Color32,
    text: Color32,
    muted: Color32,
    faint: Color32,
    accent: Color32,
    /// Text and symbols on top of `accent`.
    on_accent: Color32,
    /// The two ends of the main button.
    primary: [Color32; 2],
    /// A second, quieter highlight.
    lilac: Color32,
    red: Color32,
    amber: Color32,
    green: Color32,
    /// Added to the corner radius of controls.
    round: u8,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const AMOLED: Palette = Palette {
    bg: Color32::BLACK,
    surface: rgb(12, 12, 14),
    raised: rgb(24, 24, 27),
    hover: rgb(38, 38, 43),
    line: rgb(34, 34, 38),
    text: rgb(245, 245, 247),
    muted: rgb(163, 163, 170),
    faint: rgb(112, 112, 120),
    accent: Color32::WHITE,
    on_accent: Color32::BLACK,
    primary: [Color32::WHITE, Color32::from_gray(210)],
    lilac: Color32::WHITE,
    red: rgb(255, 82, 97),
    amber: rgb(255, 190, 92),
    green: rgb(76, 217, 130),
    round: 0,
};

const NEKORA: Palette = Palette {
    bg: rgb(30, 8, 22),
    surface: rgb(48, 14, 36),
    raised: rgb(70, 22, 53),
    hover: rgb(96, 32, 73),
    line: rgb(112, 42, 86),
    text: rgb(255, 238, 248),
    muted: rgb(242, 188, 219),
    faint: rgb(188, 122, 162),
    accent: rgb(255, 110, 184),
    on_accent: rgb(48, 4, 30),
    primary: [rgb(255, 128, 194), rgb(255, 170, 222)],
    lilac: rgb(236, 172, 255),
    red: rgb(255, 102, 128),
    amber: rgb(255, 205, 150),
    green: rgb(160, 232, 200),
    round: 8,
};

const BISCUIT: Palette = Palette {
    bg: rgb(27, 17, 10),
    surface: rgb(44, 29, 18),
    raised: rgb(63, 42, 27),
    hover: rgb(86, 59, 37),
    line: rgb(105, 74, 47),
    text: rgb(255, 244, 230),
    muted: rgb(232, 205, 172),
    faint: rgb(172, 139, 106),
    accent: rgb(240, 166, 84),
    on_accent: rgb(43, 21, 3),
    primary: [rgb(242, 170, 90), rgb(255, 206, 140)],
    lilac: rgb(255, 224, 172),
    red: rgb(255, 112, 98),
    amber: rgb(255, 204, 104),
    green: rgb(178, 216, 132),
    round: 6,
};

static CURRENT: AtomicU8 = AtomicU8::new(0);

fn palette() -> &'static Palette {
    match current() {
        Theme::Amoled => &AMOLED,
        Theme::Nekora => &NEKORA,
        Theme::Biscuit => &BISCUIT,
    }
}

pub fn current() -> Theme {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Theme::Nekora,
        2 => Theme::Biscuit,
        _ => Theme::Amoled,
    }
}

/// Switches the look. Takes effect with the next frame.
pub fn apply(ctx: &Context, theme: Theme) {
    CURRENT.store(theme as u8, Ordering::Relaxed);
    ctx.global_style_mut(|s| s.visuals = visuals());
    ctx.request_repaint();
}

macro_rules! colors {
    ($($name:ident),*) => {$(
        pub fn $name() -> Color32 {
            palette().$name
        }
    )*};
}
colors!(
    bg, surface, raised, hover, line, text, muted, faint, accent, on_accent, lilac, red, amber,
    green
);

pub fn primary() -> [Color32; 2] {
    palette().primary
}

/// Height kept free at the top of pages without a hero: for the island, or on a phone, whose
/// island is at the bottom, for the back button where there is one.
pub fn top() -> f32 {
    f32::from(TOP.load(Ordering::Relaxed))
}

static TOP: AtomicU8 = AtomicU8::new(if cfg!(windows) { 92 } else { 20 });

/// Only for phones: whether the open page has a back button at its top.
pub fn set_back_button(shown: bool) {
    if !cfg!(windows) {
        TOP.store(if shown { 60 } else { 20 }, Ordering::Relaxed);
    }
}

/// Horizontal page margin. A phone's width belongs to what is on it.
pub const MARGIN: f32 = if cfg!(windows) { 44.0 } else { 20.0 };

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
    v.panel_fill = bg();
    v.window_fill = surface();
    v.window_stroke = Stroke::new(1.0, line());
    v.window_corner_radius = CornerRadius::same(24 + palette().round);
    v.menu_corner_radius = CornerRadius::same(16 + palette().round);
    v.extreme_bg_color = raised();
    v.faint_bg_color = surface();
    v.selection.bg_fill = match current() {
        Theme::Amoled => Color32::from_white_alpha(56),
        Theme::Nekora | Theme::Biscuit => alpha(accent(), 0.4),
    };
    v.selection.stroke = Stroke::new(1.0, text());
    v.hyperlink_color = match current() {
        Theme::Amoled => text(),
        Theme::Nekora | Theme::Biscuit => lilac(),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(200),
    };
    v.window_shadow = v.popup_shadow;
    v.slider_trailing_fill = true;
    for (w, fill, text) in [
        (&mut v.widgets.noninteractive, surface(), text()),
        (&mut v.widgets.inactive, raised(), text()),
        (&mut v.widgets.hovered, hover(), Color32::WHITE),
        (&mut v.widgets.active, hover(), Color32::WHITE),
        (&mut v.widgets.open, hover(), Color32::WHITE),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0, text);
        w.corner_radius = CornerRadius::same(10 + palette().round);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line());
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

    /// A push that it has to recover from.
    pub fn kick(&mut self, speed: f32) {
        self.vel += speed;
    }

    /// Advances towards `target`; returns true while still moving.
    pub fn step(&mut self, target: f32, dt: f32) -> bool {
        self.step_with(target, dt, 420.0, 33.0)
    }

    /// The same, with a spring of its own stiffness and damping.
    pub fn step_with(&mut self, target: f32, dt: f32, stiffness: f32, damping: f32) -> bool {
        let mut left = dt.min(0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            self.vel += (stiffness * (target - self.pos) - damping * self.vel) * h;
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
    fn amoled_stays_as_it_was() {
        assert_eq!(AMOLED.bg, Color32::BLACK);
        assert_eq!(AMOLED.accent, Color32::WHITE);
        assert_eq!(AMOLED.round, 0);
        assert_eq!(Theme::default(), Theme::Amoled);
    }

    #[test]
    fn text_is_readable_in_every_theme() {
        let lum = |c: Color32| {
            let f = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let contrast = |a, b| {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for p in [&AMOLED, &NEKORA, &BISCUIT] {
            assert!(contrast(p.text, p.raised) > 7.0);
            assert!(contrast(p.muted, p.raised) > 4.5);
            assert!(contrast(p.on_accent, p.accent) > 4.5);
            for end in p.primary {
                assert!(contrast(p.on_accent, end) > 4.5);
            }
        }
    }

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
