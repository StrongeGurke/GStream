//! One way of moving for the whole app: menus and dialogs grow out of what opened them, new
//! content rises into place, and highlights travel to the new choice. Everything follows
//! "Reduce motion", and nothing asks for another frame once it has arrived.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{
    self, Align2, Area, Color32, Context, CursorIcon, Frame, Id, InnerResponse, Margin, Order,
    Popup, PopupCloseBehavior, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo,
    emath::{TSTransform, lerp},
    epaint::{PathShape, PathStroke, RectShape},
    vec2,
};

use egui_phosphor::regular as icon;

use crate::theme::{self, Spring, regular, semibold};

static STILL: AtomicBool = AtomicBool::new(false);

/// Follows the setting; call once per frame.
pub fn set_still(ctx: &Context, still: bool) {
    if STILL.swap(still, Ordering::Relaxed) != still {
        ctx.global_style_mut(|s| s.animation_time = if still { 0.0 } else { 0.16 });
    }
}

pub fn still() -> bool {
    STILL.load(Ordering::Relaxed)
}

/// Duration of an animation, none with reduced motion.
pub fn secs(t: f32) -> f32 {
    if still() { 0.0 } else { t }
}

/// Springs work in pixels, so progress runs from 0 to this.
const FULL: f32 = 100.0;

/// A panel that grows out of `origin` and shrinks back into it. Can turn around at any time.
#[derive(Clone, Copy)]
pub struct Growth {
    k: Spring,
    origin: Rect,
    /// Where the panel is when fully open, from the last frame.
    full: Option<Rect>,
    /// Follows the content's size, so late content doesn't make the panel jump.
    size: Vec2,
    seen: f64,
    /// Number of the last frame that showed it. Time says nothing, as an idle app draws nothing.
    frame: u64,
}

impl Growth {
    pub fn new(origin: Rect) -> Self {
        Self {
            k: Spring::at(0.0),
            origin,
            full: None,
            size: Vec2::ZERO,
            seen: 0.0,
            frame: 0,
        }
    }

    /// Advances and returns the progress, which may shoot over 1 a little.
    fn step(&mut self, ctx: &Context, open: bool) -> f32 {
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.034)));
        // Several passes of the same frame count once.
        let dt = if now == self.seen { 0.0 } else { dt };
        self.seen = now;
        self.frame = ctx.cumulative_frame_nr();
        let goal = if open { FULL } else { 0.0 };
        if still() {
            self.k = Spring::at(goal);
        } else if (self.full.is_some() || !open) && self.k.step(goal, dt) {
            ctx.request_repaint();
        }
        self.k.pos / FULL
    }

    pub fn is_gone(&self) -> bool {
        self.k.pos <= 0.5
    }

    /// Runs `add` inside the panel. `anchor` is the side that stays put when the size changes.
    fn paint<R>(
        &mut self,
        ui: &mut Ui,
        open: bool,
        look: Look,
        anchor: Align2,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let k = self.step(ui.ctx(), open);
        let background = ui.painter().add(Shape::Noop);
        let panel = self.full.map(|full| {
            let dt = ui.input(|i| i.stable_dt.min(0.034));
            let left = full.size() - self.size;
            if still() || k < 0.95 || left.length() < 0.5 {
                self.size = full.size();
            } else {
                self.size += left * (1.0 - (-dt * 16.0).exp());
                ui.ctx().request_repaint();
            }
            let goal = anchor.align_size_within_rect(self.size, full);
            blend(self.origin, goal, k)
        });
        let clip = ui.clip_rect();
        if let Some(panel) = panel {
            ui.set_clip_rect(clip.intersect(panel));
        }
        // The shape leads, its content follows, and leaves first.
        ui.multiply_opacity(((k - 0.3) / 0.6).clamp(0.0, 1.0));
        let inner = Frame::NONE.inner_margin(look.margin).show(ui, add);
        ui.set_clip_rect(clip);
        if !ui.is_sizing_pass() {
            if self.full.is_none() {
                self.size = inner.response.rect.size();
                ui.ctx().request_repaint();
            }
            self.full = Some(inner.response.rect);
        }
        if let Some(panel) = panel {
            let small = (panel.size().min_elem() / 2.0).min(255.0);
            let radius = lerp(small..=look.radius, k.clamp(0.0, 1.0)).min(small);
            let show = (k * 5.0).clamp(0.0, 1.0);
            let mut shadow = ui.visuals().popup_shadow;
            shadow.color = shadow.color.gamma_multiply(k.clamp(0.0, 1.0));
            let fill = theme::hover().lerp_to_gamma(look.fill, (k * 1.6).clamp(0.0, 1.0));
            let body = RectShape::new(
                panel,
                radius,
                fill.gamma_multiply(show),
                Stroke::new(1.0, theme::line().gamma_multiply(show)),
                StrokeKind::Inside,
            );
            let painter = ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(clip);
            painter.set(
                background,
                Shape::Vec(vec![shadow.as_shape(panel, radius).into(), body.into()]),
            );
        }
        inner.inner
    }
}

/// How a finished panel looks.
#[derive(Clone, Copy)]
struct Look {
    fill: Color32,
    radius: f32,
    margin: Margin,
}

