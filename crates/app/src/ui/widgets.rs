//! Shared building blocks. Custom-painted, but focusable and labelled for screen readers.

use crate::images::Picture;
use crate::stupid;
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontId, Galley, Id, Layout, Painter, Pos2,
    Rect, Response, RichText, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextWrapMode, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::Error;
use gstream_api::models::{Item, Kind, UserData};
use gstream_api::taste::Ident;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::{cute, motion, symbol};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::i18n::{tr, tr_count, tr_with};
use crate::theme::{self, alpha, display, filled, regular, semibold};

static CARD_SIZE: AtomicU32 = AtomicU32::new(100);

/// Follows the setting; call once per frame.
pub fn set_card_size(percent: u32) {
    CARD_SIZE.store(percent.clamp(60, 180), Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Art {
    Poster,
    Wide,
    Square,
}

impl Art {
    pub fn ratio(self) -> f32 {
        match self {
            Self::Poster => 1.5,
            Self::Wide => 0.5625,
            Self::Square => 1.0,
        }
    }

    pub fn width(self) -> f32 {
        let width = match self {
            Self::Poster => 164.0,
            Self::Wide => 292.0,
            Self::Square => 176.0,
        };
        width * CARD_SIZE.load(Ordering::Relaxed) as f32 / 100.0
    }

    /// The natural shape for lists of this kind of item.
    pub fn of(kind: Kind) -> Self {
        match kind {
            Kind::MusicAlbum
            | Kind::MusicArtist
            | Kind::Audio
            | Kind::Playlist
            | Kind::TvChannel
            | Kind::MusicGenre => Self::Square,
            Kind::Episode
            | Kind::Video
            | Kind::MusicVideo
            | Kind::Recording
            | Kind::Program
            | Kind::CollectionFolder
            | Kind::UserView
            | Kind::Photo
            | Kind::PhotoAlbum => Self::Wide,
            _ => Self::Poster,
        }
    }
}

const LABEL_HEIGHT: f32 = 46.0;

// --- Text ---

pub fn layout(
    p: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    p.layout_job(job)
}

/// One line, elided at `width`. Returns the painted rectangle.
pub fn line(p: &Painter, pos: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let g = layout(p, text, font, color, width, 1);
    let r = Rect::from_min_size(pos, g.size());
    p.galley(pos, g, color);
    r
}

/// Text with a soft shadow, readable on artwork.
pub fn shadowed(p: &Painter, pos: Pos2, g: Arc<Galley>, color: Color32) {
    p.galley_with_override_text_color(
        pos + vec2(0.0, 1.5),
        g.clone(),
        Color32::from_black_alpha(150),
    );
    p.galley(pos, g, color);
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(semibold(20.0))
            .color(theme::text()),
    );
}

pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn runtime(seconds: f64) -> String {
    let m = (seconds / 60.0).round() as u64;
    if m >= 60 {
        format!("{}h {}m", m / 60, m % 60)
    } else {
        format!("{m}m")
    }
}

/// Title and subtitle for cards and the player.
pub fn labels(i: &Item) -> (String, String) {
    let year = i.production_year.map(|y| y.to_string()).unwrap_or_default();
    match i.kind {
        Kind::Episode => {
            let code = i.episode_code();
            let sub = if code.is_empty() {
                i.name.clone()
            } else {
                format!("{code} · {}", i.name)
            };
            (
                if i.series_name.is_empty() {
                    i.name.clone()
                } else {
                    i.series_name.clone()
                },
                sub,
            )
        }
        Kind::Season => (i.name.clone(), i.series_name.clone()),
        Kind::Series => {
            let end = i.end_date.get(..4).filter(|e| *e != year);
            let years = match (i.status.as_str(), end) {
                ("Continuing", _) if !year.is_empty() => {
                    tr_with("{year} – now", &[("year", &year)])
                }
                ("Ended", Some(end)) => format!("{year} – {end}"),
                _ => year,
            };
            (i.name.clone(), years)
        }
        Kind::MusicAlbum | Kind::Audio | Kind::MusicVideo => (i.name.clone(), i.artist_line()),
        Kind::TvChannel => (
            i.name.clone(),
            i.current_program
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
        ),
        Kind::Program | Kind::Recording => (
            i.name.clone(),
            if i.episode_title.is_empty() {
                i.channel_name.clone()
            } else {
                i.episode_title.clone()
            },
        ),
        Kind::BoxSet | Kind::Playlist | Kind::Folder | Kind::PhotoAlbum => {
            let n = i.child_count.unwrap_or(0);
            (
                i.name.clone(),
                if n > 0 {
                    tr_count("{n} item", "{n} items", n as usize)
                } else {
                    String::new()
                },
            )
        }
        _ => (i.name.clone(), year),
    }
}

// --- Buttons ---

pub fn info(r: &Response, label: &str) {
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
}

pub fn focus_ring(p: &Painter, r: &Response, rect: Rect, radius: f32) {
    if r.has_focus() {
        p.rect_stroke(
            rect.expand(3.0),
            radius + 3.0,
            Stroke::new(2.0, theme::accent()),
            StrokeKind::Outside,
        );
    }
}

/// The ring of the keyboard around something that isn't the widget itself.
pub fn focus_ring_at(p: &Painter, rect: Rect, radius: f32) {
    let stroke = Stroke::new(2.0, theme::accent());
    p.rect_stroke(rect.expand(3.0), radius + 3.0, stroke, StrokeKind::Outside);
}

/// Capsule button; `primary` is the filled one.
pub fn pill(ui: &mut Ui, glyph: &str, text: &str, primary: bool) -> Response {
    let fills = if primary {
        theme::primary()
    } else {
        [theme::raised(), theme::hover()]
    };
    capsule(ui, glyph, text, primary, fills)
}

/// For actions that delete something.
pub fn danger(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    let fills = [theme::red(), Color32::from_rgb(255, 120, 130)];
    capsule(ui, glyph, text, true, fills)
}

/// The main action of a page on a phone, as wide as what is left of the line.
pub fn wide_pill(ui: &mut Ui, glyph: &str, text: &str) -> Response {
    let width = Some(ui.available_width());
    capsule_of(ui, glyph, text, true, theme::primary(), width)
}

/// Dark text if `primary`, light text otherwise.
pub fn capsule(
    ui: &mut Ui,
    glyph: &str,
    text: &str,
    primary: bool,
    fills: [Color32; 2],
) -> Response {
    capsule_of(ui, glyph, text, primary, fills, None)
}

fn capsule_of(
    ui: &mut Ui,
    glyph: &str,
    text: &str,
    primary: bool,
    fills: [Color32; 2],
    wide: Option<f32>,
) -> Response {
    let color = if primary {
        theme::on_accent()
    } else {
        theme::text()
    };
    let font = semibold(14.5);
    let g = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let icon_w = if glyph.is_empty() { 0.0 } else { 26.0 };
    let fits = g.size().x + icon_w + if text.is_empty() { 18.0 } else { 38.0 };
    let w = wide.map_or(fits, |w| w.max(fits));
    let height = if wide.is_some() { 48.0 } else { 42.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = fills[0].lerp_to_gamma(fills[1], t);
    let p = ui.painter();
    let body = motion::squashed(rect, motion::press(&r));
    p.rect_filled(body, 21.0, fill);
    if !primary {
        p.rect_stroke(
            body,
            21.0,
            Stroke::new(1.0, Color32::from_white_alpha(18)),
            StrokeKind::Inside,
        );
        motion::edge_glow(p, body, 21.0, t);
    }
    // In the middle of a wide one.
    let mut x = rect.left() + (w - fits) / 2.0 + if text.is_empty() { 9.0 } else { 19.0 };
    if !glyph.is_empty() {
        let font = |g: &str| symbol::font(g, 18.0, primary);
        motion::swap(p, r.id, pos2(x + 9.0, rect.center().y), glyph, font, color);
        x += icon_w;
    }
    p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
    focus_ring(p, &r, rect, 21.0);
    info(&r, text);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Round icon button with a tooltip that doubles as its accessible name.
pub fn round(ui: &mut Ui, glyph: &str, tip: &str, size: f32, on: bool) -> Response {
    round_untold(ui, glyph, tip, size, on)
        .on_hover_text(stupid::both(tip).as_deref().unwrap_or(tip))
}

/// [`round`] for a button that shows more than its name while the pointer is on it.
pub fn round_untold(ui: &mut Ui, glyph: &str, name: &str, size: f32, on: bool) -> Response {
    // A finger needs more room than what is drawn.
    let hit = if super::TOUCH { size.max(44.0) } else { size };
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(hit), Sense::click());
    let seen = Rect::from_center_size(rect.center(), Vec2::splat(size));
    paint_round(ui, seen, &r, glyph, size * 0.5, on);
    info(&r, name);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn paint_round(ui: &Ui, rect: Rect, r: &Response, glyph: &str, size: f32, on: bool) {
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    let p = ui.painter();
    if t > 0.0 {
        p.circle_filled(
            rect.center(),
            rect.width() / 2.0,
            alpha(Color32::from_white_alpha(28), t),
        );
    }
    let color = if on {
        theme::accent()
    } else {
        theme::muted().lerp_to_gamma(Color32::WHITE, t)
    };
    let scale = (1.0 - 0.12 * motion::press(r)) * motion::pop(ui.ctx(), r.id, on);
    if symbol::TOGGLES.contains(&glyph) {
        motion::fill(p, r.id, rect.center(), glyph, size * scale, on, color);
    } else {
        let font = |g: &str| symbol::font(g, size * scale, on);
        motion::swap(p, r.id, rect.center(), glyph, font, color);
    }
    focus_ring(p, r, rect, rect.width() / 2.0);
}

/// Small selectable capsule for tabs and filters.
pub fn chip(ui: &mut Ui, text: &str, on: bool) -> Response {
    chip_with(ui, "", text, "", on)
}

/// With symbols before and after the text, each may be empty.
pub fn chip_with(ui: &mut Ui, before: &str, text: &str, after: &str, on: bool) -> Response {
    const SYMBOL: f32 = 15.0;
    const GAP: f32 = 7.0;
    let color = if on {
        theme::on_accent()
    } else {
        theme::text()
    };
    let g = ui.painter().layout_no_wrap(
        text.to_owned(),
        if on { semibold(13.0) } else { regular(13.0) },
        color,
    );
    let extra = |s: &str| if s.is_empty() { 0.0 } else { SYMBOL + GAP };
    let width = extra(before) + g.size().x + extra(after) + 28.0;
    // Nothing but a symbol gets a round one.
    let width = if text.is_empty() { 32.0 } else { width };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    let fill = if on {
        theme::accent()
    } else {
        theme::raised().lerp_to_gamma(theme::hover(), t)
    };
    let body = motion::squashed(rect, motion::press(&r));
    ui.painter().rect_filled(body, 16.0, fill);
    let p = ui.painter();
    if text.is_empty() {
        symbol::paint(p, rect.center(), before, regular(SYMBOL), color);
    } else {
        let y = rect.center().y;
        let inset = 14.0 + SYMBOL / 2.0;
        let (left, right) = (rect.left() + inset, rect.right() - inset);
        motion::swap(p, r.id, pos2(left, y), before, |_| regular(SYMBOL), color);
        symbol::paint(p, pos2(right, y), after, regular(SYMBOL), color);
        let x = rect.left() + 14.0 + extra(before);
        if after == icon::CARET_DOWN {
            // The value of a menu, which somebody just changed.
            motion::morph(p, r.id, pos2(x, y), text, regular(13.0), color);
        } else {
            p.galley(pos2(x, y - g.size().y / 2.0), g, color);
        }
    }
    focus_ring(p, &r, rect, 16.0);
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, text));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    toggle_in(ui, on, label, theme::accent())
}

/// With another color than the accent while it is on.
pub fn toggle_in(ui: &mut Ui, on: &mut bool, label: &str, color: Color32) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(46.0, 27.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let k = ui
        .ctx()
        .animate_bool_with_time(r.id, *on, motion::secs(motion::SWIFT));
    let (t, pressed) = (theme::ease_out(k), motion::press(&r));
    let p = ui.painter();
    p.rect_filled(rect, 14.0, theme::hover().lerp_to_gamma(color, t));
    // Long while it travels and under the finger, round once it is there.
    let long = 4.0 * k * (1.0 - k) * 6.0 + pressed * 3.0;
    let half = vec2(10.5 + long / 2.0, 10.5 - long * 0.16);
    let x = egui::lerp(rect.left() + 3.0 + half.x..=rect.right() - 3.0 - half.x, t);
    let knob = pos2(x, rect.center().y);
    p.rect_filled(
        Rect::from_center_size(knob, 2.0 * half),
        half.y,
        theme::muted().lerp_to_gamma(theme::on_accent(), t),
    );
    if cute::on() {
        cute::paw(
            p,
            knob,
            13.0,
            color.lerp_to_gamma(theme::surface(), 1.0 - t),
            0.0,
        );
    }
    focus_ring(p, &r, rect, 14.0);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Menu entry with an icon.
pub fn entry(ui: &mut Ui, glyph: &str, text: &str) -> bool {
    choice(ui, glyph, text, false)
}

/// Menu entry that can be marked as the current choice.
pub fn choice(ui: &mut Ui, glyph: &str, text: &str, on: bool) -> bool {
    let w = ui.available_width().max(210.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    let p = ui.painter();
    let lit = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus());
    p.rect_filled(rect, 10.0, alpha(theme::hover(), lit));
    let glyph = if on { icon::CHECK } else { glyph };
    symbol::paint(
        p,
        pos2(rect.left() + 20.0, rect.center().y),
        glyph,
        regular(16.0),
        if on { theme::text() } else { theme::muted() },
    );
    let g = layout(
        p,
        text,
        if on { semibold(13.5) } else { regular(13.5) },
        theme::text(),
        rect.width() - 48.0,
        1,
    );
    p.galley(
        pos2(rect.left() + 38.0, rect.center().y - g.size().y / 2.0),
        g,
        theme::text(),
    );
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text));
    let clicked = r.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Lists longer than this get a field to search them.
pub const LONG_LIST: usize = 10;

/// The inside of a long menu: a field to search, then the entries, which scroll. `add` gets what
/// was typed in lowercase. The menu has to stay open on clicks inside, and whoever opens it calls
/// `new_search`.
pub fn search_list(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui, &str)) {
    let id = search_id(key);
    let stored = ui.data(|d| d.get_temp::<String>(id));
    // Opened anew: empty, and ready to type.
    let fresh = stored.is_none();
    let mut text = stored.unwrap_or_default();
    let width = ui.available_width().max(210.0);
    let field = input(ui, key, &mut text, tr("Search"), false, width);
    if fresh {
        field.request_focus();
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(id, text.clone()));
    let height = (ui.ctx().content_rect().height() * 0.45).clamp(140.0, 340.0);
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .min_scrolled_height(height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            add(ui, &text.trim().to_lowercase());
        });
}

