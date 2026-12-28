//! One way of moving for the whole app: menus and dialogs grow out of what opened them, new
//! content rises into place, and highlights travel to the new choice. Everything follows
//! "Reduce motion", and nothing asks for another frame once it has arrived.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{
    self, Align2, Area, Color32, Context, CursorIcon, Frame, Id, InnerResponse, Margin, Order,
    Popup, PopupCloseBehavior, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo,
    emath::{TSTransform, lerp},
    epaint::RectShape,
    vec2,
};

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

/// A row of choices whose highlight travels to the new one. Returns whether it changed.
pub fn tabs<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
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
    for (v, name) in options {
        // The bolder text decides, so that nothing moves when the choice changes.
        let g = ui
            .painter()
            .layout_no_wrap((*name).to_owned(), semibold(13.0), theme::text());
        let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 25.0, 32.0), Sense::click());
        if r.clicked() && v != value {
            *value = v.clone();
            changed = true;
        }
        let hover = ui.ctx().animate_bool(r.id, r.hovered());
        ui.painter().rect_filled(
            rect,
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
    let edge = |name: &str, to: f32| {
        ui.ctx()
            .animate_value_with_time(id.with(name), to, secs(0.2))
    };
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
        for (p, color, inside) in [
            (ui.painter(), theme::text(), false),
            (&under, theme::on_accent(), true),
        ] {
            if inside || outside {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    *name,
                    font.clone(),
                    color,
                );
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
}