fn blend(a: Rect, b: Rect, k: f32) -> Rect {
    let k = k.max(0.0);
    let r = Rect::from_min_max(a.min + (b.min - a.min) * k, a.max + (b.max - a.max) * k);
    Rect::from_center_size(r.center(), r.size().max(Vec2::splat(1.0)))
}

// --- Menus ---

/// Drop-down that grows out of its button, or out of the pointer for context menus.
pub struct Menu<'a> {
    popup: Popup<'a>,
    id: Id,
    ctx: Context,
    button: Rect,
    context: bool,
    width: f32,
}

/// Opens below (or above) a button when it's clicked.
pub fn menu(button: &Response) -> Menu<'_> {
    Menu::new(Popup::menu(button).gap(6.0), button, false)
}

/// Opens at the pointer on a right click.
pub fn context_menu(r: &Response) -> Menu<'_> {
    Menu::new(Popup::context_menu(r), r, true)
}

impl<'a> Menu<'a> {
    fn new(popup: Popup<'a>, r: &Response, context: bool) -> Self {
        Self {
            popup,
            id: Popup::default_response_id(r),
            ctx: r.ctx.clone(),
            button: r.rect,
            context,
            width: 250.0,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn close_behavior(mut self, b: PopupCloseBehavior) -> Self {
        self.popup = self.popup.close_behavior(b);
        self
    }

    /// Returns something while open, but not any more while closing.
    pub fn show<R>(self, add: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let look = Look {
            fill: theme::surface(),
            radius: 16.0,
            margin: Margin::same(6),
        };
        let (ctx, id) = (self.ctx, self.id);
        let key = id.with("growth");
        let frame = ctx.cumulative_frame_nr();
        let mut grow = ctx
            .data(|d| d.get_temp::<Growth>(key))
            // Its button was out of sight in between.
            .filter(|g| frame <= g.frame + 1);
        let mut add = Some(add);
        let shown = self.popup.frame(Frame::NONE).width(self.width).show(|ui| {
            // Lines submenus up with the other entries.
            ui.spacing_mut().button_padding = vec2(13.0, 9.0);
            let g = grow.get_or_insert_with(|| Growth::new(self.button));
            g.origin = if self.context {
                // The corner next to the pointer.
                let at = g.full.map_or(ui.max_rect().min, |f| nearest(f, g.origin));
                Rect::from_center_size(at, Vec2::splat(12.0))
            } else {
                self.button
            };
            let anchor = side(g.full, g.origin);
            add.take().map(|add| g.paint(ui, true, look, anchor, add))
        });
        if let Some(r) = shown {
            if let Some(g) = grow {
                ctx.data_mut(|d| d.insert_temp(key, g));
            }
            return r.inner.map(|inner| InnerResponse::new(inner, r.response));
        }
        // --- Closing ---
        let mut g = grow?;
        let (Some(full), Some(add)) = (g.full, add) else {
            ctx.data_mut(|d| d.remove::<Growth>(key));
            return None;
        };
        if !self.context {
            g.origin = self.button;
        }
        if g.is_gone() || still() {
            ctx.data_mut(|d| d.remove::<Growth>(key));
            return None;
        }
        Area::new(id)
            .order(Order::Foreground)
            .pivot(Align2::LEFT_TOP)
            .fixed_pos(full.min)
            .default_width(self.width)
            .layout(egui::Layout::top_down_justified(egui::Align::Min))
            .interactable(false)
            .show(&ctx, |ui| {
                egui::containers::menu::menu_style(ui.style_mut());
                ui.spacing_mut().button_padding = vec2(13.0, 9.0);
                Frame::NONE.show(ui, |ui| {
                    let anchor = side(g.full, g.origin);
                    g.paint(ui, false, look, anchor, add);
                });
            });
        ctx.data_mut(|d| d.insert_temp(key, g));
        None
    }
}

/// An entry that opens another menu beside it, whose content slides out of the entry.
pub fn submenu(ui: &mut Ui, glyph: &str, label: &str, add: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let padding = ui.spacing().button_padding;
    // Symbol and text are where the other entries have theirs.
    ui.spacing_mut().button_padding.x = 38.0;
    let button = egui::containers::menu::SubMenuButton::new(label);
    let (r, _) = button.ui(ui, |ui| {
        ui.spacing_mut().button_padding = padding;
        let id = ui.scope_id().with("opened");
        let (frame, now) = (ctx.cumulative_frame_nr(), ctx.input(|i| i.time));
        let (_, since) = ctx
            .data(|d| d.get_temp::<(u64, f64)>(id))
            .filter(|(last, _)| frame <= last + 1)
            .unwrap_or((frame, now));
        ctx.data_mut(|d| d.insert_temp(id, (frame, since)));
        let t = if still() {
            1.0
        } else {
            theme::ease_out(((now - since) / 0.18) as f32)
        };
        if t < 1.0 {
            ctx.request_repaint();
        }
        // Towards the entry, which is on the other side of the free space.
        let side = if ui.max_rect().center().x < ctx.content_rect().center().x {
            -1.0
        } else {
            1.0
        };
        ui.multiply_opacity(t);
        let moved = TSTransform::from_translation(vec2(side * 14.0 * (1.0 - t), 0.0));
        ui.with_visual_transform(moved, add);
    });
    ui.spacing_mut().button_padding = padding;
    let center = egui::pos2(r.rect.left() + 20.0, r.rect.center().y);
    super::symbol::paint(
        ui.painter(),
        center,
        glyph,
        theme::regular(16.0),
        theme::muted(),
    );
}

/// The corner of `r` closest to `to`.
fn nearest(r: Rect, to: Rect) -> Pos2 {
    let near = |min: f32, max: f32, at: f32| if at - min < max - at { min } else { max };
    egui::pos2(
        near(r.left(), r.right(), to.center().x),
        near(r.top(), r.bottom(), to.center().y),
    )
}

/// Menus above their button keep their lower edge when their size changes.
fn side(full: Option<Rect>, origin: Rect) -> Align2 {
    match full {
        Some(f) if f.center().y < origin.center().y => Align2::LEFT_BOTTOM,
        _ => Align2::LEFT_TOP,
    }
}

// --- Dialogs ---

/// A modal panel that grows out of the last click.
#[derive(Default)]
pub struct Sheet {
    grow: Option<Growth>,
    pub closing: bool,
}

pub struct SheetResponse<R> {
    pub inner: R,
    /// Clicked outside or pressed Escape.
    pub dismissed: bool,
    /// Finished closing.
    pub gone: bool,
}

impl Sheet {
    pub fn show<R>(
        &mut self,
        ctx: &Context,
        id: &str,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> SheetResponse<R> {
        let look = Look {
            fill: theme::surface(),
            radius: 28.0,
            margin: Margin::same(26),
        };
        let grow = self.grow.get_or_insert_with(|| {
            let screen = ctx.content_rect();
            let at = ctx
                .input(|i| i.pointer.interact_pos())
                .filter(|p| screen.contains(*p))
                .unwrap_or(screen.center());
            Growth::new(Rect::from_center_size(at, vec2(60.0, 34.0)))
        });
        let open = !self.closing;
        let shade = (grow.k.pos / FULL).clamp(0.0, 1.0);
        let id = Id::unique(id);
        let area = egui::Modal::default_area(id).interactable(open);
        let modal = egui::Modal::new(id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::from_black_alpha((170.0 * shade) as u8))
            .show(ctx, |ui| {
                grow.paint(ui, open, look, Align2::CENTER_CENTER, add)
            });
        SheetResponse {
            dismissed: open && modal.should_close(),
            gone: self.closing && grow.is_gone(),
            inner: modal.inner,
        }
    }
}

// --- Small things ---

/// How long something takes that travels or changes.
pub const SWIFT: f32 = 0.2;

/// How far a button is pressed in: 0 at rest, 1 held down. It gives way at once and springs
/// back, a touch past where it was.
pub fn press(r: &Response) -> f32 {
    let down = r.is_pointer_button_down_on();
    let (goal, stiffness, damping) = if down {
        (FULL, 1400.0, 70.0)
    } else {
        (0.0, 520.0, 27.0)
    };
    spring_with(&r.ctx, r.id.with("press"), 0.0, goal, stiffness, damping) / FULL
}

#[derive(Clone, Copy)]
struct Sprung {
    k: Spring,
    time: f64,
    /// The last frame that asked.
    frame: u64,
}

/// A value in points that travels to `goal` like something with weight: it can turn around at any
/// time and keeps its speed. What wasn't asked for at the last frame starts at its goal.
pub fn spring(ctx: &Context, id: Id, goal: f32) -> f32 {
    spring_with(ctx, id, goal, goal, 420.0, 33.0)
}

/// `spring` that sets off from `from` when it is new, a little softer than a highlight.
pub fn spring_from(ctx: &Context, id: Id, from: f32, goal: f32) -> f32 {
    spring_with(ctx, id, from, goal, 300.0, 30.0)
}

/// `spring` that sets off from `from` when it is new.
fn spring_with(ctx: &Context, id: Id, from: f32, goal: f32, stiffness: f32, damping: f32) -> f32 {
    let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.034)));
    let frame = ctx.cumulative_frame_nr();
    let mut s = ctx
        .data(|d| d.get_temp::<Sprung>(id))
        .filter(|s| frame <= s.frame + 1)
        .unwrap_or(Sprung {
            k: Spring::at(from),
            time: f64::NEG_INFINITY,
            frame,
        });
    if still() {
        s.k = Spring::at(goal);
    } else {
        if s.time != now {
            s.k.step_with(goal, dt, stiffness, damping);
        }
    }
    if s.k.pos != goal {
        ctx.request_repaint();
    }
    (s.time, s.frame) = (now, frame);
    ctx.data_mut(|d| d.insert_temp(id, s));
    s.k.pos
}

