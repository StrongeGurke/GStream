//! Photos, comics and books, shown over everything else.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, Event, Key, Modifiers, PointerButton, Rect,
    RichText, ScrollArea, Sense, TextFormat, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
    pos2, text::LayoutJob, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, Kind};
use gstream_api::{Client, Error, ItemQuery};

use super::motion;
use super::symbol;
use super::widgets::{self as w, chip, pill, round};
use crate::book::{self, Block, Book, Paged, Span};
use crate::config::{Paper, Reader};
use crate::cx::{Action, Cx};
use crate::i18n::{tr, tr_with};
use crate::images::{decode, textured};
use crate::task::{Load, Rt};
use crate::theme::{self, ease_out, regular, semibold};

/// Controls hide after this many seconds without the mouse.
const REST: f64 = 2.5;
/// Widest page when filling the width.
const PAGE: f32 = 1100.0;
const ALL: Rect = Rect {
    min: pos2(0.0, 0.0),
    max: pos2(1.0, 1.0),
};

pub struct Viewer {
    content: Content,
    opened: Option<f64>,
    moved: f64,
    closing: bool,
}

enum Content {
    Photos(Photos),
    Book(Box<Reading>),
}

struct Photos {
    items: Vec<Item>,
    /// The rest of the album.
    all: Load<Vec<Item>>,
    index: usize,
    /// What was shown before, for the cross-fade.
    before: Option<usize>,
    since: f64,
    slideshow: bool,
    zoom: f32,
    pan: Vec2,
}

struct Reading {
    item: Item,
    /// Position the server knew.
    start: i64,
    load: Load<Result<Book, String>>,
    /// Page of a comic, chapter of a book.
    at: usize,
    /// How far into the chapter.
    inside: f32,
    /// Go there once the content is laid out and its height is known, first as part of the
    /// chapter, then in points.
    jump: Option<f32>,
    scroll: Option<f32>,
    saved: i64,
    saved_at: f64,
    turned: (f64, f32),
    zoom: f32,
    pan: Vec2,
    /// Width in pixels in which pages are drawn, the one wanted, and since when.
    sharp: (u32, u32, f64),
    pages: Pages,
    contents: bool,
}

/// Unpacked pictures of the pages around the current one.
struct Pages {
    textures: HashMap<String, Option<TextureHandle>>,
    tx: Sender<(String, Option<ColorImage>)>,
    rx: Receiver<(String, Option<ColorImage>)>,
}

impl Default for Pages {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            textures: HashMap::new(),
            tx,
            rx,
        }
    }
}

impl Pages {
    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok((key, image)) = self.rx.try_recv() {
            if let Some(slot) = self.textures.get_mut(&key) {
                *slot = image.map(|i| ctx.load_texture("page", i, TextureOptions::LINEAR));
            }
        }
    }

    fn want(
        &mut self,
        rt: &Rt,
        key: &str,
        unpack: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
    ) {
        if self.textures.contains_key(key) {
            return;
        }
        self.textures.insert(key.to_owned(), None);
        let (tx, key, ctx) = (self.tx.clone(), key.to_owned(), rt.ctx.clone());
        rt.spawn(async move {
            let image = tokio::task::spawn_blocking(move || decode(&unpack()?))
                .await
                .ok()
                .flatten();
            let _ = tx.send((key, image));
            ctx.request_repaint();
        });
    }

    /// The page in whatever size there is.
    fn any(&self, n: usize) -> Option<&TextureHandle> {
        let start = format!("{n}@");
        self.textures
            .iter()
            .find_map(|(k, t)| t.as_ref().filter(|_| k.starts_with(&start)))
    }

    fn get(&self, key: &str) -> Option<&TextureHandle> {
        self.textures.get(key)?.as_ref()
    }
}

/// What the keys of all viewers have in common.
struct Keys {
    next: bool,
    previous: bool,
    first: bool,
    last: bool,
    space: bool,
}

impl Viewer {
    /// Starts with a photo or everything in a folder.
    pub fn photos(from: Item, slideshow: bool, client: &Client, rt: &Rt) -> Self {
        let c = client.clone();
        let one = from.kind == Kind::Photo;
        let seed = from.clone();
        let all = rt.fetch(async move {
            let mut parent = if one { from.parent_id } else { from.id.clone() };
            if parent.is_empty() {
                parent = c.item(&from.id).await?.parent_id;
            }
            let q = ItemQuery {
                parent,
                kinds: "Photo",
                recursive: !one,
                limit: 3000,
                ..Default::default()
            };
            Ok(c.items(&q).await?.items)
        });
        Self::new(Content::Photos(Photos {
            items: if one { vec![seed] } else { Vec::new() },
            all,
            index: 0,
            before: None,
            since: 0.0,
            slideshow,
            zoom: 1.0,
            pan: Vec2::ZERO,
        }))
    }