fn search_id(key: &str) -> Id {
    Id::unique(("search-list", key))
}

/// Forgets what was typed into a long menu before. Call when its button is clicked.
pub fn new_search(ctx: &egui::Context, key: &str) {
    ctx.data_mut(|d| d.remove::<String>(search_id(key)));
}

/// Whether an entry matches what was typed, which is lowercase already.
pub fn matches(name: &str, typed: &str) -> bool {
    typed.is_empty() || name.to_lowercase().contains(typed)
}

/// Single-line text input in the app's style.
pub fn input(
    ui: &mut Ui,
    id: &str,
    text: &mut String,
    hint: &str,
    masked: bool,
    width: f32,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
    let id = Id::unique(id);
    let focused = ui.memory(|m| m.has_focus(id));
    let lit = ui.ctx().animate_bool(id.with("focus"), focused);
    ui.painter().rect(
        rect,
        15.0,
        theme::raised(),
        Stroke::new(
            1.0,
            theme::line().lerp_to_gamma(Color32::from_white_alpha(130), lit),
        ),
        StrokeKind::Inside,
    );
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .hint_text(RichText::new(hint).color(theme::faint()))
        .password(masked)
        .frame(egui::Frame::NONE)
        .font(regular(15.0))
        .align(eframe::egui::Align2::LEFT_CENTER);
    let r = ui.place(rect.shrink2(vec2(16.0, 6.0)), edit);
    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, hint));
    r
}

