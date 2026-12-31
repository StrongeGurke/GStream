//! Symbols, centered by their real shape. Everything that shows one goes through here.
//!
//! Phosphor's symbols are glyphs of a font, but drawing them as text puts them where a letter would
//! be: the row has the height of the text font, and many shapes aren't in the middle of their
//! glyph (a lock or a caret is off by 5 % and more). So the outline is measured once per symbol,
//! and its middle goes exactly where the caller wants it.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use eframe::egui::{Color32, FontId, Painter, Pos2, Response, Sense, Ui, Vec2, vec2};
use egui_phosphor::{Variant, regular as icon};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

use crate::theme::{filled, regular};

/// Height of the middle of a symbol's square above the baseline, in parts of the font size.
const MIDDLE: f32 = 0.4375;

/// Shapes that look wrong when their bounding box is centered, because most of their area is on
/// one side: triangles. The number is how far the box has to move to the right, in parts of the
/// font size, to have the center of the area in the middle.
const OPTICAL: [(&str, f32); 3] = [
    (icon::PLAY, 0.094),
    (icon::FAST_FORWARD, 0.062),
    (icon::REWIND, -0.062),
];

/// Bounds of an outline. Phosphor's glyphs have an invisible line at their left edge, which must
/// not count, so contours without an area are left out.
struct Bounds {
    all: Option<[f32; 4]>,
    contour: Vec<(f32, f32)>,
}

impl Bounds {
    fn curve(&mut self, at: impl Fn(f32) -> (f32, f32)) {
        self.contour.extend((1..=8).map(|i| at(i as f32 / 8.0)));
    }

    fn last(&self) -> (f32, f32) {
        self.contour.last().copied().unwrap_or_default()
    }