/// Pressed in a button gets flat before it gets small, so it feels soft.
pub fn squashed(rect: Rect, pressed: f32) -> Rect {
    rect.shrink2(vec2(0.8, 2.0) * pressed)
}

/// Something that was just switched on swells for a moment. 1 at rest.
pub fn pop(ctx: &Context, id: Id, on: bool) -> f32 {
    let t = ctx.animate_bool_with_time(id.with("pop"), on, secs(SWIFT));
    // Only on the way in: taking something back isn't worth a celebration.
    if on {
        1.0 + 0.2 * (t * std::f32::consts::PI).sin()
    } else {
        1.0
    }
}

/// Points around a rounded rectangle, at most `gap` apart.
fn outline(rect: Rect, radius: f32, gap: f32) -> Vec<Pos2> {
    let radius = radius.clamp(0.0, rect.size().min_elem() / 2.0);
    let inner = rect.shrink(radius);
    let corners = [
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
        inner.right_top(),
    ];
    let mut out: Vec<Pos2> = Vec::new();
    for (n, corner) in corners.into_iter().enumerate() {
        for step in 0..=6 {
            let a = (n as f32 + step as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
            let to = corner + radius * vec2(a.cos(), a.sin());
            line_to(&mut out, to, gap);
        }
    }
    let first = out[0];
    line_to(&mut out, first, gap);
    out
}

fn line_to(out: &mut Vec<Pos2>, to: Pos2, gap: f32) {
    if let Some(from) = out.last().copied() {
        let parts = ((to - from).length() / gap).ceil().max(1.0) as usize;
        out.extend((1..parts).map(|i| from + (to - from) * (i as f32 / parts as f32)));
    }
    out.push(to);
}

/// The edge next to the pointer catches light. `t` fades it in. Costs nothing while the pointer
/// rests, as it only follows that.
pub fn edge_glow(p: &egui::Painter, rect: Rect, radius: f32, t: f32) {
    if t <= 0.01 || still() {
        return;
    }
    let Some(light) = p.ctx().input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let reach = (rect.size().max_elem() * 0.55).clamp(46.0, 170.0);
    let mut points = outline(rect.shrink(0.75), radius - 0.75, 9.0);
    // The path closes itself.
    points.pop();
    let stroke = PathStroke::new_uv(1.5, move |_, at| {
        let shine = (1.0 - (at - light).length() / reach).max(0.0);
        Color32::from_white_alpha((190.0 * shine * shine * t) as u8)
    });
    p.add(PathShape::closed_line(points, stroke));
}

/// Symbols that stand for two states of the same thing and turn into each other.
const PAIRS: [&[&str]; 8] = [
    &[icon::PLAY, icon::PAUSE],
    &[icon::SPEAKER_HIGH, icon::SPEAKER_LOW, icon::SPEAKER_X],
    &[icon::CHECK, icon::PROHIBIT],
    &[icon::EYE, icon::EYE_SLASH],
    &[icon::ARROWS_OUT, icon::ARROWS_IN],
    &[icon::SORT_ASCENDING, icon::SORT_DESCENDING],
    &[icon::PLUS, icon::CHECK],
    &[icon::CARET_DOWN, icon::CARET_UP],
];

fn belong(a: &str, b: &str) -> bool {
    PAIRS.iter().any(|p| p.contains(&a) && p.contains(&b))
}

/// What something showed before, what it shows now and since when.
#[derive(Clone)]
struct Change {
    before: String,
    now: String,
    since: f64,
    /// The last frame that drew it.
    frame: u64,
}

/// What `id` showed at the last frame. Ids contain the position, so on another page the same one
/// can belong to something else.
fn shown(ctx: &Context, id: Id) -> Option<Change> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<Change>(id))
        .filter(|c| frame <= c.frame + 1)
}