    pub fn book(item: Item, client: &Client, rt: &Rt) -> Self {
        let (c, id) = (client.clone(), item.id.clone());
        let load = rt.fetch(async move {
            let data = c.download(&id, book::MAX_FILE).await?;
            tokio::task::spawn_blocking(move || Book::open(data))
                .await
                .map_err(|_| Error::Decode("book".into()))
        });
        let start = item.user_data.playback_position_ticks;
        Self::new(Content::Book(Box::new(Reading {
            item,
            start,
            load,
            at: 0,
            inside: 0.0,
            jump: None,
            scroll: None,
            saved: start,
            saved_at: 0.0,
            turned: (0.0, 0.0),
            zoom: 1.0,
            pan: Vec2::ZERO,
            sharp: (0, 0, 0.0),
            pages: Pages::default(),
            contents: false,
        })))
    }

    fn new(content: Content) -> Self {
        Self {
            content,
            opened: None,
            moved: 0.0,
            closing: false,
        }
    }

    /// Returns false once it is closed.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        let now = ui.input(|i| i.time);
        let opened = *self.opened.get_or_insert(now);
        if self.moved == 0.0 {
            self.moved = now;
        }
        let popup = egui::Popup::is_any_open(ui.ctx());
        let length = f64::from(motion::secs(0.22)).max(0.001);
        let mut t = ((now - opened) / length).clamp(0.0, 1.0) as f32;
        if self.closing {
            t = 1.0 - t;
            if t <= 0.0 {
                return false;
            }
        }
        if now - opened < length {
            ui.ctx().request_repaint();
        }
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme::bg());
        ui.multiply_opacity(ease_out(t));
        // Swallows clicks, nothing behind may react.
        ui.interact(rect, ui.scope_id().with("viewer"), Sense::click_and_drag());

        let moving = ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_down());
        if moving || popup || ui.memory(|m| m.focused().is_some()) {
            self.moved = now;
        }
        let rest = self.moved + REST - now;
        let bars = ui.ctx().animate_bool_with_time(
            ui.scope_id().with("bars"),
            rest > 0.0,
            motion::secs(0.25),
        );
        if rest > 0.0 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(rest + 0.01));
        } else if ui.rect_contains_pointer(rect) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }

        let mut close = false;
        let mut keys = Keys {
            next: false,
            previous: false,
            first: false,
            last: false,
            space: false,
        };
        if !popup {
            let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            keys = Keys {
                next: hit(Key::ArrowRight) || hit(Key::PageDown),
                previous: hit(Key::ArrowLeft) || hit(Key::PageUp),
                first: hit(Key::Home),
                last: hit(Key::End),
                space: hit(Key::Space),
            };
            if hit(Key::F11) || hit(Key::F) {
                cx.act(Action::ToggleFullscreen);
            }
            close = hit(Key::Escape)
                || hit(Key::Backspace)
                || ui.input(|i| i.pointer.button_pressed(PointerButton::Extra1));
        }
        match &mut self.content {
            Content::Photos(p) => close |= p.show(ui, cx, rect, bars, &keys),
            Content::Book(r) => close |= r.show(ui, cx, rect, bars, &keys),
        }
        if close && !self.closing {
            if let Content::Book(r) = &mut self.content {
                r.save(cx, now, true);
            }
            self.closing = true;
            self.opened = Some(now);
            ui.ctx().request_repaint();
        }
        true
    }
}

/// Title and buttons above the content. Returns whether to close.
fn top_bar(
    ui: &mut Ui,
    rect: Rect,
    show: f32,
    title: &str,
    sub: &str,
    add: impl FnOnce(&mut Ui),
) -> bool {
    if show <= 0.0 {
        return false;
    }
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 72.0));
    let mut ui = ui.new_child(
        UiBuilder::new()
            .id_salt("top")
            .max_rect(bar.shrink2(vec2(18.0, 14.0)))
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    ui.multiply_opacity(show);
    ui.painter().add(egui::Shape::gradient_rect(
        bar,
        egui::Direction::TopDown,
        [Color32::from_black_alpha(200), Color32::TRANSPARENT],
    ));
    let close = knob(&mut ui, icon::X, tr("Close"), 40.0, false).clicked();
    let text = pos2(ui.cursor().left() + 14.0, bar.center().y);
    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui);
        let width = (ui.cursor().right() - text.x - 16.0).max(40.0);
        w::line(
            ui.painter(),
            text - vec2(0.0, 19.0),
            title,
            semibold(15.0),
            Color32::WHITE,
            width,
        );
        w::line(
            ui.painter(),
            text + vec2(0.0, 2.0),
            sub,
            regular(12.5),
            Color32::from_gray(190),
            width,
        );
    });
    close
}

/// A round button that stays visible on bright pages.
fn knob(ui: &mut Ui, glyph: &str, tip: &str, size: f32, on: bool) -> egui::Response {
    let under = ui.painter().add(egui::Shape::Noop);
    let r = round(ui, glyph, tip, size, on);
    let circle =
        egui::Shape::circle_filled(r.rect.center(), size / 2.0, Color32::from_black_alpha(150));
    ui.painter().set(under, circle);
    r
}