// --- States ---

/// For pages that load. Stays away at first: most answers are there before it would be more than
/// a flicker.
pub fn spinner(ui: &mut Ui) {
    const PATIENCE: f64 = 0.5;
    let now = ui.input(|i| i.time);
    let frame = ui.ctx().cumulative_frame_nr();
    // Every place has its own wait. Another page or tab is another place.
    let id = Id::unique(("spinner", ui.scope_id()));
    let known = ui
        .data(|d| d.get_temp::<(f64, u64)>(id))
        // It goes on only while it was there at the last frame.
        .filter(|(_, last)| frame <= last + 1);
    if known.is_none() {
        super::poring::forget(ui.ctx());
    }
    let since = known.map_or(now, |(since, _)| since);
    ui.data_mut(|d| d.insert_temp(id, (since, frame)));
    if now - since < PATIENCE {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.4).clamp(20.0, 320.0));
        // Poring where there is room for it, the ring in small dialogs and in builds without it.
        if crate::pet::pack::HAS_PORING
            && ui.available_width() > 320.0
            && ui.clip_rect().height() > 330.0
        {
            let (r, _) = ui.allocate_exact_size(vec2(220.0, 110.0), Sense::hover());
            let feet = r.center_bottom() - vec2(0.0, 10.0);
            super::poring::wait(ui.painter(), feet, 100, (now - since - PATIENCE) as f32);
        } else {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
            spin(ui.painter(), r.center(), 14.0, theme::text());
        }
    });
}

/// The same for a part of a page or a dialog, without the wait.
pub fn spinner_small(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
    if ui.is_rect_visible(r) {
        spin(ui.painter(), r.center(), 9.0, theme::text());
    }
}

/// A pill whose symbol turns into the spinner while its work runs.
pub fn busy_pill(ui: &mut Ui, glyph: &str, text: &str, primary: bool, busy: bool) -> Response {
    let r = pill(ui, if busy { " " } else { glyph }, text, primary);
    if busy && ui.is_rect_visible(r.rect) {
        let color = if primary {
            theme::on_accent()
        } else {
            theme::text()
        };
        let at = pos2(r.rect.left() + 28.0, r.rect.center().y);
        spin(ui.painter(), at, 8.0, color);
    }
    r
}

pub fn spin(p: &Painter, center: Pos2, radius: f32, color: Color32) {
    let time = p.ctx().input(|i| i.time) as f32;
    let start = time * 5.0;
    let points: Vec<Pos2> = (0..=24)
        .map(|i| {
            let a = start + i as f32 / 24.0 * 4.2;
            center + radius * vec2(a.cos(), a.sin())
        })
        .collect();
    if cute::on() {
        // Paws that walk in a circle.
        for i in 0..5 {
            let a = (start / 1.26).floor() * 1.26 - i as f32 * 1.0;
            cute::paw(
                p,
                center + radius * vec2(a.cos(), a.sin()),
                radius * 0.75,
                alpha(color, 1.0 - i as f32 * 0.19),
                a + std::f32::consts::PI,
            );
        }
    } else {
        p.circle_stroke(center, radius, Stroke::new(2.6, alpha(color, 0.12)));
        p.add(Shape::line(points, Stroke::new(2.6, color)));
    }
    p.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
}

pub fn empty(ui: &mut Ui, glyph: &str, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        // It rises into place instead of jumping in where something else was expected.
        let t = motion::entrance(ui.ctx(), egui::Id::unique(("empty", title)), 0.0);
        ui.multiply_opacity(t);
        ui.add_space((ui.available_height() * 0.28).clamp(24.0, 260.0) + 12.0 * (1.0 - t));
        if cute::on() {
            let (rect, _) = ui.allocate_exact_size(vec2(110.0, 84.0), Sense::hover());
            cute::face(ui.painter(), rect.center(), 80.0, theme::accent());
        } else {
            symbol::alone(ui, glyph, regular(46.0), theme::faint());
        }
        ui.label(RichText::new(title).font(semibold(19.0)));
        wrapped(ui, hint, regular(14.0), theme::muted());
    });
}

/// Returns true when the user wants to retry.
pub fn failed(ui: &mut Ui, e: &Error) -> bool {
    // What was waited for never came, so nothing makes room for it.
    super::poring::forget(ui.ctx());
    // Nobody has to press a button once there is a connection again.
    if matches!(e, Error::Blocked | Error::Interrupted) {
        if gstream_api::net::route() != gstream_api::net::Route::Closed {
            return true;
        }
        super::tor::waiting(ui);
        return false;
    }
    empty(
        ui,
        icon::WIFI_SLASH,
        tr("That didn't work"),
        &crate::i18n::error(e),
    );
    ui.vertical_centered(|ui| pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked())
        .inner
}

// --- Cards ---