/// Remembers what `id` shows. Returns the text before and the progress while one replaces the
/// other.
fn change(ctx: &Context, id: Id, text: &str, time: f32) -> Option<(String, f32)> {
    let now = ctx.input(|i| i.time);
    let mut c = shown(ctx, id).unwrap_or_else(|| Change {
        before: String::new(),
        now: text.to_owned(),
        since: f64::NEG_INFINITY,
        frame: 0,
    });
    if c.now != text {
        // One change after the other goes on instead of beginning again and again.
        let running = now - c.since < f64::from(time);
        c.before = std::mem::replace(&mut c.now, text.to_owned());
        c.since = if running { c.since } else { now };
    }
    c.frame = ctx.cumulative_frame_nr();
    let (since, before) = (c.since, c.before.clone());
    ctx.data_mut(|d| d.insert_temp(id, c));
    let t = ((now - since) / f64::from(time)) as f32;
    if t >= 1.0 || still() {
        return None;
    }
    ctx.request_repaint();
    Some((before, theme::ease_out(t)))
}

/// Paints a symbol of a button. Play turns into pause and so on, anything else is simply there.
pub fn swap(
    p: &egui::Painter,
    id: Id,
    center: Pos2,
    glyph: &str,
    font: impl Fn(&str) -> egui::FontId,
    color: Color32,
) {
    let paint = |glyph: &str, scale: f32, show: f32| {
        let mut font = font(glyph);
        font.size *= scale;
        super::symbol::paint(p, center, glyph, font, theme::alpha(color, show));
    };
    match change(p.ctx(), id.with("glyph"), glyph, SWIFT) {
        Some((before, t)) if belong(&before, glyph) => {
            paint(&before, 1.0 - 0.45 * t, 1.0 - t);
            paint(glyph, 0.55 + 0.45 * t, t);
        }
        _ => paint(glyph, 1.0, 1.0),
    }
}

/// A toggle fills up from its middle when switched on, and empties again. What is already on
/// when it appears is simply filled.
pub fn fill(
    p: &egui::Painter,
    id: Id,
    center: Pos2,
    glyph: &str,
    size: f32,
    on: bool,
    color: Color32,
) {
    let t = theme::ease_out(
        p.ctx()
            .animate_bool_with_time(id.with("fill"), on, secs(SWIFT)),
    );
    if t < 1.0 {
        super::symbol::paint(p, center, glyph, theme::regular(size), color);
    }
    if t > 0.0 {
        let solid = theme::filled(size * (0.45 + 0.55 * t));
        super::symbol::paint(p, center, glyph, solid, theme::alpha(color, t));
    }
}