/// Large arrows at the sides, for the mouse.
fn sides(ui: &mut Ui, rect: Rect, show: f32, left: bool, right: bool) -> (bool, bool) {
    let mut side = |salt: &str, x: f32, glyph: &str, tip: &str, on: bool| {
        if show <= 0.0 || !on {
            return false;
        }
        let area = Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(48.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(area));
        ui.multiply_opacity(show);
        knob(&mut ui, glyph, tip, 48.0, false).clicked()
    };
    (
        side(
            "left",
            rect.left() + 44.0,
            icon::CARET_LEFT,
            tr("Previous"),
            left,
        ),
        side(
            "right",
            rect.right() - 44.0,
            icon::CARET_RIGHT,
            tr("Next"),
            right,
        ),
    )
}

fn fit(size: [usize; 2], area: Rect) -> Vec2 {
    let size = vec2(size[0].max(1) as f32, size[1].max(1) as f32);
    size * (area.width() / size.x).min(area.height() / size.y)
}

// --- Photos ---

impl Photos {
    fn go(&mut self, index: usize, now: f64) {
        if index != self.index && index < self.items.len() {
            self.before = Some(self.index);
            self.index = index;
            self.since = now;
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx, rect: Rect, bars: f32, keys: &Keys) -> bool {
        let now = ui.input(|i| i.time);
        if self.since == 0.0 {
            self.since = now;
        }
        if let Some(Ok(all)) = self.all.take()
            && !all.is_empty()
        {
            let shown = self.items.get(self.index).map(|i| &i.id);
            let index = all.iter().position(|i| Some(&i.id) == shown);
            if index.is_some() || shown.is_none() {
                self.index = index.unwrap_or(0);
                self.items = all;
            }
        }
        let Some(item) = self.items.get(self.index).cloned() else {
            let text = if self.all.is_pending() {
                w::spin(ui.painter(), rect.center(), 16.0, theme::text());
                tr("Loading…")
            } else {
                tr("No photos here")
            };
            return top_bar(ui, rect, 1.0, text, "", |_| {});
        };
        let last = self.items.len() - 1;
        let r = ui.interact(rect, ui.scope_id().with("photo"), Sense::click_and_drag());

        // Wheel and pinch zoom around the pointer, dragging moves.
        let (scroll, pinch, pointer) = ui.input(|i| {
            (
                i.smooth_scroll_delta().y,
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        let old = self.zoom;
        let mut zoom = old * pinch * (scroll * 0.004).exp();
        if r.double_clicked() {
            zoom = if old > 1.01 { 1.0 } else { 2.5 };
        }
        self.zoom = zoom.clamp(1.0, 12.0);
        if self.zoom != old
            && let Some(p) = pointer
        {
            let from = p - rect.center();
            self.pan = from - (from - self.pan) * (self.zoom / old);
        }
        if r.dragged() {
            self.pan += r.drag_delta();
        }

        let sharp = if self.zoom > 1.3 { 3840 } else { 1920 };
        let find = |cx: &mut Cx, item: &Item, width: u32| {
            let image = item.poster()?;
            cx.images.get(cx.client, image.path(width))
        };
        let small = find(cx, &item, 1920);
        let tex = if sharp > 1920 {
            find(cx, &item, sharp).or(small)
        } else {
            small
        };
        // The timer starts when the photo is visible.
        let appeared = tex.as_ref().map_or(now, |(_, at)| at.max(self.since));
        let fade = f64::from(motion::secs(if self.slideshow { 0.7 } else { 0.25 })).max(0.001);
        let t = ((now - appeared) / fade).clamp(0.0, 1.0) as f32;
        if t < 1.0 && tex.is_some() {
            ui.ctx().request_repaint();
        }
        let p = ui.painter_at(rect);
        if t < 1.0
            && let Some((old, _)) = self
                .before
                .and_then(|b| self.items.get(b))
                .and_then(|i| find(cx, i, 1920))
        {
            let area = Rect::from_center_size(rect.center(), fit(old.resolution(), rect));
            p.add(textured(area, CornerRadius::ZERO, &old, ALL, 1.0 - t));
        }
        if let Some((tex, _)) = &tex {
            let size = fit(tex.resolution(), rect) * self.zoom;
            let room = ((size - rect.size()) / 2.0).max(Vec2::ZERO);
            self.pan = self.pan.clamp(-room, room);
            let area = Rect::from_center_size(rect.center() + self.pan, size);
            p.add(textured(area, CornerRadius::ZERO, tex, ALL, ease_out(t)));
        } else {
            w::spin(&p, rect.center(), 16.0, theme::text());
        }
        // The neighbors are ready when somebody turns the page.
        for i in [self.index + 1, self.index.wrapping_sub(1)] {
            if tex.is_some()
                && let Some(i) = self.items.get(i)
            {
                find(cx, i, 1920);
            }
        }

        let (mut previous, mut next) = sides(ui, rect, bars, self.index > 0, self.index < last);
        previous |= keys.previous;
        next |= keys.next;
        if keys.space && last > 0 {
            self.slideshow = !self.slideshow;
            self.since = now;
        }
        if self.slideshow {
            let left = appeared + f64::from(cx.cfg.slide.max(2)) - now;
            if self.zoom > 1.0 {
                self.since = now;
            } else if tex.is_some() && left <= 0.0 {
                let index = if self.index == last {
                    0
                } else {
                    self.index + 1
                };
                self.go(index, now);
                ui.ctx().request_repaint();
            } else if tex.is_some() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.01)));
            }
        }
        if previous {
            self.go(self.index.saturating_sub(1), now);
        } else if next {
            self.go((self.index + 1).min(last), now);
        } else if keys.first {
            self.go(0, now);
        } else if keys.last {
            self.go(last, now);
        }

        let mut facts = vec![tr_with(
            "{index} of {last}",
            &[("index", &(self.index + 1)), ("last", &(last + 1))],
        )];
        facts.extend(
            item.width
                .zip(item.height)
                .map(|(w, h)| format!("{w} × {h}")),
        );
        if let Some(date) = item
            .premiere_date
            .get(..10)
            .filter(|d| !d.starts_with("0001"))
        {
            facts.push(date.to_owned());
        }
        top_bar(ui, rect, bars, &item.name, &facts.join("  ·  "), |ui| {
            let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
            let glyph = if full {
                icon::CORNERS_IN
            } else {
                icon::CORNERS_OUT
            };
            if knob(ui, glyph, tr("Fullscreen (F)"), 40.0, false).clicked() {
                cx.act(Action::ToggleFullscreen);
            }
            let data = cx.data_of(&item);
            if knob(ui, icon::HEART, tr("Favorite"), 40.0, data.is_favorite).clicked() {
                cx.act(Action::Favorite(item.clone(), !data.is_favorite));
            }
            if last > 0 {
                let glyph = if self.slideshow {
                    icon::PAUSE
                } else {
                    icon::PLAY
                };
                let button = knob(ui, glyph, tr("Slideshow (Space)"), 40.0, self.slideshow);
                if button.clicked() {
                    self.slideshow = !self.slideshow;
                    self.since = now;
                }
                let timer = knob(ui, icon::TIMER, tr("Seconds per photo"), 40.0, false);
                motion::menu(&timer).width(200.0).show(|ui| {
                    for s in [3, 6, 10, 20, 60] {
                        let text = tr_with("{s} seconds", &[("s", &s)]);
                        if w::choice(ui, icon::TIMER, &text, cx.cfg.slide == s) {
                            cx.cfg.slide = s;
                        }
                    }
                });
            }
        })
    }
}