/// Poster, still or cover with labels. Handles navigation, playback and the context menu.
pub fn card(ui: &mut Ui, cx: &mut Cx, item: &Item, width: f32, art: Art) -> Response {
    let image_size = vec2(width, width * art.ratio());
    let (rect, r) = ui.allocate_exact_size(image_size + vec2(0.0, LABEL_HEIGHT), Sense::click());
    if !ui.is_rect_visible(rect) && !r.has_focus() {
        return r;
    }
    if r.gained_focus() {
        ui.scroll_to_rect(rect.expand(40.0), None);
    }
    let (title, sub) = labels(item);
    let still = Rect::from_min_size(rect.min, image_size);
    let hover = r.hovered() || r.has_focus();
    let t = theme::ease_out(ui.ctx().animate_bool_with_time(
        r.id,
        hover,
        crate::ui::motion::secs(0.18),
    ));
    let image_rect = still.expand(t * width * 0.018);
    let round = is_round(item.kind);
    let p = ui.painter().clone();
    let place = artwork(&p, cx, item, still, image_rect, art);
    let radius = place.radius;
    let data = cx.data_of(item);
    badges(&p, image_rect, item, &data);
    if t > 0.0 {
        if !round {
            p.rect_filled(image_rect, radius, alpha(Color32::from_black_alpha(90), t));
        }
        p.rect_stroke(
            image_rect,
            radius,
            // The rest of the light is where the pointer is.
            Stroke::new(
                1.5,
                alpha(
                    Color32::from_white_alpha(if motion::still() { 150 } else { 70 }),
                    t,
                ),
            ),
            StrokeKind::Inside,
        );
        motion::edge_glow(&p, image_rect, radius, t);
    }
    let mut play = false;
    // Gelato's entry for something that isn't out: there is nothing to play.
    let soon = crate::discover::not_yet(item).is_some();
    if soon {
        let color = theme::text();
        let label = layout(
            &p,
            tr("Not released yet"),
            semibold(11.5),
            color,
            width - 24.0,
            1,
        );
        let size = label.size() + vec2(12.0, 6.0);
        let back = Rect::from_min_size(image_rect.left_top() + vec2(6.0, 6.0), size);
        p.rect_filled(back, 9.0, Color32::from_black_alpha(215));
        p.galley(back.min + vec2(6.0, 3.0), label, color);
    }
    let mut said = None;
    if t > 0.0
        && width >= 140.0
        && matches!(item.kind, Kind::Movie | Kind::Series)
        && let Some(about) = Ident::of(item)
    {
        said = super::taste::hovered(ui, &p, cx, &about, item, image_rect, t, r.clicked());
    }
    if playable(item.kind) && !soon && t > 0.0 {
        let c = pos2(image_rect.right() - 28.0, image_rect.bottom() - 28.0);
        let hit = Rect::from_center_size(c, Vec2::splat(40.0));
        let over = ui.rect_contains_pointer(hit);
        p.circle_filled(c, if over { 20.0 } else { 18.0 }, alpha(theme::accent(), t));
        symbol::paint(
            &p,
            c,
            icon::PLAY,
            filled(17.0),
            alpha(theme::on_accent(), t),
        );
        play = r.clicked() && over;
    }
    let y = still.bottom() + 9.0;
    let now = cx.playing == Some(item.id.as_str());
    line(
        &p,
        pos2(rect.left() + 1.0, y),
        &title,
        semibold(13.5),
        if now { theme::green() } else { theme::text() },
        width - 2.0,
    );
    line(
        &p,
        pos2(rect.left() + 1.0, y + 18.0),
        &sub,
        regular(12.5),
        theme::muted(),
        width - 2.0,
    );
    focus_ring(&p, &r, image_rect, radius);
    info(
        &r,
        &if sub.is_empty() {
            title
        } else {
            format!("{title}, {sub}")
        },
    );

    if play {
        cx.act(Action::Play {
            item: item.clone(),
            from_start: false,
            shuffle: false,
        });
    } else if let Some(say) = said {
        cx.act(say);
    } else if r.clicked() {
        open(ui.ctx(), cx, item, place);
    }
    motion::context_menu(&r).show(|ui| item_menu(ui, cx, item));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn is_round(kind: Kind) -> bool {
    matches!(kind, Kind::MusicArtist | Kind::Person)
}

/// Where the picture of an item is drawn, for the way to its page.
pub struct Artwork {
    rect: Rect,
    radius: f32,
    picture: Option<Picture>,
}

/// The picture of an item in `rect`, or its symbol. `still` is where it rests while `rect` grows
/// under the pointer. It stays empty while the picture is on its way back from the title page.
pub fn artwork(
    p: &Painter,
    cx: &mut Cx,
    item: &Item,
    still: Rect,
    rect: Rect,
    art: Art,
) -> Artwork {
    let radius = if is_round(item.kind) {
        rect.width() / 2.0
    } else {
        14.0
    };
    let image = if art == Art::Wide {
        item.wide()
    } else {
        item.poster()
    };
    let picture = image.clone().map(Picture::Server);
    let away = picture
        .as_ref()
        .is_some_and(|picture| super::cover::card(p.ctx(), still, picture));
    if away {
        p.rect_filled(rect, radius, theme::raised());
    } else if !cx.images.paint(p, cx.client, rect, image.as_ref(), radius) {
        symbol::paint(
            p,
            rect.center(),
            glyph_of(item.kind),
            regular(still.width() * 0.22),
            theme::faint(),
        );
    }
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, Color32::from_white_alpha(14)),
        StrokeKind::Inside,
    );
    Artwork {
        rect,
        radius,
        picture,
    }
}

/// Does what a click on an item does, and lets its picture fly to the page.
pub fn open(ctx: &egui::Context, cx: &mut Cx, item: &Item, from: Artwork) {
    if matches!(item.kind, Kind::Movie | Kind::Series | Kind::Episode)
        && let Some(picture) = from.picture
    {
        let place = super::cover::Place {
            rect: from.rect,
            radius: from.radius,
            picture,
        };
        super::cover::take_off(ctx, place);
    }
    activate(cx, item);
}

/// What a click on an item does.
pub fn activate(cx: &mut Cx, item: &Item) {
    match item.kind {
        Kind::Audio | Kind::TvChannel | Kind::Trailer => {
            cx.act(Action::Play {
                item: item.clone(),
                from_start: false,
                shuffle: false,
            });
        }
        Kind::Photo => cx.act(Action::Photos {
            from: item.clone(),
            slideshow: false,
        }),
        Kind::CollectionFolder | Kind::UserView | Kind::Folder | Kind::PhotoAlbum => {
            match item.collection_type.as_str() {
                "livetv" => cx.go(Route::LiveTv),
                _ => cx.go(Route::Library(item.clone())),
            }
        }
        Kind::Genre | Kind::MusicGenre => cx.go(Route::Genre {
            name: item.name.clone(),
            parent: String::new(),
            music: item.kind == Kind::MusicGenre,
        }),
        _ => cx.go(page_of(item)),
    }
}

/// The page of an item. Gelato has entries for films that aren't out: nothing can be played there,
/// so that leads to where it can be asked for.
pub fn page_of(item: &Item) -> Route {
    match (
        crate::discover::not_yet(item),
        crate::discover::title_of(item),
    ) {
        (Some(_), Some(title)) if item.kind != Kind::Episode => Route::Find {
            title,
            missing: Some(crate::discover::Missing::NotYet),
        },
        _ => Route::Detail(item.clone()),
    }
}

pub fn playable(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::Person
            | Kind::CollectionFolder
            | Kind::UserView
            | Kind::Photo
            | Kind::PhotoAlbum
            | Kind::Book
            | Kind::Genre
            | Kind::Studio
            | Kind::Other
    )
}

pub fn glyph_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Audio | Kind::MusicAlbum | Kind::MusicGenre => icon::MUSIC_NOTES,
        Kind::MusicArtist | Kind::Person => icon::USER,
        Kind::Series | Kind::Season | Kind::Episode => icon::TELEVISION_SIMPLE,
        Kind::Playlist => icon::PLAYLIST,
        Kind::BoxSet => icon::STACK,
        Kind::TvChannel | Kind::Program | Kind::Recording => icon::BROADCAST,
        Kind::Photo | Kind::PhotoAlbum => icon::IMAGE,
        Kind::Folder | Kind::CollectionFolder => icon::FOLDER,
        Kind::Book | Kind::AudioBook => icon::BOOK_OPEN,
        _ => icon::FILM_STRIP,
    }
}

fn badges(p: &Painter, rect: Rect, item: &Item, data: &UserData) {
    let corner = rect.right_top() + vec2(-9.0, 9.0);
    if data.played && !item.is_audio() && item.kind != Kind::MusicAlbum {
        let c = corner + vec2(-10.0, 10.0);
        p.circle_filled(c, 11.0, Color32::from_black_alpha(190));
        symbol::paint(p, c, icon::CHECK, regular(13.0), theme::accent());
    } else if let Some(n) = data.unplayed_item_count.filter(|n| *n > 0) {
        let g = p.layout_no_wrap(n.to_string(), semibold(11.5), theme::on_accent());
        let w = (g.size().x + 12.0).max(22.0);
        let r = Rect::from_min_size(corner - vec2(w, 0.0), vec2(w, 22.0));
        p.rect_filled(r, 11.0, theme::accent());
        p.galley(r.center() - g.size() / 2.0, g, theme::on_accent());
    }
    if data.is_favorite {
        let c = rect.left_top() + vec2(19.0, 19.0);
        p.circle_filled(c, 11.0, Color32::from_black_alpha(190));
        symbol::paint(p, c, icon::HEART, filled(12.0), theme::red());
    }
    if let Some(f) = (Item {
        user_data: data.clone(),
        run_time_ticks: item.run_time_ticks,
        ..Default::default()
    })
    .progress()
    {
        let track = Rect::from_min_max(
            rect.left_bottom() + vec2(10.0, -13.0),
            rect.right_bottom() - vec2(10.0, 9.0),
        );
        p.rect_filled(track, 2.0, Color32::from_black_alpha(170));
        p.rect_filled(track, 2.0, Color32::from_white_alpha(70));
        p.rect_filled(
            Rect::from_min_size(track.min, vec2(track.width() * f, track.height())),
            2.0,
            theme::accent(),
        );
    }
}