/// One of the texts that are on the way at one place.
#[derive(Clone)]
struct Layer {
    text: String,
    y: Spring,
    show: f32,
}

#[derive(Clone)]
struct Layers {
    /// The last one is the current one.
    all: Vec<Layer>,
    time: f64,
    frame: u64,
}

/// What to paint at a place whose text is `text` now: every text with its height below the
/// resting line and its opacity, the current one last. A new text comes from below while the one
/// before leaves upwards. Every one goes on from where it is, so fast changes never jump.
/// Something new starts with `seed`, if there is one, and turns into `text` from there.
fn layers(
    ctx: &Context,
    id: Id,
    text: &str,
    seed: Option<&str>,
    step: f32,
    time: f32,
) -> Vec<(String, f32, f32)> {
    let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.034)));
    let frame = ctx.cumulative_frame_nr();
    let resting = |text: &str| Layer {
        text: text.to_owned(),
        y: Spring::at(0.0),
        show: 1.0,
    };
    let mut l = ctx
        .data(|d| d.get_temp::<Layers>(id))
        .filter(|l| frame <= l.frame + 1)
        .unwrap_or_else(|| Layers {
            all: vec![resting(seed.unwrap_or(text))],
            time: now,
            frame,
        });
    if still() {
        l.all = vec![resting(text)];
    } else {
        if l.all.last().is_none_or(|c| c.text != text) {
            // Going back to one that is still there turns it around.
            let back = l.all.iter().position(|c| c.text == text);
            let next = back.map_or_else(
                || Layer {
                    text: text.to_owned(),
                    y: Spring::at(step),
                    show: 0.0,
                },
                |n| l.all.remove(n),
            );
            l.all.push(next);
            if l.all.len() > 4 {
                l.all.remove(0);
            }
        }
        if l.time != now {
            let last = l.all.len() - 1;
            let mut moving = false;
            for (n, c) in l.all.iter_mut().enumerate() {
                let (y, show, pace) = if n == last {
                    (0.0, 1.0, 4.0 / time)
                } else {
                    // What leaves makes room faster than what comes takes it.
                    (-step, 0.0, 6.5 / time)
                };
                moving |= c.y.step(y, dt);
                c.show += (show - c.show) * (1.0 - (-dt * pace).exp());
                if (show - c.show).abs() < 0.02 {
                    c.show = show;
                } else {
                    moving = true;
                }
            }
            let current = l.all.pop();
            l.all.retain(|c| c.show > 0.0);
            l.all.extend(current);
            if moving {
                ctx.request_repaint();
            }
        } else if l.all.iter().any(|c| c.show != 1.0) {
            ctx.request_repaint();
        }
    }
    (l.time, l.frame) = (now, frame);
    let out = l
        .all
        .iter()
        .map(|c| (c.text.clone(), c.y.pos, c.show))
        .collect();
    ctx.data_mut(|d| d.insert_temp(id, l));
    out
}

/// How far a changing text of this size moves.
fn step_of(size: f32) -> f32 {
    (size * 0.6).min(13.0)
}

/// One line of text at its left center. A new text pushes the old one out upwards.
pub fn morph(p: &egui::Painter, id: Id, at: Pos2, text: &str, font: egui::FontId, color: Color32) {
    morph_wide(p, id, at, text, font, color, f32::INFINITY, SWIFT);
}

/// The same for a text that has to end somewhere, and with its own pace.
#[allow(clippy::too_many_arguments)]
pub fn morph_wide(
    p: &egui::Painter,
    id: Id,
    at: Pos2,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    time: f32,
) {
    let step = step_of(font.size);
    for (text, y, show) in layers(p.ctx(), id.with("text"), text, None, step, time) {
        let color = theme::alpha(color, show);
        let g = super::widgets::layout(p, &text, font.clone(), color, width, 1);
        p.galley(at + vec2(0.0, y - g.size().y / 2.0), g, color);
    }
}