    fn finish(&mut self) {
        let points = std::mem::take(&mut self.contour);
        let next = points.iter().cycle().skip(1);
        let area: f32 = points
            .iter()
            .zip(next)
            .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
            .sum();
        if area.abs() < 200.0 {
            return;
        }
        let b = self
            .all
            .get_or_insert([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
        for (x, y) in points {
            *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
    }
}

impl OutlinePen for Bounds {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.contour.push((x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.contour.push((x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (ax, ay) = self.last();
        self.curve(|t| {
            let mix =
                |a: f32, c: f32, b: f32| (1.0 - t) * ((1.0 - t) * a + 2.0 * t * c) + t * t * b;
            (mix(ax, cx, x), mix(ay, cy, y))
        });
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.contour.extend([(ax, ay), (bx, by), (x, y)]);
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// Middle of the shape as seen from the middle of the glyph's square, in parts of the font size
/// and downwards like on screen.
fn measure(glyph: &str, solid: bool) -> Vec2 {
    let variant = if solid {
        Variant::Fill
    } else {
        Variant::Regular
    };
    let read = || {
        let font = FontRef::new(variant.font_bytes()).ok()?;
        let em = f32::from(
            font.metrics(Size::unscaled(), LocationRef::default())
                .units_per_em,
        );
        let id = font.charmap().map(glyph.chars().next()?)?;
        let mut b = Bounds {
            all: None,
            contour: Vec::new(),
        };
        let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
        font.outline_glyphs().get(id)?.draw(settings, &mut b).ok()?;
        b.finish();
        let [x0, y0, x1, y1] = b.all?;
        let middle = vec2((x0 + x1) / 2.0 / em - 0.5, MIDDLE - (y0 + y1) / 2.0 / em);
        let optical = OPTICAL.iter().find(|(g, _)| *g == glyph);
        Some(middle - vec2(optical.map_or(0.0, |(_, x)| *x), 0.0))
    };
    read().unwrap_or_default()
}

fn offset(glyph: &str, solid: bool) -> Vec2 {
    static KNOWN: LazyLock<Mutex<HashMap<(String, bool), Vec2>>> = LazyLock::new(Mutex::default);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(o) = known.get(&(glyph.to_owned(), solid)) {
        return *o;
    }
    let o = measure(glyph, solid);
    known.insert((glyph.to_owned(), solid), o);
    o
}

/// Symbols of something that is switched on and off: they fill up, see `motion::fill`.
pub const TOGGLES: [&str; 5] = [
    icon::HEART,
    icon::THUMBS_UP,
    icon::THUMBS_DOWN,
    icon::CHECK_CIRCLE,
    icon::BOOKMARK_SIMPLE,
];

/// The usual font of a symbol. Transport and the toggles fill up when active. Line symbols like
/// arrows or a plus don't, their filled variants are boxes.
pub fn font(glyph: &str, size: f32, on: bool) -> FontId {
    const SOLID: [&str; 11] = [
        icon::PLAY,
        icon::PAUSE,
        icon::STOP,
        icon::PLAY_PAUSE,
        icon::SKIP_BACK,
        icon::SKIP_FORWARD,
        icon::REWIND,
        icon::FAST_FORWARD,
        icon::SPEAKER_HIGH,
        icon::SPEAKER_X,
        icon::SUBTITLES,
    ];
    if on && (SOLID.contains(&glyph) || TOGGLES.contains(&glyph)) {
        filled(size)
    } else {
        regular(size)
    }
}

/// Paints a symbol around `center`, outlined with `theme::regular` and solid with `theme::filled`.
pub fn paint(p: &Painter, center: Pos2, glyph: &str, font: FontId, color: Color32) {
    if glyph.is_empty() {
        return;
    }
    let (size, solid) = (font.size, font.family == filled(1.0).family);
    let g = p.layout_no_wrap(glyph.to_owned(), font, color);
    let scale = p.pixels_per_point();
    let Some(origin) = g.rows.first().and_then(|row| {
        let glyph = row.row.glyphs.first()?;
        // epaint puts the picture of the glyph on whole pixels, so the origin moves with it.
        let picture = glyph.uv_rect.offset;
        let painted = ((glyph.pos.to_vec2() + picture) * scale).round() / scale;
        let drop = vec2(0.0, crate::theme::SYMBOL_DROP * size);
        Some(row.pos.to_vec2() + painted - (picture - drop))
    }) else {
        return;
    };
    // Where the middle of the shape is inside the galley.
    let square = origin + vec2(size / 2.0, -MIDDLE * size);
    let middle = square + offset(glyph, solid) * size;
    let pos = center - middle;
    #[cfg(debug_assertions)]
    crate::drive::symbol(p, glyph, center, size);
    p.galley(pos, g, color);
}

/// A symbol in the flow of a layout. `line` is the font of the text next to it: the symbol sits in
/// the middle of its first row.
pub fn label(ui: &mut Ui, glyph: &str, font: FontId, color: Color32, line: FontId) -> Response {
    let height = ui.fonts_mut(|f| f.row_height(&line));
    let (rect, r) = ui.allocate_exact_size(vec2(font.size, height), Sense::hover());
    paint(ui.painter(), rect.center(), glyph, font, color);
    r
}

/// The same without text next to it.
pub fn alone(ui: &mut Ui, glyph: &str, font: FontId, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(font.size), Sense::hover());
    paint(ui.painter(), rect.center(), glyph, font, color);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_measured_without_the_invisible_line() {
        // Symmetric shapes are in the middle of their square already.
        for glyph in [icon::X, icon::PLUS, icon::DOTS_THREE, icon::CHECK_CIRCLE] {
            assert!(measure(glyph, false).length() < 0.005, "{glyph:?}");
        }
        // These aren't. The numbers are from the outlines in the font.
        let lock = measure(icon::LOCK_SIMPLE, false);
        assert!(
            lock.x.abs() < 0.005 && (lock.y + 0.047).abs() < 0.005,
            "{lock}"
        );
        let caret = measure(icon::CARET_LEFT, false);
        assert!(
            (caret.x + 0.031).abs() < 0.005 && caret.y.abs() < 0.005,
            "{caret}"
        );
        // A triangle keeps its center of area in the middle, both directions alike.
        assert!(measure(icon::PLAY, true).length() < 0.005);
        let (back, forward) = (
            measure(icon::REWIND, true),
            measure(icon::FAST_FORWARD, true),
        );
        assert!(forward.length() < 0.005 && (back.x - 0.031).abs() < 0.005);
    }

    fn sources() -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut folders = vec![std::path::PathBuf::from("src")];
        while let Some(f) = folders.pop() {
            for e in std::fs::read_dir(f).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("symbol.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap();
                    out.push((path.display().to_string(), text));
                }
            }
        }
        out
    }

    /// Symbols inside of text would be aligned like letters again.
    #[test]
    fn symbols_are_never_drawn_as_text() {
        for (file, text) in sources() {
            let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            for call in [
                "RichText::new(",
                "p.text(",
                "painter().text(",
                "format!(",
                "layout_no_wrap(",
                "line(",
                "layout(",
            ] {
                for (i, _) in flat.match_indices(call) {
                    // The end of another name, like `with_layout(`.
                    if flat[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let end = flat[i..].find(';').map_or(flat.len(), |e| i + e);
                    let statement: String = flat[i..end].chars().take(160).collect();
                    let depth_end = closing(&statement[call.len()..]);
                    let args = &statement[call.len()..call.len() + depth_end];
                    assert!(
                        !args.contains("icon::")
                            && !args.split([',', ' ', ')']).any(|a| a == "glyph"),
                        "{file}: use symbol::paint or symbol::label for {statement}"
                    );
                }
            }
        }
    }

    /// Length up to the parenthesis that closes the call.
    fn closing(s: &str) -> usize {
        let mut depth = 1;
        for (i, c) in s.char_indices() {
            depth += i32::from(c == '(') - i32::from(c == ')');
            if depth == 0 {
                return i;
            }
        }
        s.len()
    }
}