/// The round picture at `path` on the server, or the initial until it is there and if there is none.
pub fn avatar(p: &Painter, cx: &mut Cx, rect: Rect, path: Option<String>, name: &str) {
    if let Some((tex, _)) = path.and_then(|path| cx.images.get(cx.client, path)) {
        let uv = crate::images::cover(tex.resolution(), rect);
        let radius = egui::CornerRadius::same((rect.width() / 2.0) as u8);
        p.add(crate::images::textured(rect, radius, &tex, uv, p.opacity()));
    } else {
        initial(p, rect, name);
    }
}

pub fn initial(p: &Painter, rect: Rect, name: &str) {
    p.circle_filled(rect.center(), rect.width() / 2.0, theme::hover());
    let first: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        first,
        semibold(rect.width() * 0.43),
        theme::text(),
    );
}

/// Everybody of a group as pictures with names. Whoever joins while it is shown comes in softly.
pub fn members(ui: &mut Ui, cx: &mut Cx, names: &[String]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for name in names {
            let id = egui::Id::unique(("member", name));
            let t = motion::entrance(ui.ctx(), id, 0.0);
            let text = layout(ui.painter(), name, semibold(13.0), theme::text(), 200.0, 1);
            let size = vec2(text.size().x + 50.0, 34.0);
            let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
            let rect = rect.translate(vec2(0.0, 6.0 * (1.0 - t)));
            let mut p = ui.painter().clone();
            p.multiply_opacity(t);
            p.rect_filled(rect, 17.0, theme::raised());
            let face = Rect::from_center_size(
                pos2(rect.left() + 18.0, rect.center().y),
                Vec2::splat(26.0),
            );
            let path = cx.people.picture_named(name);
            avatar(&p, cx, face, path, name);
            let at = pos2(rect.left() + 38.0, rect.center().y - text.size().y / 2.0);
            p.galley(at, text, theme::text());
            r.widget_info(|| WidgetInfo::labeled(Role::Label, true, name.as_str()));
        }
    });
}

/// The pictures of a group, each a little over the one before. Names are in the tooltip.
pub fn faces(ui: &mut Ui, cx: &mut Cx, names: &[String]) {
    const SIZE: f32 = 28.0;
    const STEP: f32 = 20.0;
    const MOST: usize = 6;
    let shown = names.len().min(MOST);
    let more = names.len() - shown;
    let count = shown + usize::from(more > 0);
    if count == 0 {
        return;
    }
    let width = SIZE + STEP * (count - 1) as f32;
    let (rect, r) = ui.allocate_exact_size(vec2(width, SIZE), Sense::hover());
    for (n, name) in names.iter().take(shown).enumerate() {
        let face = Rect::from_min_size(rect.min + vec2(n as f32 * STEP, 0.0), Vec2::splat(SIZE));
        // A rim in the color behind it keeps neighbors apart.
        (ui.painter()).circle_filled(face.center(), SIZE / 2.0 + 2.0, theme::raised());
        let path = cx.people.picture_named(name);
        avatar(&ui.painter().clone(), cx, face, path, name);
    }
    if more > 0 {
        let at = rect.min + vec2(shown as f32 * STEP + SIZE / 2.0, SIZE / 2.0);
        ui.painter()
            .circle_filled(at, SIZE / 2.0 + 2.0, theme::raised());
        ui.painter().circle_filled(at, SIZE / 2.0, theme::hover());
        let text = format!("+{more}");
        ui.painter().text(
            at,
            egui::Align2::CENTER_CENTER,
            text,
            semibold(12.0),
            theme::text(),
        );
    }
    let all = names.join(", ");
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, all.as_str()));
    r.on_hover_text(all);
}

pub fn item_menu(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    menu_of(ui, cx, item, false);
}

/// `thumbs` for a page that has buttons for "more" and "less like this".
pub fn menu_of(ui: &mut Ui, cx: &mut Cx, item: &Item, thumbs: bool) {
    ui.set_width(250.0);
    ui.spacing_mut().item_spacing.y = 1.0;
    let data = cx.data_of(item);
    let container = !item.is_playable();
    if playable(item.kind) {
        ui.set_width(250.0);
        let resume = data.playback_position_ticks > 0 && !data.played;
        if entry(
            ui,
            icon::PLAY,
            if resume { tr("Resume") } else { tr("Play") },
        ) {
            cx.act(Action::Play {
                item: item.clone(),
                from_start: false,
                shuffle: false,
            });
        }
        if (resume || item.kind == Kind::Series)
            && entry(
                ui,
                icon::ARROW_COUNTER_CLOCKWISE,
                tr("Play from the beginning"),
            )
        {
            cx.act(Action::Play {
                item: item.clone(),
                from_start: true,
                shuffle: false,
            });
        }
        if container && entry(ui, icon::SHUFFLE, tr("Shuffle")) {
            cx.act(Action::Play {
                item: item.clone(),
                from_start: true,
                shuffle: true,
            });
        }
        if cx.playing.is_some() && !item.is_live_channel() {
            if entry(ui, icon::QUEUE, tr("Play next")) {
                cx.act(Action::Enqueue {
                    item: item.clone(),
                    next: true,
                });
            }
            if entry(ui, icon::LIST_PLUS, tr("Add to queue")) {
                cx.act(Action::Enqueue {
                    item: item.clone(),
                    next: false,
                });
            }
        }
        if matches!(
            item.kind,
            Kind::Audio | Kind::MusicAlbum | Kind::MusicArtist
        ) && entry(ui, icon::SPARKLE, tr("Instant mix"))
        {
            cx.act(Action::Mix(item.clone()));
        }
        ui.separator();
    }
    if matches!(item.kind, Kind::Photo | Kind::PhotoAlbum)
        && entry(ui, icon::SLIDESHOW, tr("Slideshow"))
    {
        cx.act(Action::Photos {
            from: item.clone(),
            slideshow: true,
        });
    }
    if cx.unlisting && entry(ui, icon::EYE_SLASH, tr("Remove from this row")) {
        let account = cx.cfg.account_key();
        let position = data.playback_position_ticks;
        crate::unlisted::add(&mut cx.cfg.unlisted, &account, &item.id, position);
        let text = tr("Removed. It comes back when you watch on.");
        cx.act(Action::Toast(text.into()));
    }
    if item.kind == Kind::Book && entry(ui, icon::BOOK_OPEN, tr("Read")) {
        cx.act(Action::Read(item.clone()));
    }
    if !item.is_audio()
        && !matches!(
            item.kind,
            Kind::MusicAlbum
                | Kind::MusicArtist
                | Kind::Person
                | Kind::Playlist
                | Kind::TvChannel
                | Kind::Program
        )
    {
        let text = if data.played {
            tr("Mark as unwatched")
        } else {
            tr("Mark as watched")
        };
        if entry(
            ui,
            if data.played {
                icon::EYE_SLASH
            } else {
                icon::EYE
            },
            text,
        ) {
            cx.act(Action::Played(item.clone(), !data.played));
        }
    }
    if entry(
        ui,
        icon::HEART,
        if data.is_favorite {
            tr("Remove from favorites")
        } else {
            tr("Add to favorites")
        },
    ) {
        cx.act(Action::Favorite(item.clone(), !data.is_favorite));
    }
    if matches!(
        item.kind,
        Kind::Person | Kind::TvChannel | Kind::Program | Kind::Genre
    ) {
        return;
    }
    super::taste::item_menu(ui, cx, item, thumbs);
    if item.kind == Kind::Playlist && entry(ui, icon::PENCIL_SIMPLE, tr("Edit playlist…")) {
        cx.act(Action::Dialog(Dialog::EditPlaylist(item.clone())));
    }
    if playable(item.kind)
        && item.kind != Kind::Playlist
        && entry(ui, icon::PLAYLIST, tr("Add to playlist…"))
    {
        cx.act(Action::Dialog(Dialog::AddToPlaylist(vec![item.clone()])));
    }
    let policy = &cx.me.policy;
    if (policy.is_administrator || policy.enable_collection_management)
        && matches!(item.kind, Kind::Movie | Kind::Series)
        && entry(ui, icon::STACK_PLUS, tr("Add to collection…"))
    {
        cx.act(Action::Dialog(Dialog::AddToCollection(item.clone())));
    }
    if matches!(item.kind, Kind::Movie | Kind::Series | Kind::Episode)
        && cx.cfg.account().is_some_and(|a| a.trakt)
        && entry(ui, icon::STAR, tr("Rate on Trakt…"))
    {
        cx.act(Action::Dialog(Dialog::TraktRating(item.clone())));
    }
    if item.kind == Kind::BoxSet {
        let policy = &cx.me.policy;
        let fill = policy.is_administrator || policy.enable_collection_management;
        // Only administrators may change its details, deleting is a permission of its own.
        let edit = policy.is_administrator || item.can_delete;
        if fill && entry(ui, icon::PLUS, tr("Add titles…")) {
            cx.act(Action::Dialog(Dialog::FillCollection(item.clone())));
        }
        if edit && entry(ui, icon::PENCIL_SIMPLE, tr("Edit collection…")) {
            cx.act(Action::Dialog(Dialog::EditCollection(item.clone())));
        }
    }
    if playable(item.kind) && entry(ui, icon::SCREENCAST, tr("Play on another device…")) {
        cx.act(Action::Dialog(Dialog::Devices(Some(item.clone()))));
    }
    let link = |kind, id: &str, name: &str| Item {
        id: id.to_owned(),
        name: name.to_owned(),
        kind,
        ..Default::default()
    };
    if item.kind == Kind::Episode
        && !item.series_id.is_empty()
        && entry(ui, icon::TELEVISION_SIMPLE, tr("Go to series"))
    {
        cx.go(Route::Detail(link(
            Kind::Series,
            &item.series_id,
            &item.series_name,
        )));
    }
    if item.kind == Kind::Audio
        && !item.album_id.is_empty()
        && entry(ui, icon::VINYL_RECORD, tr("Go to album"))
    {
        cx.go(Route::Detail(link(
            Kind::MusicAlbum,
            &item.album_id,
            &item.album,
        )));
    }
    if let Some(a) = item.artist_items.first().or(item.album_artists.first())
        && matches!(item.kind, Kind::Audio | Kind::MusicAlbum)
        && entry(ui, icon::USER, tr("Go to artist"))
    {
        cx.go(Route::Detail(link(Kind::MusicArtist, &a.id, &a.name)));
    }
}