/// A number whose changed digits roll over, at its left center. Digits are counted from the right,
/// so the ones stay the ones. Nothing is cut off: what leaves fades while it moves. With `count`
/// it also rolls up from zero when it first appears. An empty text lets the number fade away.
pub fn odometer(
    p: &egui::Painter,
    id: Id,
    at: Pos2,
    text: &str,
    font: egui::FontId,
    color: Color32,
    count: bool,
) {
    let ctx = p.ctx().clone();
    let id = id.with("digits");
    let time = if count { 0.45 } else { SWIFT };
    let step = step_of(font.size);
    let chars: Vec<char> = text.chars().collect();
    let frame = ctx.cumulative_frame_nr();
    // How many places there were, and whether this is new.
    let known = ctx
        .data(|d| d.get_temp::<(usize, u64)>(id))
        .filter(|(_, last)| frame <= last + 1)
        .map(|(n, _)| n);
    let places = chars.len().max(known.unwrap_or(0));
    let mut x = at.x;
    let mut kept = chars.len();
    // From the left, which is the highest place.
    for place in (0..places).rev() {
        let now = (chars.len().checked_sub(place + 1)).map_or(String::new(), |n| chars[n].into());
        let digit = now.starts_with(|c: char| c.is_ascii_digit());
        let seed = match known {
            None => (count && digit).then_some("0"),
            Some(n) => (place >= n).then_some(""),
        };
        let wide = p.layout_no_wrap(now.clone(), font.clone(), color).size().x;
        let from = if known.is_some_and(|n| place >= n) {
            0.0
        } else {
            wide
        };
        let width = spring_with(&ctx, id.with(("width", place)), from, wide, 420.0, 33.0);
        let shown = layers(&ctx, id.with(("place", place)), &now, seed, step, time);
        if shown.len() > 1 || !now.is_empty() {
            kept = kept.max(place + 1);
        }
        for (digit, y, show) in shown {
            let color = theme::alpha(color, show);
            let g = p.layout_no_wrap(digit, font.clone(), color);
            p.galley(egui::pos2(x, at.y + y - g.size().y / 2.0), g, color);
        }
        x += width;
    }
    ctx.data_mut(|d| d.insert_temp(id, (kept, frame)));
}

/// The mark of a choice: a ring that fills, then the check draws itself.
pub fn check(p: &egui::Painter, id: Id, center: Pos2, radius: f32, on: bool, fill: Color32) {
    let t = p
        .ctx()
        .animate_bool_with_time(id.with("check"), on, secs(0.28));
    if t <= 0.0 {
        return;
    }
    let filled = theme::ease_out(t / 0.6);
    let ring = Stroke::new(1.5, theme::alpha(fill, filled));
    p.circle_stroke(center, radius - 0.75, ring);
    p.circle_filled(center, (radius - 0.5) * filled, theme::alpha(fill, filled));
    tick(p, center, radius, (t - 0.35) / 0.65, theme::on_accent());
}

/// The part `drawn` of a check mark for a circle of `radius`.
pub fn tick(p: &egui::Painter, center: Pos2, radius: f32, drawn: f32, color: Color32) {
    let drawn = drawn.clamp(0.0, 1.0);
    let [a, b, c] =
        [(-0.42, 0.02), (-0.1, 0.34), (0.44, -0.3)].map(|(x, y)| center + radius * vec2(x, y));
    let line = Stroke::new((radius * 0.2).max(1.4), color);
    let short = (drawn / 0.4).min(1.0);
    let long = ((drawn - 0.4) / 0.6).max(0.0);
    let mut points = vec![a, a + (b - a) * short];
    if long > 0.0 {
        points.push(b + (c - b) * long);
    }
    if drawn > 0.0 {
        p.add(Shape::line(points, line));
    }
}

/// How far a thing that is on its way from one place to another is above the straight line. `gone`
/// and `left` are the distances to both ends.
pub fn arc(gone: f32, left: f32) -> f32 {
    let whole = gone + left;
    if whole < 30.0 || still() {
        return 0.0;
    }
    (gone / whole * std::f32::consts::PI).sin() * (whole * 0.16).min(26.0)
}

// --- Content ---

/// Lets content float in whenever `key` changes; `shift` says from where.
pub fn fresh<R>(
    ui: &mut Ui,
    id: &str,
    key: impl std::hash::Hash + std::fmt::Debug,
    shift: Vec2,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let (id, key) = (Id::unique(("fresh", id)), Id::unique(key));
    let now = ui.input(|i| i.time);
    let (seen, since) = ui
        .data(|d| d.get_temp::<(Id, f64)>(id))
        .unwrap_or((key, f64::NEG_INFINITY));
    let since = if seen == key { since } else { now };
    ui.data_mut(|d| d.insert_temp(id, (key, since)));
    let t = if still() {
        1.0
    } else {
        theme::ease_out(((now - since) / 0.26) as f32)
    };
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    // A scope of its own, so that switches don't animate from the state of their predecessors.
    ui.push_id(key, |ui| {
        ui.multiply_opacity(t);
        let moved = TSTransform::from_translation(shift * (1.0 - t));
        ui.with_visual_transform(moved, add).inner
    })
    .inner
}

/// How far something that wasn't there at the last frame has come in, 0 to 1. `delay` in seconds
/// lets the parts of a page follow each other.
pub fn entrance(ctx: &Context, id: Id, delay: f32) -> f32 {
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let since = ctx
        .data(|d| d.get_temp::<(u64, f64)>(id))
        .filter(|(last, _)| frame <= last + 1)
        .map_or(now, |(_, since)| since);
    ctx.data_mut(|d| d.insert_temp(id, (frame, since)));
    let t = if still() {
        1.0
    } else {
        theme::ease_out(((now - since) as f32 - delay) / 0.24)
    };
    if t < 1.0 {
        ctx.request_repaint();
    }
    t
}