// --- Books and comics ---

/// Ink and background.
fn colors(paper: Paper) -> (Color32, Color32) {
    let rgb = Color32::from_rgb;
    match paper {
        Paper::Black => (rgb(216, 216, 220), theme::bg()),
        Paper::Gray => (rgb(222, 222, 226), rgb(34, 34, 38)),
        Paper::Sepia => (rgb(74, 58, 40), rgb(244, 234, 214)),
        Paper::White => (rgb(28, 28, 30), rgb(250, 250, 250)),
    }
}

impl Reading {
    /// As Jellyfin's web client counts: pages of comics, thousandths of books, in milliseconds.
    fn ticks(&self) -> (i64, bool) {
        match self.load.ready() {
            Some(Ok(Book::Paged(c))) => (self.at as i64 * 10_000, self.at + 1 >= c.len()),
            Some(Ok(Book::Text(t))) => {
                let n = t.chapters.len();
                let part = (self.at as f64 + f64::from(self.inside)) / n as f64;
                (
                    (part * 1000.0) as i64 * 10_000,
                    self.at + 1 == n && self.inside > 0.97,
                )
            }
            _ => (self.start, false),
        }
    }

    fn save(&mut self, cx: &Cx, now: f64, at_once: bool) {
        let (ticks, finished) = self.ticks();
        if ticks == self.saved || (!at_once && now - self.saved_at < 10.0) {
            return;
        }
        self.saved = ticks;
        self.saved_at = now;
        let (c, id) = (cx.client.clone(), self.item.id.clone());
        cx.rt.spawn(async move {
            if c.set_position(&id, ticks, finished).await.is_err() {
                log::warn!("the reading position couldn't be saved");
            }
        });
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx, rect: Rect, bars: f32, keys: &Keys) -> bool {
        let now = ui.input(|i| i.time);
        if self.load.poll() {
            // Continue where somebody stopped reading, here or in the web client.
            match self.load.ready() {
                Some(Ok(Book::Paged(c))) => {
                    self.at = ((self.start / 10_000) as usize).min(c.len() - 1);
                }
                Some(Ok(Book::Text(t))) => {
                    let n = t.chapters.len();
                    let at = self.start as f64 / 10_000_000.0 * n as f64;
                    self.at = (at as usize).min(n - 1);
                    self.jump = Some((at - self.at as f64).clamp(0.0, 1.0) as f32);
                }
                _ => {}
            }
        }
        self.pages.receive(ui.ctx());
        let problem = match &self.load {
            Load::Failed(e) => Some(crate::i18n::error(e)),
            Load::Ready(Err(e)) => Some(e.clone()),
            _ => None,
        };
        let title = self.item.name.clone();
        if let Some(e) = problem {
            let mut close = false;
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(rect.height() * 0.36);
                    symbol::alone(ui, icon::BOOK_OPEN, regular(40.0), theme::muted());
                    ui.label(RichText::new(tr("Can't open this book")).font(semibold(19.0)));
                    ui.label(RichText::new(e).color(theme::muted()));
                    ui.add_space(12.0);
                    close = pill(ui, icon::X, tr("Close"), true).clicked();
                });
            });
            return close;
        }
        // Borrowed separately from the rest of the state.
        let load = std::mem::take(&mut self.load);
        let close = match load.ready() {
            Some(Ok(Book::Paged(c))) => self.paged(ui, cx, rect, bars, keys, c),
            Some(Ok(Book::Text(t))) => self.text(ui, cx, rect, bars, keys, t),
            _ => {
                w::spin(ui.painter(), rect.center(), 16.0, theme::text());
                top_bar(ui, rect, 1.0, &title, tr("Opening…"), |_| {})
            }
        };
        self.load = load;
        let waiting = self.ticks().0 != self.saved;
        self.save(cx, now, false);
        if waiting && self.ticks().0 != self.saved {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(10));
        }
        close
    }

    fn turn(&mut self, to: usize, now: f64) {
        if to != self.at {
            self.turned = (now, if to > self.at { 1.0 } else { -1.0 });
            self.at = to;
            self.pan = Vec2::ZERO;
        }
    }

    fn paged(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        rect: Rect,
        bars: f32,
        keys: &Keys,
        c: &Paged,
    ) -> bool {
        let now = ui.input(|i| i.time);
        let Reader {
            spread,
            right_to_left,
            fit_width,
            ..
        } = cx.cfg.reader;
        let spread = spread && !fit_width;
        // The cover stands alone, so that double pages match.
        if spread && self.at > 0 && self.at.is_multiple_of(2) {
            self.at -= 1;
        }
        let shown = if spread && self.at > 0 && self.at + 1 < c.len() {
            2
        } else {
            1
        };
        let near = self.at.saturating_sub(2)..(self.at + shown + 2).min(c.len());
        let zoomed = self.zoom > 1.01 && !fit_width;
        // Drawn pages match the pixels of the screen, once the size has settled.
        let wanted = c.shape.map_or(0, |shape| {
            let cell = vec2(rect.width() / shown as f32, rect.height() - 20.0);
            let width = if fit_width {
                rect.width().min(PAGE)
            } else {
                cell.x.min(cell.y * shape) * self.zoom
            };
            (width * ui.ctx().pixels_per_point()).round().min(6000.0) as u32
        });
        if wanted != self.sharp.1 {
            self.sharp.1 = wanted;
            self.sharp.2 = now;
        }
        if self.sharp.0 == 0 || now - self.sharp.2 > 0.15 {
            self.sharp.0 = wanted;
        } else if self.sharp.0 != wanted {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(160));
        }
        let sharp = self.sharp.0;
        let key = |n: usize| format!("{n}@{sharp}");
        // Neighbors of an enlarged page can wait.
        let load = if zoomed && c.shape.is_some() {
            self.at..self.at + shown
        } else {
            near.clone()
        };
        for n in load {
            self.pages.want(cx.rt, &key(n), c.page(n, sharp));
        }
        let complete = (self.at..self.at + shown).all(|n| self.pages.get(&key(n)).is_some());
        self.pages.textures.retain(|k, _| {
            k.split_once('@').is_some_and(|(n, size)| {
                // Other sizes only bridge the time until the right one is drawn.
                n.parse().is_ok_and(|n: usize| near.contains(&n))
                    && (!complete || size.parse() == Ok(sharp))
            })
        });

        let t = ((now - self.turned.0) / f64::from(motion::secs(0.24)).max(0.001)).min(1.0) as f32;
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        let away = 1.0 - ease_out(t);
        let direction = if right_to_left { -1.0 } else { 1.0 };
        let shift = vec2(self.turned.1 * direction * away * 60.0, 0.0);
        let mut area_ui = ui.new_child(UiBuilder::new().id_salt("comic").max_rect(rect));
        area_ui.multiply_opacity(1.0 - away * 0.8);
        let ready: Vec<&TextureHandle> = (self.at..self.at + shown)
            .filter_map(|n| {
                // Until the right one is there, any will do.
                self.pages.get(&key(n)).or_else(|| self.pages.any(n))
            })
            .collect();
        if ready.len() < shown {
            w::spin(ui.painter(), rect.center(), 16.0, theme::text());
        } else if fit_width {
            let tex = ready[0];
            let [tw, th] = tex.resolution();
            let width = rect.width().min(PAGE);
            let size = vec2(width, width * th as f32 / tw.max(1) as f32);
            ScrollArea::vertical()
                .id_salt(("page", self.at))
                .auto_shrink(false)
                .show(&mut area_ui, |ui| {
                    let (space, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
                    let r = Rect::from_center_size(space.center() + shift, size);
                    ui.painter()
                        .add(textured(r, CornerRadius::ZERO, tex, ALL, 1.0));
                });
        } else {
            let whole = rect.shrink2(vec2(0.0, 10.0));
            let full = Rect::from_center_size(whole.center() + self.pan, whole.size() * self.zoom);
            let half = vec2(full.width() / shown as f32, full.height());
            let cell = Rect::from_min_size(full.min, half);
            let sizes: Vec<Vec2> = ready.iter().map(|t| fit(t.resolution(), cell)).collect();
            let total: f32 = sizes.iter().map(|s| s.x).sum();
            let ppp = ui.ctx().pixels_per_point();
            let snap = |v: f32| (v * ppp).round() / ppp;
            let mut x = snap(full.center().x - total / 2.0);
            let mut order: Vec<usize> = (0..shown).collect();
            if right_to_left {
                order.reverse();
            }
            for i in order {
                let r = Rect::from_min_size(
                    pos2(x, snap(full.center().y - sizes[i].y / 2.0)),
                    sizes[i],
                );
                area_ui.painter().add(textured(
                    r.translate(shift),
                    CornerRadius::ZERO,
                    ready[i],
                    ALL,
                    1.0,
                ));
                x += sizes[i].x;
            }
        }

        let last = c.len() - 1;
        let more = self.at + shown <= last;
        let (mut left, mut right) = if right_to_left {
            sides(ui, rect, bars, more, self.at > 0)
        } else {
            sides(ui, rect, bars, self.at > 0, more)
        };
        left |= keys.previous;
        right |= keys.next;
        let (mut zoom, pointer) = ui.input(|i| (self.zoom * i.zoom_delta(), i.pointer.hover_pos()));
        for (k, by) in [(Key::Plus, 1.25), (Key::Equals, 1.25), (Key::Minus, 0.8)] {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, k)) {
                zoom *= by;
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Num0)) {
            zoom = 1.0;
        }
        if !fit_width {
            let r = ui.interact(rect, ui.scope_id().with("page"), Sense::click_and_drag());
            if r.double_clicked() {
                zoom = if zoomed { 1.0 } else { 2.0 };
            }
            if r.dragged() {
                self.pan += r.drag_delta();
            }
            let zoom = zoom.clamp(1.0, 6.0);
            if zoom != self.zoom {
                let from = pointer.unwrap_or(rect.center()) - rect.center();
                self.pan = from - (from - self.pan) * (zoom / self.zoom);
                self.zoom = zoom;
                ui.ctx().request_repaint();
            }
            if zoomed {
                // The wheel moves the enlarged page.
                self.pan += ui.input(|i| i.smooth_scroll_delta());
            }
            let room = rect.size() * (self.zoom - 1.0) / 2.0;
            self.pan = self.pan.clamp(-room, room);
        }
        if !fit_width && !zoomed {
            // One notch of the wheel is one page.
            let wheel: f32 = ui.input(|i| {
                i.events
                    .iter()
                    .map(|e| match e {
                        Event::MouseWheel { delta, .. } => delta.y,
                        _ => 0.0,
                    })
                    .sum()
            });
            if now - self.turned.0 > 0.15 && !egui::Popup::is_any_open(ui.ctx()) {
                (left, right) = match right_to_left {
                    _ if wheel == 0.0 => (left, right),
                    true => (wheel < 0.0, wheel > 0.0),
                    false => (wheel > 0.0, wheel < 0.0),
                };
            }
        }
        let (back, on) = if right_to_left {
            (right, left)
        } else {
            (left, right)
        };
        if back && self.at > 0 {
            let step = if spread && self.at > 1 { 2 } else { 1 };
            self.turn(self.at.saturating_sub(step), now);
        } else if (on || keys.space) && more {
            self.turn(self.at + shown, now);
        } else if keys.first {
            self.turn(0, now);
        } else if keys.last {
            self.turn(last, now);
        }

        let sub = tr_with(
            "Page {at} of {value}",
            &[("at", &(self.at + 1)), ("value", &c.len())],
        );
        let title = self.item.name.clone();
        self.page_slider(ui, rect, bars, last, now);
        top_bar(ui, rect, bars, &title, &sub, |ui| {
            if knob(ui, icon::CORNERS_OUT, tr("Fullscreen (F)"), 40.0, false).clicked() {
                cx.act(Action::ToggleFullscreen);
            }
            if !fit_width {
                let glyph = if zoomed {
                    icon::MAGNIFYING_GLASS_MINUS
                } else {
                    icon::MAGNIFYING_GLASS_PLUS
                };
                if knob(ui, glyph, tr("Zoom (+ and -)"), 40.0, zoomed).clicked() {
                    self.zoom = if zoomed { 1.0 } else { 2.0 };
                    self.pan = Vec2::ZERO;
                }
            }
            let reader = &mut cx.cfg.reader;
            for (glyph, tip, value) in [
                (
                    icon::ARROWS_HORIZONTAL,
                    tr("Fill the width"),
                    &mut reader.fit_width,
                ),
                (
                    icon::ARROW_FAT_LEFT,
                    tr("Read from right to left"),
                    &mut reader.right_to_left,
                ),
                (icon::BOOK_OPEN, tr("Two pages"), &mut reader.spread),
            ] {
                if knob(ui, glyph, tip, 40.0, *value).clicked() {
                    *value = !*value;
                }
            }
        })
    }

    fn page_slider(&mut self, ui: &mut Ui, rect: Rect, show: f32, last: usize, now: f64) {
        if show <= 0.0 || last == 0 {
            return;
        }
        let width = (rect.width() * 0.5).clamp(200.0, 560.0);
        let area = Rect::from_center_size(
            pos2(rect.center().x, rect.bottom() - 34.0),
            vec2(width + 24.0, 34.0),
        );
        let mut ui = ui.new_child(
            UiBuilder::new()
                .id_salt("slider")
                .max_rect(area.shrink2(vec2(12.0, 6.0))),
        );
        ui.multiply_opacity(show);
        ui.painter()
            .rect_filled(area, 17.0, Color32::from_black_alpha(190));
        let b = w::bar(
            &mut ui,
            width,
            self.at as f32 / last.max(1) as f32,
            0.0,
            tr("Page"),
        );
        if (b.response.clicked() || b.response.dragged())
            && let Some(f) = b.pointer
        {
            self.turn((f * last as f32).round() as usize, now);
        }
    }

    fn text(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        rect: Rect,
        bars: f32,
        keys: &Keys,
        t: &book::Text,
    ) -> bool {
        let now = ui.input(|i| i.time);
        let last = t.chapters.len() - 1;
        let chapter = &t.chapters[self.at];
        let size = cx.cfg.reader.size;
        let (ink, paper) = colors(cx.cfg.reader.paper);
        ui.painter().rect_filled(rect, 0.0, paper);
        let column = (size * 36.0).min(rect.width() - 80.0);
        let step = rect.height() * 0.85;

        let fade = ((now - self.turned.0) / f64::from(motion::secs(0.2)).max(0.001)).min(1.0);
        if fade < 1.0 {
            ui.ctx().request_repaint();
        }
        let mut page = ui.new_child(UiBuilder::new().id_salt("text").max_rect(rect));
        page.multiply_opacity(ease_out(fade as f32));
        page.visuals_mut().override_text_color = Some(ink);
        let mut area = ScrollArea::vertical()
            .id_salt(("chapter", self.at))
            .auto_shrink(false)
            .animated(!motion::still());
        if let Some(offset) = self.scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let mut turn = None;
        let out = area.show(&mut page, |ui| {
            let down =
                keys.space || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageDown));
            if down {
                ui.scroll_with_delta(vec2(0.0, -step));
            }
            for (k, by) in [(Key::ArrowDown, -80.0), (Key::ArrowUp, 80.0)] {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, k)) {
                    ui.scroll_with_delta(vec2(0.0, by));
                }
            }
            let left = ((ui.available_width() - column) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(left);
                ui.vertical(|ui| {
                    ui.set_width(column);
                    ui.spacing_mut().item_spacing.y = size * 0.75;
                    ui.add_space(88.0);
                    for b in &chapter.blocks {
                        self.block(ui, cx, b, t, size, ink);
                    }
                    ui.add_space(24.0);
                    if self.at < last {
                        let next = &t.chapters[self.at + 1].title;
                        ui.label(
                            RichText::new(next)
                                .size(13.0)
                                .color(ink.gamma_multiply(0.6)),
                        );
                        if pill(ui, icon::ARROW_RIGHT, tr("Next chapter"), true).clicked() {
                            turn = Some(self.at + 1);
                        }
                    }
                    ui.add_space(90.0);
                });
            });
        });
        let room = (out.content_size.y - out.inner_rect.height()).max(0.0);
        if let Some(j) = self.jump.take() {
            self.scroll = Some(j * room);
            self.inside = j;
            ui.ctx().request_repaint();
        } else {
            self.inside = if room > 1.0 {
                (out.state.unclamped_offset().y / room).clamp(0.0, 1.0)
            } else {
                1.0
            };
        }

        if keys.next && self.at < last {
            turn = Some(self.at + 1);
        } else if keys.previous && self.at > 0 {
            turn = Some(self.at - 1);
        } else if keys.first {
            turn = Some(0);
        } else if keys.last {
            turn = Some(last);
        }
        let (l, r) = sides(ui, rect, bars, self.at > 0, self.at < last);
        if l {
            turn = Some(self.at - 1);
        } else if r {
            turn = Some(self.at + 1);
        }
        let read = self.at as f32 + self.inside;
        let done = (read / (last + 1) as f32 * 100.0) as u32;
        let sub = format!("{}  ·  {done}%", chapter.title);
        let title = self.item.name.clone();
        let close = top_bar(ui, rect, bars, &title, &sub, |ui| {
            if knob(ui, icon::CORNERS_OUT, tr("Fullscreen (F)"), 40.0, false).clicked() {
                cx.act(Action::ToggleFullscreen);
            }
            let look = knob(ui, icon::TEXT_AA, tr("Text"), 40.0, false);
            motion::menu(&look)
                .width(280.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    let reader = &mut cx.cfg.reader;
                    ui.label(RichText::new(tr("Size")).size(12.0).color(theme::muted()));
                    w::slider(
                        ui,
                        tr("Text size"),
                        &mut reader.size,
                        13.0..=34.0,
                        1.0,
                        |v| format!("{v:.0}"),
                    );
                    ui.label(RichText::new(tr("Paper")).size(12.0).color(theme::muted()));
                    ui.horizontal(|ui| {
                        for (name, p) in [
                            (tr("Black"), Paper::Black),
                            (tr("Gray"), Paper::Gray),
                            (tr("Sepia"), Paper::Sepia),
                            (tr("White"), Paper::White),
                        ] {
                            if chip(ui, name, reader.paper == p).clicked() {
                                reader.paper = p;
                            }
                        }
                    });
                });
            let list = knob(ui, icon::LIST_BULLETS, tr("Chapters"), 40.0, self.contents);
            let menu = motion::menu(&list).width(340.0).show(|ui| {
                ScrollArea::vertical()
                    .max_height(420.0)
                    .min_scrolled_height(420.0)
                    .show(ui, |ui| {
                        for (i, c) in t.chapters.iter().enumerate() {
                            if w::choice(ui, icon::BOOKMARK_SIMPLE, &c.title, i == self.at) {
                                turn = Some(i);
                            }
                        }
                    });
            });
            self.contents = menu.is_some();
        });
        if let Some(to) = turn {
            self.turn(to, now);
            self.jump = Some(0.0);
            self.inside = 0.0;
            ui.ctx().request_repaint();
        }
        close
    }

    fn block(&mut self, ui: &mut Ui, cx: &Cx, b: &Block, t: &book::Text, size: f32, ink: Color32) {
        let paragraph = |ui: &mut Ui, spans: &[Span], size: f32, heavy: bool, color: Color32| {
            let mut job = LayoutJob::default();
            job.wrap.max_width = ui.available_width();
            for s in spans {
                let font = if heavy || s.bold {
                    semibold(size)
                } else {
                    regular(size)
                };
                let format = TextFormat {
                    font_id: font,
                    color,
                    italics: s.italic,
                    line_height: Some(size * if heavy { 1.3 } else { 1.6 }),
                    ..Default::default()
                };
                job.append(&s.text, 0.0, format);
            }
            ui.label(job);
        };
        match b {
            Block::Heading(level, s) => {
                let k = [1.7, 1.45, 1.25][usize::from(level.saturating_sub(1)).min(2)];
                ui.add_space(size * 0.4);
                paragraph(ui, s, size * k, true, ink);
            }
            Block::Text(s) => paragraph(ui, s, size, false, ink),
            Block::Quote(s) => {
                ui.indent("quote", |ui| {
                    paragraph(ui, s, size, false, ink.gamma_multiply(0.8));
                });
            }
            Block::Point(s) => {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new("•").size(size).color(ink));
                    paragraph(ui, s, size, false, ink);
                });
            }
            Block::Rule => {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                let line = Rect::from_center_size(r.center(), vec2(r.width() * 0.3, 1.0));
                ui.painter()
                    .rect_filled(line, 0.0, ink.gamma_multiply(0.35));
            }
            Block::Image(path) => {
                self.pages.want(cx.rt, path, t.image(path));
                if let Some(tex) = self.pages.get(path) {
                    let [tw, th] = tex.resolution();
                    let room = Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(ui.available_width().min(tw as f32), 620.0f32.min(th as f32)),
                    );
                    let size = fit(tex.resolution(), room);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
                    ui.painter().add(textured(
                        Rect::from_center_size(r.center(), size),
                        CornerRadius::same(4),
                        tex,
                        ALL,
                        1.0,
                    ));
                }
            }
        }
    }
}