// --- Collections of cards ---

/// Horizontally scrolling row with a title and arrow buttons.
pub fn carousel(
    ui: &mut Ui,
    cx: &mut Cx,
    title: &str,
    items: &[impl std::borrow::Borrow<Item>],
    art: Art,
) {
    if items.is_empty() {
        return;
    }
    let width = art.width();
    shelf(
        ui,
        title,
        width * art.ratio() + LABEL_HEIGHT,
        width,
        items.len(),
        |ui, i| {
            // Items may appear in several rows and even twice in one.
            ui.push_id(i, |ui| card(ui, cx, items[i].borrow(), width, art));
        },
    );
}

/// A titled horizontal scroller for any fixed-size content.
pub fn shelf(
    ui: &mut Ui,
    title: &str,
    height: f32,
    width: f32,
    count: usize,
    mut add: impl FnMut(&mut Ui, usize),
) {
    const GAP: f32 = 16.0;
    let id = ui.scope_id().with(("shelf", title));
    let view = ui.available_width();
    let content = theme::MARGIN * 2.0 + count as f32 * (width + GAP) - GAP;
    let max = (content - view).max(0.0);
    let page = ((view - theme::MARGIN) / (width + GAP)).floor().max(1.0) * (width + GAP);
    let (mut target, mut offset) = ui
        .data(|d| d.get_temp::<(Option<f32>, f32)>(id))
        .unwrap_or_default();

    let area = ui.max_rect();
    ui.horizontal(|ui| {
        ui.add_space(theme::MARGIN);
        heading(ui, title);
        if max > 0.0 && !super::TOUCH {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(theme::MARGIN - 8.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                let from = target.unwrap_or(offset);
                ui.add_enabled_ui(from < max - 1.0, |ui| {
                    if round(
                        ui,
                        icon::CARET_RIGHT,
                        &tr_with("{title}: next", &[("title", &title)]),
                        32.0,
                        false,
                    )
                    .clicked()
                    {
                        target = Some((from + page).min(max));
                    }
                });
                ui.add_enabled_ui(from > 1.0, |ui| {
                    if round(
                        ui,
                        icon::CARET_LEFT,
                        &tr_with("{title}: previous", &[("title", &title)]),
                        32.0,
                        false,
                    )
                    .clicked()
                    {
                        target = Some((from - page).max(0.0));
                    }
                });
            });
        }
    });
    let mut scroll = ScrollArea::horizontal()
        .id_salt(id)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .max_width(view);
    if let Some(t) = target {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        offset += (t - offset) * (1.0 - (-14.0 * dt).exp());
        if (t - offset).abs() < 0.8 {
            offset = t;
            target = None;
        }
        scroll = scroll.horizontal_scroll_offset(offset);
        ui.ctx().request_repaint();
    }
    // Leave room for the hover zoom above and below.
    let out = scroll.show(ui, |ui| {
        ui.set_min_height(height + 8.0);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
            ui.add_space(theme::MARGIN);
            // Only build what is near the viewport.
            let first = ((offset - theme::MARGIN) / (width + GAP) - 1.0).max(0.0) as usize;
            let last = (((offset + view) / (width + GAP)) as usize + 2).min(count);
            let first = first.min(last);
            if first > 0 {
                ui.add_space(first as f32 * (width + GAP) - GAP);
            }
            for i in first..last {
                ui.allocate_ui_with_layout(
                    vec2(width, height),
                    Layout::top_down(Align::Min),
                    |ui| add(ui, i),
                );
            }
            ui.add_space((count - last) as f32 * (width + GAP) + theme::MARGIN);
        });
    });
    super::touch::row(ui, &out);
    ui.data_mut(|d| d.insert_temp(id, (target, out.state.clamped_offset().x)));
    // Fade the edges so that cards don't end abruptly.
    if max > 0.0 {
        let r = out.inner_rect;
        for (x, right) in [(area.left(), false), (area.left() + view - 36.0, true)] {
            let fade = Rect::from_min_size(pos2(x, r.top()), vec2(36.0, r.height()));
            let colors = if right {
                [Color32::TRANSPARENT, theme::bg()]
            } else {
                [theme::bg(), Color32::TRANSPARENT]
            };
            ui.painter().add(Shape::gradient_rect(
                fade,
                egui::Direction::LeftToRight,
                colors,
            ));
        }
    }
    ui.add_space(14.0);
}

/// Card size that fills the available width evenly.
pub fn grid_layout(available: f32, art: Art) -> (usize, f32) {
    const GAP: f32 = 18.0;
    let columns = ((available + GAP) / (art.width() + GAP)).floor().max(2.0) as usize;
    (
        columns,
        (available - GAP * (columns - 1) as f32) / columns as f32,
    )
}

/// Virtualized grid inside a vertical scroll area. `on_missing` gets indices that aren't loaded.
pub fn grid<'i>(
    ui: &mut Ui,
    cx: &mut Cx,
    count: usize,
    art: Art,
    get: impl Fn(usize) -> Option<&'i Item>,
    mut on_missing: impl FnMut(usize),
) {
    let (columns, width) = grid_layout(ui.available_width(), art);
    let row = width * art.ratio() + LABEL_HEIGHT + 14.0;
    let rows = count.div_ceil(columns);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), rows as f32 * row),
        Sense::hover(),
    );
    let clip = ui.clip_rect();
    let first = ((clip.top() - rect.top()) / row).floor().max(0.0) as usize;
    let last = (((clip.bottom() - rect.top()) / row).ceil().max(0.0) as usize + 1).min(rows);
    for r in first..last {
        for c in 0..columns {
            let i = r * columns + c;
            if i >= count {
                break;
            }
            let min = rect.min + vec2(c as f32 * (width + 18.0), r as f32 * row);
            let cell = Rect::from_min_size(min, vec2(width, row - 14.0));
            if let Some(item) = get(i) {
                let mut child = ui.new_child(UiBuilder::new().id_salt(("cell", i)).max_rect(cell));
                card(&mut child, cx, item, width, art);
            } else {
                on_missing(i);
                let art_rect = Rect::from_min_size(min, vec2(width, width * art.ratio()));
                ui.painter().rect_filled(art_rect, 14.0, theme::surface());
            }
        }
    }
}