/// Entries of a list that appear one after the other when the list does. What changes in it later
/// is simply there.
pub fn staggered<R>(ui: &mut Ui, list: &str, n: usize, add: impl FnOnce(&mut Ui) -> R) -> R {
    const EACH: f64 = 0.028;
    const MOST: usize = 9;
    let id = Id::unique(("staggered", list));
    let (now, frame) = (ui.input(|i| i.time), ui.ctx().cumulative_frame_nr());
    // Not drawn at the last frame, so it is new.
    let since = ui
        .data(|d| d.get_temp::<(u64, f64)>(id))
        .filter(|(last, _)| frame <= last + 1)
        .map_or(now, |(_, since)| since);
    ui.data_mut(|d| d.insert_temp(id, (frame, since)));
    let t = if still() {
        1.0
    } else {
        theme::ease_out(((now - since - EACH * n.min(MOST) as f64) / 0.24) as f32)
    };
    if t >= 1.0 {
        return add(ui);
    }
    ui.ctx().request_repaint();
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        let moved = TSTransform::from_translation(vec2(0.0, 12.0 * (1.0 - t)));
        ui.with_visual_transform(moved, add).inner
    })
    .inner
}

/// A row of choices whose highlight travels to the new one. Returns whether it changed.
pub fn tabs<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    // A phone has no room for several lines of choices: they scroll sideways in one.
    if super::phone(ui.available_width(), 600.0) {
        let salt = Id::unique(("tab-row", &id));
        let scrolled = egui::ScrollArea::horizontal()
            .id_salt(salt)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| tabs_in_row(ui, id, value, options))
                    .inner
            });
        super::touch::row(ui, &scrolled);
        return scrolled.inner;
    }
    ui.horizontal_wrapped(|ui| tabs_in_row(ui, id, value, options))
        .inner
}