/// Track or episode in a list. Returns the row's response for clicks.
pub struct Row<'a> {
    pub item: &'a Item,
    pub number: String,
    pub sub: String,
    pub art: bool,
    pub active: bool,
}

impl Row<'_> {
    pub fn show(self, ui: &mut Ui, cx: &mut Cx) -> Response {
        let h = if self.art { 58.0 } else { 48.0 };
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        if !ui.is_rect_visible(rect) {
            return r;
        }
        let p = ui.painter().clone();
        let lit = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus());
        let fill = theme::surface().lerp_to_gamma(theme::raised(), 0.7);
        p.rect_filled(rect, 12.0, alpha(fill, lit));
        let color = if self.active {
            theme::green()
        } else {
            theme::text()
        };
        let mut x = rect.left() + 14.0;
        let y = rect.center().y;
        let glyph = if r.hovered() {
            icon::PLAY
        } else {
            self.number.as_str()
        };
        let c = pos2(x + 14.0, y);
        if self.active && !r.hovered() {
            equalizer(&p, c, theme::green(), true);
        } else {
            let font = if r.hovered() {
                filled(15.0)
            } else {
                regular(13.5)
            };
            symbol::paint(
                &p,
                c,
                glyph,
                font,
                if r.hovered() {
                    theme::text()
                } else {
                    theme::muted()
                },
            );
        }
        x += 40.0;
        if self.art {
            let art = Rect::from_min_size(pos2(x, y - 21.0), Vec2::splat(42.0));
            cx.images
                .paint(&p, cx.client, art, self.item.poster().as_ref(), 7.0);
            x += 56.0;
        }
        let right = rect.right() - 14.0;
        let time = if self.item.run_time_ticks > 0 {
            clock(self.item.runtime())
        } else {
            String::new()
        };
        p.text(
            pos2(right, y),
            egui::Align2::RIGHT_CENTER,
            time,
            regular(13.0),
            theme::muted(),
        );
        if cx.data_of(self.item).is_favorite {
            symbol::paint(
                &p,
                pos2(right - 62.0, y),
                icon::HEART,
                filled(14.0),
                theme::red(),
            );
        }
        let w = right - 84.0 - x;
        if self.sub.is_empty() {
            line(
                &p,
                pos2(x, y - 9.0),
                &self.item.name,
                semibold(14.0),
                color,
                w,
            );
        } else {
            line(
                &p,
                pos2(x, y - 19.0),
                &self.item.name,
                semibold(14.0),
                color,
                w,
            );
            line(
                &p,
                pos2(x, y + 1.0),
                &self.sub,
                regular(12.5),
                theme::muted(),
                w,
            );
        }
        focus_ring(&p, &r, rect.shrink(3.0), 10.0);
        info(&r, &format!("{} {}", self.item.name, self.sub));
        motion::context_menu(&r).show(|ui| item_menu(ui, cx, self.item));
        r.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// Little animated bars: "this is playing".
pub fn equalizer(p: &Painter, center: Pos2, color: Color32, moving: bool) {
    // Not worth a single frame while the user looks at another window.
    let moving = moving && p.ctx().input(|i| i.focused);
    let time = p.ctx().input(|i| i.time) as f32;
    for i in 0..4 {
        let phase = i as f32 * 1.7;
        let k = if moving {
            0.35 + 0.65 * ((time * (5.0 + i as f32) + phase).sin() * 0.5 + 0.5)
        } else {
            0.25
        };
        let h = 14.0 * k;
        let x = center.x - 7.5 + i as f32 * 5.0;
        p.rect_filled(
            Rect::from_center_size(pos2(x, center.y), vec2(3.0, h)),
            1.5,
            color,
        );
    }
    if moving {
        p.ctx()
            .request_repaint_after(std::time::Duration::from_millis(66));
    }
}

/// Slider for seeking and volume. Returns the hovered/dragged fraction and whether it was released.
pub struct Bar {
    pub response: Response,
    pub pointer: Option<f32>,
    pub rect: Rect,
}

pub fn bar(ui: &mut Ui, width: f32, value: f32, secondary: f32, label: &str) -> Bar {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click_and_drag());
    let active = r.hovered() || r.dragged() || r.has_focus();
    let t = ui.ctx().animate_bool(r.id, active);
    let h = egui::lerp(4.0..=7.0, t);
    let track = Rect::from_center_size(rect.center(), vec2(width, h));
    let pointer = r
        .interact_pointer_pos()
        .or(r.hover_pos())
        .map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0));
    let value = if r.dragged() {
        pointer.unwrap_or(value)
    } else {
        value
    }
    .clamp(0.0, 1.0);
    let part = |f: f32| Rect::from_min_size(track.min, vec2(track.width() * f.clamp(0.0, 1.0), h));
    let p = ui.painter();
    let radius = CornerRadius::same((h / 2.0) as u8);
    p.rect_filled(track, radius, Color32::from_white_alpha(46));
    if secondary > 0.0 {
        p.rect_filled(part(secondary), radius, Color32::from_white_alpha(60));
    }
    p.rect_filled(part(value), radius, theme::accent());
    if t > 0.0 {
        p.circle_filled(
            pos2(track.left() + track.width() * value, track.center().y),
            7.5 * t,
            Color32::WHITE,
        );
    }
    r.widget_info(|| WidgetInfo::slider(true, f64::from(value), label));
    Bar {
        response: r.on_hover_cursor(CursorIcon::PointingHand),
        pointer,
        rect: track,
    }
}

/// A setting on a scale, in the look of [`bar`] with its value beside it. Arrow keys move it by
/// one step.
pub fn slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    text: impl Fn(f32) -> String,
) {
    let (min, max) = (*range.start(), *range.end());
    let part = |v: f32| (v - min) / (max - min);
    ui.horizontal(|ui| {
        let b = bar(ui, 160.0, part(*value), 0.0, label);
        let r = &b.response;
        let mut wanted = *value;
        if (r.dragged() || r.clicked())
            && let Some(f) = b.pointer
        {
            wanted = min + f * (max - min);
        }
        if r.clicked() || r.drag_started() {
            r.request_focus();
            // Keys are only kept from moving the focus once a frame saw it.
            ui.ctx().request_repaint();
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                let filter = egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                };
                m.set_focus_lock_filter(r.id, filter);
            });
            ui.input(|i| {
                wanted += step
                    * (i.num_presses(egui::Key::ArrowRight) as f32
                        - i.num_presses(egui::Key::ArrowLeft) as f32);
            });
        }
        *value = (min + ((wanted - min) / step).round() * step).clamp(min, max);
        let (text, font) = (text(*value), semibold(13.0));
        let g = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), theme::text());
        let (rect, _) = ui.allocate_exact_size(vec2(g.size().x.max(44.0), 20.0), Sense::hover());
        let at = pos2(rect.center().x - g.size().x / 2.0, rect.center().y);
        motion::odometer(ui.painter(), r.id, at, &text, font, theme::text(), false);
    });
}

/// Labels that may shrink never push other widgets out of the window.
pub fn wrapped(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    let plain = |ui: &mut Ui, font| {
        ui.add(
            egui::Label::new(RichText::new(text).font(font).color(color))
                .wrap_mode(TextWrapMode::Wrap),
        );
    };
    let Some(silly) = stupid::explain(text) else {
        return plain(ui, font);
    };
    let open = plain_shown(ui.ctx(), text, &silly);
    if open {
        plain(ui, font.clone());
    }
    let label = egui::Label::new(RichText::new(&silly.text).font(font).color(SILLY))
        .wrap_mode(TextWrapMode::Wrap);
    if silly.serious {
        ui.add(label);
        return;
    }
    // Reachable with the keyboard as well: Tab, then Enter.
    let mut r = ui
        .add(label.sense(Sense::click()))
        .on_hover_cursor(CursorIcon::PointingHand);
    if !open {
        r = r.on_hover_text(text);
    }
    if r.has_focus() {
        focus_ring(ui.painter(), &r, r.rect.expand(3.0), 6.0);
    }
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("plain", text)), !open));
    }
}

/// Without what Stupid Mode adds.
pub fn wrapped_plain(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    ui.add(
        egui::Label::new(RichText::new(text).font(font).color(color)).wrap_mode(TextWrapMode::Wrap),
    );
}

/// The color of what Stupid Mode says.
pub const SILLY: Color32 = Color32::from_rgb(255, 214, 140);

/// Whether the plain text stands above the silly one.
pub fn plain_shown(ctx: &egui::Context, text: &str, silly: &stupid::Silly) -> bool {
    silly.serious || ctx.data(|d| d.get_temp(egui::Id::unique(("plain", text)))) == Some(true)
}

/// Large page title below the island.
pub fn page_title(ui: &mut Ui, text: &str) {
    if cute::on() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text).font(display(34.0)));
            let (rect, _) = ui.allocate_exact_size(vec2(58.0, 36.0), Sense::hover());
            let at = rect.left_center();
            cute::paw(
                ui.painter(),
                at + vec2(12.0, 2.0),
                22.0,
                theme::accent(),
                -0.3,
            );
            cute::heart(ui.painter(), at + vec2(38.0, -6.0), 13.0, theme::lilac());
        });
    } else {
        ui.label(RichText::new(text).font(display(34.0)));
    }
}

/// The title of pages that follow each other in the same place, such as the libraries: one title
/// turns into the next, and the number of things rolls up once it is known. Until then there is
/// none, never that of the page before.
pub fn page_head(ui: &mut Ui, id: &str, title: &str, count: Option<usize>) {
    const TIME: f32 = 0.3;
    let id = Id::unique(("page-head", id));
    let extra = if cute::on() { 62.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    // Not clipped to the line: what moves out of it fades instead of being cut.
    let p = ui.painter().clone();
    let number = count.map(|n| n.to_string()).unwrap_or_default();
    let digits = p.layout_no_wrap(number.clone(), semibold(17.0), theme::muted());
    // A long title makes room for the number.
    let room = (rect.width() - extra - 24.0 - digits.size().x.max(40.0)).max(80.0);
    let width = layout(&p, title, display(34.0), theme::text(), room, 1)
        .size()
        .x;
    let at = rect.left_center();
    motion::morph_wide(&p, id, at, title, display(34.0), theme::text(), room, TIME);
    let end = motion::spring(ui.ctx(), id.with("end"), width);
    let mut x = rect.left() + end + 14.0;
    if extra > 0.0 {
        cute::paw(&p, pos2(x, at.y + 2.0), 22.0, theme::accent(), -0.3);
        cute::heart(&p, pos2(x + 26.0, at.y - 6.0), 13.0, theme::lilac());
        x += extra - 14.0;
    }
    let at = pos2(x, at.y + 5.0);
    motion::odometer(&p, id, at, &number, semibold(17.0), theme::muted(), true);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{title} {number}").trim()));
}

/// Space the mini player takes at the bottom of the window.
pub fn set_covered(ctx: &egui::Context, height: f32) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("covered-bottom"), height));
}

/// How far up from the bottom something has to keep on a phone, whose dock lies there.
pub fn above_dock(ctx: &egui::Context) -> f32 {
    if !super::TOUCH {
        return 0.0;
    }
    ctx.data(|d| d.get_temp(Id::unique("covered-bottom")))
        .unwrap_or(0.0)
}

/// Closes a scrolling page so that its last row can be moved clear of the mini player.
pub fn page_end(ui: &mut Ui) {
    let covered = ui
        .data(|d| d.get_temp(Id::unique("covered-bottom")))
        .unwrap_or(0.0_f32);
    // On a phone `covered` is all of what lies over the end of a page.
    let room = if super::TOUCH { 20.0 } else { 54.0 };
    ui.add_space(room + covered);
}

/// Scrollable page body with margins. All simple pages use this.
pub fn page(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    let scrolled = ScrollArea::vertical()
        .id_salt(Id::unique(&id))
        .auto_shrink(false)
        .show(ui, |ui| {
            let margin = egui::Margin {
                left: theme::MARGIN as i8,
                right: theme::MARGIN as i8,
                top: theme::top() as i8,
                bottom: 0,
            };
            egui::Frame::NONE.inner_margin(margin).show(ui, add);
            page_end(ui);
        });
    super::touch::page(ui, &scrolled);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time() {
        assert_eq!(clock(59.9), "0:59");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(-3.0), "0:00");
        assert_eq!(runtime(5400.0), "1h 30m");
        assert_eq!(runtime(1500.0), "25m");
    }

    /// Every text to be seen after `frames` frames of a page head, digits put together.
    fn head(
        ctx: &egui::Context,
        from: usize,
        frames: usize,
        title: &str,
        count: Option<usize>,
    ) -> Vec<String> {
        let mut out = Vec::<String>::new();
        for n in from..from + frames {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 200.0))),
                time: Some(n as f64 / 60.0),
                ..Default::default()
            };
            let mut shown = ctx.run_ui(input, |ui| page_head(ui, "library", title, count));
            shown.textures_delta.clear();
            out.clear();
            let mut digits = false;
            for s in &shown.shapes {
                let Shape::Text(t) = &s.shape else { continue };
                let section = t.galley.job.sections.first();
                if section.is_some_and(|s| s.format.color.a() == 0) {
                    continue;
                }
                let text = t.galley.text();
                let digit = text.len() == 1 && text.starts_with(|c: char| c.is_ascii_digit());
                match out.last_mut() {
                    Some(last) if digit && digits => last.push_str(text),
                    _ if !text.is_empty() => out.push(text.to_owned()),
                    _ => {}
                }
                digits = digit;
            }
        }
        out
    }

    #[test]
    fn a_library_never_shows_the_number_of_the_one_before() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        head(&ctx, 0, 60, "Movies", None);
        let settled = head(&ctx, 60, 90, "Movies", Some(137));
        assert_eq!(settled, ["Movies", "137"]);
        // The next one is loading: the old title and its number leave together.
        let changing = head(&ctx, 150, 4, "Music", None);
        assert!(changing.contains(&"Movies".into()) && changing.contains(&"Music".into()));
        assert_eq!(head(&ctx, 154, 40, "Music", None), ["Music"]);
        // The new number comes by itself, without a digit of the old one.
        let rolling = head(&ctx, 194, 6, "Music", Some(48)).join(" ");
        assert!(rolling.contains('4') && !rolling.contains('7'), "{rolling}");
        assert_eq!(head(&ctx, 200, 87, "Music", Some(48)), ["Music", "48"]);
        // A long title leaves room for its number.
        let long = "A library with a name that is much too long for the window ".repeat(3);
        let long = head(&ctx, 287, 90, &long, Some(5));
        assert_eq!(long.last().map(String::as_str), Some("5"));
    }

    #[test]
    fn grid_fills_width() {
        for w in [500.0, 1000.0, 2400.0] {
            let (n, size) = grid_layout(w, Art::Poster);
            assert!((n as f32 * size + (n - 1) as f32 * 18.0 - w).abs() < 0.01);
            assert!(size >= Art::Poster.width() * 0.99);
        }
    }
}