/// Like `tabs`, inside a horizontal layout that holds more than this.
pub fn tabs_in_row<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    // Independent of the scope, which may be a new one after the change.
    let id = Id::unique(("tabs", id));
    let mut changed = false;
    let origin = ui.min_rect().min;
    let mut chips = Vec::with_capacity(options.len());
    for (n, (v, name)) in options.iter().enumerate() {
        // The bolder text decides, so that nothing moves when the choice changes.
        let g = ui
            .painter()
            .layout_no_wrap((*name).to_owned(), semibold(13.0), theme::text());
        // Where other choices take these ones' place, the chips grow into their new size.
        let width = spring(ui.ctx(), id.with(("chip", n)), g.size().x + 25.0);
        let height = if super::TOUCH { 40.0 } else { 32.0 };
        let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        if r.clicked() && v != value {
            *value = v.clone();
            changed = true;
        }
        let hover = ui.ctx().animate_bool(r.id, r.hovered());
        ui.painter().rect_filled(
            squashed(rect, press(&r)),
            16.0,
            theme::raised().lerp_to_gamma(theme::hover(), hover),
        );
        super::widgets::focus_ring(ui.painter(), &r, rect, 16.0);
        chips.push((rect, r));
    }
    let Some(on) = options.iter().position(|(v, _)| v == value) else {
        return changed;
    };
    let goal = chips[on].0;
    let edge = |name: &str, to: f32| spring(ui.ctx(), id.with(name), to);
    let min = origin
        + vec2(
            edge("x", goal.left() - origin.x),
            edge("y", goal.top() - origin.y),
        );
    let light = Rect::from_min_size(min, vec2(edge("w", goal.width()), goal.height()));
    ui.painter().rect_filled(light, 16.0, theme::accent());
    let under = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(light.shrink2(vec2(5.0, 0.0))));
    for (n, ((rect, r), (_, name))) in chips.into_iter().zip(options).enumerate() {
        // Every word turns dark exactly where the highlight is.
        let font = if n == on {
            semibold(13.0)
        } else {
            regular(13.0)
        };
        let outside = !light.contains_rect(rect.shrink(2.0));
        let step = step_of(13.0);
        for (text, y, show) in layers(ui.ctx(), id.with(("label", n)), name, None, step, SWIFT) {
            for (p, color, inside) in [
                (ui.painter(), theme::text(), false),
                (&under, theme::on_accent(), true),
            ] {
                if inside || outside {
                    p.text(
                        rect.center() + vec2(0.0, y),
                        Align2::CENTER_CENTER,
                        &text,
                        font.clone(),
                        theme::alpha(color, show),
                    );
                }
            }
        }
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, n == on, *name));
        r.on_hover_cursor(CursorIcon::PointingHand);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws for `count` frames and returns how many asked for another one at once.
    fn busy(ctx: &Context, start: usize, count: usize, draw: impl Fn(&egui::Painter)) -> usize {
        let mut busy = 0;
        for n in start..start + count {
            let input = egui::RawInput {
                screen_rect: Some(rect(0.0, 0.0, 400.0, 300.0)),
                time: Some(n as f64 / 60.0),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| draw(ui.painter()));
            out.textures_delta.clear();
            let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            busy += usize::from(delay.is_zero());
        }
        busy
    }

    #[test]
    fn small_effects_only_need_frames_while_something_changes() {
        let ctx = Context::default();
        theme::install(&ctx);
        let (id, at) = (Id::unique("t"), egui::pos2(100.0, 100.0));
        let all = |glyph: &'static str, text: &'static str, on: bool| {
            move |p: &egui::Painter| {
                swap(p, id, at, glyph, |_| regular(18.0), Color32::WHITE);
                morph(p, id, at, text, regular(14.0), Color32::WHITE);
                odometer(p, id, at, text, regular(14.0), Color32::WHITE, false);
                check(p, id, at, 9.0, on, Color32::WHITE);
            }
        };
        // egui itself takes a few frames to start.
        busy(&ctx, 0, 10, all(icon::PLAY, "10 %", false));
        assert_eq!(busy(&ctx, 10, 30, all(icon::PLAY, "10 %", false)), 0);
        let changing = busy(&ctx, 40, 60, all(icon::PAUSE, "25 %", true));
        assert!((8..30).contains(&changing), "{changing}");
        assert_eq!(busy(&ctx, 100, 30, all(icon::PAUSE, "25 %", true)), 0);
        // Another page in between: what has the same id then isn't a change.
        busy(&ctx, 130, 3, |_| {});
        let other = |p: &egui::Painter| morph(p, id, at, "x", regular(14.0), Color32::WHITE);
        assert_eq!(busy(&ctx, 133, 10, other), 0);
    }

    #[test]
    fn the_outline_is_closed_and_on_the_edge() {
        let r = rect(10.0, 10.0, 200.0, 60.0);
        let points = outline(r, 30.0, 9.0);
        assert_eq!(points.first(), points.last());
        assert!(points.windows(2).all(|w| (w[1] - w[0]).length() <= 9.01));
        assert!(points.iter().all(|p| r.expand(0.01).contains(*p)));
        assert!(!points.iter().any(|p| r.shrink(12.0).contains(*p)));
    }

    #[test]
    fn a_way_starts_and_ends_without_an_arc() {
        assert_eq!(arc(0.0, 200.0), 0.0);
        assert!(arc(200.0, 0.0).abs() < 0.001);
        assert!(arc(100.0, 100.0) > 20.0 && arc(5.0, 5.0) == 0.0);
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), vec2(w, h))
    }

    #[test]
    fn panels_start_at_their_button_and_end_in_place() {
        let (a, b) = (rect(10.0, 10.0, 40.0, 40.0), rect(10.0, 60.0, 250.0, 300.0));
        assert_eq!(blend(a, b, 0.0), a);
        assert_eq!(blend(a, b, 1.0), b);
        assert!(blend(a, b, 0.5).width() < b.width());
    }

    /// Runs frames of a menu and returns how many asked for another one.
    fn frames(ctx: &Context, count: usize, click: Option<Pos2>) -> (usize, Option<Growth>) {
        let mut busy = 0;
        let mut state = None;
        for n in 0..count {
            let time = ctx.input(|i| i.time) + 1.0 / 60.0;
            let mut input = egui::RawInput {
                screen_rect: Some(rect(0.0, 0.0, 800.0, 600.0)),
                time: Some(time),
                ..Default::default()
            };
            if let Some(pos) = click.filter(|_| n < 2) {
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: n == 0,
                    modifiers: Default::default(),
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.allocate_rect(rect(100.0, 100.0, 40.0, 40.0), Sense::click());
                let key = Popup::default_response_id(&r).with("growth");
                menu(&r).show(|ui| ui.allocate_space(vec2(250.0, 300.0)));
                state = ui.ctx().data(|d| d.get_temp::<Growth>(key));
            });
            out.textures_delta.clear();
            let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            busy += usize::from(delay.is_zero());
        }
        (busy, state)
    }

    #[test]
    fn menus_grow_shrink_and_come_to_rest() {
        let ctx = Context::default();
        theme::install(&ctx);
        frames(&ctx, 3, None);
        let button = egui::pos2(120.0, 120.0);
        let (_, g) = frames(&ctx, 5, Some(button));
        let k = g.unwrap().k.pos;
        assert!(k > 0.0 && k < FULL, "{k}");
        let (busy, g) = frames(&ctx, 60, None);
        assert_eq!(g.unwrap().k.pos, FULL);
        assert!(busy < 40, "{busy}");
        // Shrinks instead of vanishing …
        let (_, g) = frames(&ctx, 5, Some(egui::pos2(700.0, 500.0)));
        let k = g.unwrap().k.pos;
        assert!(k > 0.0 && k < FULL, "{k}");
        // … and leaves nothing behind.
        let (busy, g) = frames(&ctx, 60, None);
        assert!(g.is_none());
        assert!(busy < 40, "{busy}");
    }

    #[test]
    fn texts_that_change_quickly_never_jump() {
        let ctx = Context::default();
        theme::install(&ctx);
        let id = Id::unique("fast");
        let mut last: Vec<(String, f32, f32)> = Vec::new();
        for n in 0..240 {
            // Another title every few frames, and back to one that is still leaving.
            let text = ["Movies", "Music", "Movies", "Shows"][(n / 5) % 4];
            let input = egui::RawInput {
                time: Some(n as f64 / 60.0),
                ..Default::default()
            };
            let mut now = Vec::new();
            let mut out = ctx.run_ui(input, |ui| {
                now = layers(ui.ctx(), id, text, None, 13.0, 0.3);
            });
            out.textures_delta.clear();
            assert!(now.len() <= 4);
            assert_eq!(now.last().map(|l| l.0.as_str()), Some(text));
            for (name, y, show) in &now {
                if let Some((_, was_y, was_show)) = last.iter().find(|l| &l.0 == name) {
                    assert!((y - was_y).abs() < 6.0, "{n} {name}: {was_y} {y}");
                    assert!(
                        (show - was_show).abs() < 0.45,
                        "{n} {name}: {was_show} {show}"
                    );
                }
            }
            last = now;
        }
    }
}
