//! The Dynamic Island: one pill that morphs between navigation, search, messages and panels. At
//! the top of a window, and at the bottom where a thumb is, see `mobile`.

use crate::i18n::{tr, tr_with};
use std::collections::VecDeque;

use eframe::egui::{
    self, Area, Color32, Id, Order, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::models::Item;

use super::dashboard::{PAD, face};
use super::dialogs::DialogState;
use super::errand::{self, Errands};
use super::motion;
use super::symbol;
use super::widgets::{self as w, layout, line, round};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::playback::Playback;
use crate::sync::Sync;
use crate::theme::{self, Spring, regular, semibold};

mod mobile;
pub use mobile::{GAP, bar_rect, card, covered, thumb};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Hidden,
    Nav,
    Compact,
    Toast,
    /// Something that was sent off, see `errand`.
    Errand,
    Search,
    Panel(Panel),
}

impl Mode {
    /// The two shapes of a phone's dock.
    fn is_dock(self) -> bool {
        matches!(self, Self::Nav | Self::Compact)
    }
}

/// Contents of the expanded island.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Profile,
    Libraries,
    Music,
    Hosted,
}

impl Panel {
    fn width(self) -> f32 {
        match self {
            Self::Libraries => 340.0,
            _ => 470.0,
        }
    }
}

/// How long the old content takes to disappear while the shape is already changing.
const LEAVE: f64 = 0.07;

/// A place that moves less than this from one frame to the next is the same place settling, not a
/// new one to fly to.
const SETTLING: f32 = 24.0;

/// A picture that is part of several modes and travels between its places.
#[derive(Default)]
pub(super) struct Flyer {
    /// Where the visible content wants it, set anew every frame.
    pub slot: Option<Rect>,
    now: Option<[Spring; 3]>,
    /// Where the way began and where it leads.
    way: Option<(egui::Pos2, egui::Pos2)>,
    /// Where it was wanted in the frame before.
    goal: Option<egui::Pos2>,
    /// The ring of the button it sits in: how much the pointer is on it, and whether the keyboard
    /// is. It belongs to the picture and arrives with it.
    ring: Option<(f32, bool)>,
    /// How far it still has to go.
    away: f32,
}

impl Flyer {
    /// Returns where to paint it and whether it just appeared.
    /// It stays inside `bounds`, whose shape may change faster than the picture travels.
    fn step(&mut self, dt: f32, still: bool, bounds: Rect) -> Option<(Rect, bool)> {
        let Some(to) = self.slot.take() else {
            self.ring = None;
            self.away = 0.0;
            self.now = None;
            self.goal = None;
            return None;
        };
        let goal = [to.center().x, to.center().y, to.width()];
        // A slot that is itself springing is followed, or the picture would lag behind the rest.
        let settling = self.way.is_none()
            && self
                .goal
                .is_some_and(|g| g.distance(to.center()) < SETTLING);
        self.goal = Some(to.center());
        let moving = match &mut self.now {
            Some(s) if !still && !settling => {
                let mut moving = false;
                for (s, goal) in s.iter_mut().zip(goal) {
                    moving |= s.step(goal, dt);
                }
                moving
            }
            _ => {
                self.now = Some(goal.map(Spring::at));
                false
            }
        };
        let [x, mut y, size] = self.now?.map(|s| s.pos);
        let here = pos2(x, y);
        self.away = (to.center() - here).length();
        let from = match self.way {
            Some((from, goal)) if goal == to.center() => from,
            _ => here,
        };
        self.way = moving.then_some((from, to.center()));
        if moving {
            y -= motion::arc((here - from).length(), (to.center() - here).length());
        }
        let room = bounds.shrink(size / 2.0 + 4.0);
        let (x, y) = if moving && room.is_positive() {
            (
                x.clamp(room.left(), room.right()),
                y.clamp(room.top(), room.bottom()),
            )
        } else {
            (x, y)
        };
        Some((
            Rect::from_center_size(pos2(x, y), Vec2::splat(size)),
            moving,
        ))
    }
}

pub struct Island {
    width: Spring,
    height: Spring,
    mode: Mode,
    since: f64,
    /// Still visible while it fades out.
    leaving: Option<Mode>,
    pub(super) panel: Option<Panel>,
    pub(super) hosted: Option<DialogState>,
    /// The panel was opened from the dashboard, which is where "back" leads.
    pub(super) from_profile: bool,
    /// The panel was opened with the keyboard and wants the focus.
    pub(super) by_key: bool,
    /// Closing it gives the focus back to the button that opened it.
    pub(super) opened_by_key: bool,
    pub(super) return_focus: bool,
    pub(super) queue: bool,
    pub(super) quick: bool,
    pub(super) avatar: Flyer,
    pub(super) art: Flyer,
    /// Height of the current panel, known after its first frame.
    panel_height: f32,
    pub(super) toasts: VecDeque<(String, &'static str)>,
    toast_since: f64,
    toast_live: bool,
    compact: bool,
    pub search: String,
    focus_search: bool,
    nav_width: f32,
    errands: Errands,
    /// Where the bottom of the island is on a phone, which rides on the keyboard.
    floor: Option<Spring>,
}

/// A tab of the bar, painted after the highlight that travels between them.
struct Tab {
    rect: Rect,
    text: std::sync::Arc<egui::Galley>,
    color: Color32,
    on: bool,
    /// Smaller while it is held down.
    scale: f32,
}

/// One shared highlight that slides between the tabs. Each word turns dark exactly where the
/// highlight is, so none disappears while it passes.
fn highlight(ui: &Ui, under: egui::layers::ShapeIdx, tabs: Vec<Tab>) {
    let light = tabs.iter().find(|t| t.on).map(|t| {
        let id = Id::unique("island-highlight");
        let from = ui.max_rect().left();
        let left = motion::spring(ui.ctx(), id.with("x"), t.rect.left() - from) + from;
        let width = motion::spring(ui.ctx(), id.with("w"), t.rect.width());
        Rect::from_min_size(pos2(left, t.rect.top()), vec2(width, t.rect.height()))
    });
    let p = ui.painter();
    if let Some(light) = light {
        p.set(
            under,
            egui::epaint::RectShape::filled(light, 19.0, theme::accent()),
        );
    }
    for t in tabs {
        let at = t.rect.center() - t.text.size() * t.scale / 2.0;
        let paint = |p: &egui::Painter, color| {
            let mut shape = egui::epaint::TextShape::new(at, t.text.clone(), color)
                .with_override_text_color(color);
            if t.scale != 1.0 {
                // Scaled around its own corner.
                shape.transform(egui::emath::TSTransform::new(
                    at.to_vec2() * (1.0 - t.scale),
                    t.scale,
                ));
            }
            p.add(shape);
        };
        paint(p, t.color);
        if let Some(light) = light.filter(|l| l.intersects(t.rect)) {
            paint(
                &p.with_clip_rect(p.clip_rect().intersect(light)),
                theme::on_accent(),
            );
        }
    }
}

/// The places of the dock at the bottom of a phone.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    #[default]
    Home,
    Discover,
    Search,
    Library,
    You,
}

/// Where we are, for highlighting and the compact title.
pub struct Place<'a> {
    pub section: Section,
    /// A page that came from another, which the back button at the top leads to.
    pub back_button: bool,
    /// The page that shows what is playing, which needs no bar for it.
    pub player_page: bool,
    pub title: &'a str,
    /// Key of the active tab: `home` or a library id.
    pub tab: &'a str,
    pub searching: bool,
    pub video: bool,
    pub can_go_back: bool,
}

/// The text field of the search. The page below reads Enter from it.
pub fn search_id() -> Id {
    Id::unique("island-search")
}

/// Long enough to read.
fn toast_seconds(text: &str) -> f64 {
    2.2 + text.len() as f64 * 0.03
}

impl Default for Island {
    fn default() -> Self {
        Self {
            width: Spring::at(120.0),
            height: Spring::at(36.0),
            mode: Mode::Compact,
            since: 0.0,
            leaving: None,
            panel: None,
            hosted: None,
            from_profile: false,
            by_key: false,
            opened_by_key: false,
            return_focus: false,
            queue: false,
            quick: false,
            avatar: Flyer::default(),
            art: Flyer::default(),
            panel_height: 200.0,
            toasts: VecDeque::new(),
            toast_since: 0.0,
            toast_live: false,
            compact: false,
            search: String::new(),
            focus_search: false,
            nav_width: 600.0,
            errands: Errands::default(),
            floor: None,
        }
    }
}

impl Island {
    pub fn toast(&mut self, text: impl Into<String>, glyph: &'static str) {
        let mut text = text.into();
        if let Some(both) = crate::stupid::both(&text) {
            text = both;
        }
        if self.toasts.back().is_some_and(|(t, _)| *t == text) {
            return;
        }
        self.toasts.push_back((text, glyph));
        // Never let old news pile up.
        while self.toasts.len() > 3 {
            self.toasts.remove(1);
        }
    }

    /// Something is sent off with the button at `from`, whose symbol flies up here. `answer` ends
    /// it. For things that matter and take a moment, not for every click.
    pub fn send(&mut self, key: &str, doing: String, from: Option<Rect>, now: f64) {
        self.errands.send(key, doing, from, now);
    }

    pub fn answer(&mut self, key: &str, answer: Result<String, String>) {
        if !self.errands.answer(key, answer.clone()) {
            self.say(answer);
        }
    }

    fn say(&mut self, answer: Result<String, String>) {
        match answer {
            Ok(text) => self.toast(text, icon::CHECK_CIRCLE),
            Err(text) => self.toast(text, icon::WARNING_CIRCLE),
        }
    }

    /// Replaces a message of the same kind right away, e.g. while turning the volume.
    pub fn flash(&mut self, text: String, glyph: &'static str, now: f64) {
        self.toast_live = true;
        self.toasts.clear();
        self.toasts.push_back((text, glyph));
        self.toast_since = now - toast_seconds(&self.toasts[0].0) + 1.1;
    }

    /// Scrolling down gets the navigation out of the way. Call before pages consume the scroll.
    pub fn on_scroll(&mut self, delta: f32) {
        if delta < -1.0 {
            self.compact = true;
        } else if delta > 1.0 {
            self.compact = false;
        }
    }

    pub fn open_search(&mut self) {
        self.focus_search = true;
    }

    fn toast_showing(&mut self, now: f64) -> bool {
        while let Some((text, _)) = self.toasts.front() {
            let seconds = toast_seconds(text);
            if !self.toast_live {
                self.toast_live = true;
                self.toast_since = now;
            }
            if now - self.toast_since < seconds {
                return true;
            }
            self.toasts.pop_front();
            self.toast_live = false;
        }
        self.toast_live = false;
        false
    }

    fn pick_mode(
        &mut self,
        toast: bool,
        errand: bool,
        place: &Place,
        audio: bool,
        elsewhere: bool,
    ) -> Mode {
        if place.video {
            self.return_focus = false;
            self.opened_by_key = false;
        }
        if place.video || (self.panel == Some(Panel::Music) && !audio) {
            self.close();
        }
        match self.panel {
            // Messages must not take away what somebody is working with.
            Some(p) => {
                self.compact = false;
                Mode::Panel(p)
            }
            None if errand && !place.video => Mode::Errand,
            None if toast => Mode::Toast,
            None if place.video => Mode::Hidden,
            None if place.searching => Mode::Search,
            // Typing somewhere else needs the room.
            None if elsewhere => Mode::Hidden,
            None if self.compact => Mode::Compact,
            None => Mode::Nav,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        cx: &mut Cx,
        pb: &mut Playback,
        sync: &Sync,
        place: &Place,
    ) {
        let screen = ctx.content_rect();
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt));
        let still = cx.cfg.reduce_motion;
        // Whoever navigates by keyboard needs to see where the focus goes.
        self.compact &= !ctx.input(|i| i.key_pressed(egui::Key::Tab));
        let toast = self.toast_showing(now);
        for unseen in self.errands.step(now, self.panel.is_some() || place.video) {
            self.say(unseen);
        }
        self.errands.wake(ctx, now);
        let errand = self.errands.shown(now).is_some();
        let phone = super::TOUCH;
        // On a phone news float above the island, which stays where it can be used.
        let takes_over = !phone;
        let elsewhere =
            phone && ctx.egui_wants_keyboard_input() && !ctx.memory(|m| m.has_focus(search_id()));
        let mode = self.pick_mode(
            toast && takes_over,
            errand && takes_over,
            place,
            pb.is_audio(),
            elsewhere,
        );
        if self.errands.lands(now) && !still {
            // It gives way where it is hit and gets wider for a moment.
            self.height.kick(190.0);
            self.width.kick(420.0);
        }
        if mode != self.mode {
            // The dock only changes its shape as a page scrolls: its content stays.
            if !(phone && self.mode.is_dock() && mode.is_dock()) {
                self.leaving = (!still).then_some(self.mode);
                self.since = now;
            }
            self.mode = mode;
        }
        if toast {
            let end = self.toast_since + self.toasts.front().map_or(0.0, |t| toast_seconds(&t.0));
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((end - now).max(0.02)));
        }
        let age = now - self.since;
        if age >= LEAVE {
            self.leaving = None;
        }
        let shown = self.leaving.unwrap_or(mode);
        let audio = pb.is_audio();
        let max = if phone {
            screen.size() - Vec2::splat(2.0 * GAP)
        } else {
            vec2(screen.width() - 32.0, screen.height() - 28.0)
        };
        let size_of = |mode: Mode| {
            let measure = ctx.layer_painter(egui::LayerId::background());
            let size = match mode {
                Mode::Hidden => vec2(90.0, 0.0),
                Mode::Nav if phone => vec2(self.nav_width, mobile::DOCK),
                Mode::Compact if phone => vec2(self.nav_width, mobile::COMPACT),
                Mode::Search if phone => vec2(560.0, mobile::FIELD),
                Mode::Panel(_) if phone => vec2(480.0, self.panel_height),
                Mode::Nav => vec2(self.nav_width, 54.0),
                Mode::Compact => {
                    let g = layout(
                        &measure,
                        place.title,
                        semibold(13.5),
                        theme::text(),
                        260.0,
                        1,
                    );
                    vec2(g.size().x + 64.0 + if audio { 34.0 } else { 0.0 }, 38.0)
                }
                Mode::Toast => {
                    let text = self.toasts.front().map_or("", |t| t.0.as_str());
                    let g = layout(&measure, text, semibold(14.0), theme::text(), 560.0, 5);
                    vec2(g.size().x + 74.0, g.size().y + 28.0)
                }
                Mode::Errand => {
                    let text = self.errands.first().map_or("", |e| e.text());
                    let g = layout(&measure, text, semibold(14.0), theme::text(), 520.0, 3);
                    let company = if self.errands.long(now).is_some() {
                        44.0
                    } else {
                        0.0
                    };
                    vec2(g.size().x + 78.0 + company, g.size().y + 32.0)
                }
                Mode::Search => vec2(560.0, 58.0),
                Mode::Panel(p) => vec2(p.width(), self.panel_height),
            };
            size.min(max)
        };
        let target = size_of(mode);
        let moving = if still {
            (self.width, self.height) = (Spring::at(target.x), Spring::at(target.y));
            false
        } else {
            let a = self.width.step(target.x, dt);
            let b = self.height.step(target.y, dt);
            a || b
        };
        if moving || self.leaving.is_some() {
            ctx.request_repaint();
        }
        let size = vec2(self.width.pos.max(0.0), self.height.pos.max(0.0));
        if mode == Mode::Hidden && size.y < 2.0 {
            return;
        }
        // The keyboard moves the floor. What comes in steps is followed, a jump is eased.
        let floor = if phone {
            let goal = screen.bottom() - GAP;
            let floor = self.floor.get_or_insert(Spring::at(goal));
            if still || (goal - floor.pos).abs() < 64.0 {
                *floor = Spring::at(goal);
            } else if floor.step(goal, dt) {
                ctx.request_repaint();
            }
            floor.pos
        } else {
            0.0
        };
        let top = |height: f32| {
            if phone {
                floor - height
            } else {
                screen.top() + 14.0
            }
        };
        let rect = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, top(size.y)), size);
        // Content belongs to the final size and hangs from the top edge, so it never jumps.
        let content_size = size_of(shown);
        // Aims at where the island will have its symbol, not at where that is right now.
        let open = size_of(Mode::Errand);
        let goal = pos2(
            screen.center().x - open.x / 2.0 + 29.0,
            rect.top() + open.y / 2.0,
        );
        // On a phone it hangs from the bottom edge instead, which is the one that stays. The dock
        // is laid out in the shape as it is now, so that what is on it moves with its ground.
        let content_size = if phone && shown.is_dock() {
            vec2(content_size.x, size.y)
        } else {
            content_size
        };
        let inner = Rect::from_min_size(
            pos2(
                rect.center().x - content_size.x / 2.0,
                if phone {
                    rect.bottom() - content_size.y
                } else {
                    rect.top()
                },
            ),
            content_size,
        );
        if phone
            && matches!(mode, Mode::Nav | Mode::Compact | Mode::Search)
            && pb.is_audio()
            && !place.player_page
        {
            self.music_bar(ctx, cx, pb);
        }
        let opacity = match self.leaving {
            _ if still => 1.0,
            Some(_) => 1.0 - (age / LEAVE) as f32,
            None => theme::ease_out((age - LEAVE) as f32 / 0.2),
        };
        if opacity < 1.0 {
            ctx.request_repaint();
        }
        // Panels animate their elements on their own.
        let t = if still {
            f32::MAX
        } else {
            (age - LEAVE) as f32
        };
        let layer = Area::new(Id::unique("island"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false);
        let area = layer.show(ctx, |ui| {
            let (rect, body) = ui.allocate_exact_size(size, Sense::click());
            let radius = (size.y / 2.0).min(28.0);
            let p = ui.painter();
            let shadow = egui::Shadow {
                offset: [0, if phone { 2 } else { 6 }],
                blur: 26,
                spread: 0,
                color: Color32::from_black_alpha(170),
            };
            p.add(shadow.as_shape(rect, radius));
            let cute = super::cute::on();
            let (fill, edge) = if cute {
                let edge = theme::alpha(theme::accent(), 0.7);
                (theme::alpha(theme::bg(), 0.98), edge)
            } else {
                let fill = Color32::from_rgba_unmultiplied(10, 10, 12, 250);
                (fill, Color32::from_white_alpha(30))
            };
            // Only where there is room above, and not on a large panel.
            if cute && rect.top() >= 10.0 && size.y < 90.0 && size.x > 120.0 {
                let free = p.clone().with_clip_rect(rect.expand(24.0));
                super::cute::ears(&free, rect, fill);
            }
            p.rect_filled(rect, radius, fill);
            p.rect_stroke(rect, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
            let clip = rect.intersect(ui.clip_rect());
            let top = ui.painter().with_clip_rect(clip);
            let max_rect = match shown {
                Mode::Panel(_) => inner.shrink(PAD).with_max_y(screen.bottom()),
                _ => inner,
            };
            let mut content = ui.new_child(
                UiBuilder::new()
                    .id_salt(("island", format!("{shown:?}")))
                    .max_rect(max_rect),
            );
            content.set_clip_rect(clip);
            if self.leaving.is_some() || !matches!(shown, Mode::Panel(_)) {
                // While the picture crosses the bar on its way back, what is under it waits.
                let clear = if shown == Mode::Nav && !still {
                    1.0 - 0.85 * ((self.avatar.away - 40.0) / 240.0).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                content.set_opacity(opacity * clear);
            }
            let ui = &mut content;
            match shown {
                Mode::Hidden => {}
                Mode::Nav if phone => self.dock(ui, cx, sync, place, false),
                Mode::Compact if phone => self.dock(ui, cx, sync, place, true),
                Mode::Nav => self.nav(ui, cx, pb, sync, place),
                Mode::Compact => self.small(ui, pb, place),
                Mode::Toast => self.message(ui),
                Mode::Errand => self.errand(ui, now),
                Mode::Search => self.search_field(ui, cx),
                Mode::Panel(p) => {
                    let mut panel = |island: &mut Self, ui: &mut Ui| match p {
                        Panel::Profile => island.profile(ui, cx, sync, t),
                        Panel::Libraries => island.libraries(ui, cx, t),
                        Panel::Music => island.music(ui, cx, pb, t),
                        Panel::Hosted => island.hosted(ui, cx, pb, sync, t),
                    };
                    let height = if phone {
                        // A sheet that is taller than the screen scrolls.
                        let room = screen.height() - 2.0 * (GAP + PAD);
                        let scrolled = egui::ScrollArea::vertical()
                            .id_salt("sheet")
                            .max_height(room)
                            .min_scrolled_height(room)
                            .auto_shrink([false, true])
                            .show(ui, |ui| panel(self, ui));
                        super::touch::page(ui, &scrolled);
                        scrolled.content_size.y.min(room) + 2.0 * PAD
                    } else {
                        panel(self, ui);
                        ui.min_rect().height() + 2.0 * PAD
                    };
                    if self.leaving.is_none() && (height - self.panel_height).abs() > 0.5 {
                        self.panel_height = height;
                        ui.ctx().request_repaint();
                    }
                }
            }
            let fresh = |flyer: &Flyer| if flyer.now.is_none() { opacity } else { 1.0 };
            let (a, b) = (fresh(&self.avatar), fresh(&self.art));
            if let Some((rect, moving)) = self.avatar.step(dt, still, rect) {
                let mut p = top.clone();
                p.multiply_opacity(a);
                face(&p, cx, rect);
                if let Some((hover, focus)) = self.avatar.ring.take() {
                    let radius = rect.width() / 2.0;
                    let edge = Color32::from_white_alpha((hover * 160.0) as u8);
                    p.circle_stroke(rect.center(), radius + 2.5, Stroke::new(1.5, edge));
                    if focus {
                        let edge = Stroke::new(2.0, theme::accent());
                        p.circle_stroke(rect.center(), radius + 4.0, edge);
                    }
                }
                if moving {
                    ctx.request_repaint();
                }
            }
            if let Some((rect, moving)) = self.art.step(dt, still, rect)
                && let Some(c) = &pb.current
            {
                let mut p = top.clone();
                p.multiply_opacity(b);
                let radius = rect.width() * 0.22;
                cx.images
                    .paint(&p, cx.client, rect, c.item.poster().as_ref(), radius);
                if let Some((_, true)) = self.art.ring.take() {
                    w::focus_ring_at(&p, rect, radius);
                }
                if moving {
                    ctx.request_repaint();
                }
            }
            body
        });
        let goal = if phone {
            if place.back_button && self.panel.is_none() && !place.video && !place.searching {
                Self::back_button(ctx, cx);
            }
            if place.video {
                goal
            } else {
                self.above(ctx, rect, toast, now, still)
            }
        } else {
            goal
        };
        self.errands.fly(ctx, goal, now);
        // The click that closes a panel closes it and nothing more.
        if matches!(mode, Mode::Panel(_)) {
            Area::new(Id::unique("island-shield"))
                .order(Order::Middle)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                });
        }
        if !phone && toast && matches!(mode, Mode::Panel(_)) {
            self.bubble(
                ctx,
                rect,
                if still {
                    1.0
                } else {
                    (now - self.toast_since) as f32
                },
            );
        }
        match mode {
            // Not under a finger: what it is about to tap would move away.
            Mode::Compact
                if !phone && (area.response.contains_pointer() || area.inner.clicked()) =>
            {
                self.compact = false
            }
            Mode::Toast if area.inner.clicked() => {
                self.toasts.clear();
            }
            Mode::Panel(_) => {
                let outside = ctx.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
                });
                if outside && age > 0.2 && !egui::Popup::is_any_open(ctx) {
                    self.close();
                    // The pointer is somewhere else by now.
                    self.return_focus = false;
                }
            }
            _ => {}
        }
    }

    fn nav(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync, place: &Place) {
        let full = ui.max_rect();
        let screen = ui.ctx().content_rect().width() - 32.0;
        let views: Vec<Item> = cx.views.to_vec();
        let row = ui.scope_builder(
            UiBuilder::new().max_rect(full.shrink2(vec2(8.0, 0.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if place.can_go_back
                        && round(ui, icon::ARROW_LEFT, tr("Back (Alt+←)"), 38.0, true).clicked()
                    {
                        cx.act(Action::Back);
                    }
                    // Everything besides tabs takes about 250 points.
                    let fixed = 262.0
                        + if pb.is_audio() { 48.0 } else { 0.0 }
                        + if sync.active() { 40.0 } else { 0.0 }
                        + if cx.cfg.tor.enabled { 40.0 } else { 0.0 }
                        + if place.can_go_back { 40.0 } else { 0.0 };
                    let mut room = screen - fixed;
                    // The highlight lies under the words and is painted once all are placed.
                    let under = ui.painter().add(egui::Shape::Noop);
                    let mut tabs = Vec::new();
                    if self.tab(ui, "home", tr("Home"), place, &mut room, &mut tabs) {
                        cx.go(Route::Home);
                    }
                    let mut rest = Vec::new();
                    for v in &views {
                        if room > 60.0 && self.fits(ui, &v.name, room) {
                            if self.tab(ui, &v.id, &v.name, place, &mut room, &mut tabs) {
                                w::activate(cx, v);
                            }
                        } else {
                            rest.push(v);
                        }
                    }
                    highlight(ui, under, tabs);
                    if !rest.is_empty()
                        && round(ui, icon::CARET_DOWN, tr("All libraries"), 34.0, false).clicked()
                    {
                        self.open(ui.ctx(), Panel::Libraries);
                    }
                    ui.add_space(6.0);
                    if round(
                        ui,
                        icon::MAGNIFYING_GLASS,
                        tr("Search (Ctrl+F)"),
                        38.0,
                        place.searching,
                    )
                    .clicked()
                    {
                        cx.go(Route::Search);
                    }
                    let explore = round(ui, icon::COMPASS, tr("Discover"), 38.0, false);
                    if explore.clicked() {
                        cx.go(Route::Explore);
                    }
                    if round(
                        ui,
                        icon::HEART,
                        tr("Favorites"),
                        38.0,
                        place.tab == "favorites",
                    )
                    .clicked()
                    {
                        cx.go(Route::Favorites);
                    }
                    super::update::badge(ui, cx);
                    if cx.cfg.tor.enabled && super::tor::badge(ui).clicked() {
                        self.host(Dialog::Tor, false);
                    }
                    if let Some(g) = &sync.group {
                        let r = round(ui, icon::USERS_THREE, &g.group_name, 38.0, true);
                        let dot = r.rect.center() + vec2(11.0, -10.0);
                        ui.painter().circle_filled(dot, 3.5, theme::green());
                        if r.clicked() {
                            self.host(Dialog::SyncPlay, false);
                        }
                    }
                    if pb.is_audio() {
                        self.music_dot(ui, pb);
                    }
                    self.avatar(ui);
                })
            },
        );
        let wanted = row.inner.response.rect.width() + 16.0;
        if (wanted - self.nav_width).abs() > 0.5 {
            self.nav_width = wanted;
            ui.ctx().request_repaint();
        }
    }

    fn fits(&self, ui: &Ui, text: &str, room: f32) -> bool {
        layout(ui.painter(), text, semibold(13.5), theme::text(), 170.0, 1)
            .size()
            .x
            + 30.0
            < room
    }

    fn tab(
        &self,
        ui: &mut Ui,
        key: &str,
        text: &str,
        place: &Place,
        room: &mut f32,
        tabs: &mut Vec<Tab>,
    ) -> bool {
        let on = place.tab == key;
        let g = layout(ui.painter(), text, semibold(13.5), theme::text(), 170.0, 1);
        let size = vec2(g.size().x + 28.0, 38.0);
        *room -= size.x + 2.0;
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        let hover = ui.ctx().animate_bool(r.id, r.hovered());
        let color = theme::muted().lerp_to_gamma(Color32::WHITE, hover);
        let scale = 1.0 - 0.06 * motion::press(&r);
        tabs.push(Tab {
            rect,
            text: g,
            color,
            on,
            scale,
        });
        w::focus_ring(ui.painter(), &r, rect.shrink(2.0), 17.0);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, text));
        r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn music_dot(&mut self, ui: &mut Ui, pb: &Playback) {
        let Some(c) = &pb.current else { return };
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        let art = Rect::from_center_size(rect.center(), Vec2::splat(32.0));
        self.art.slot = Some(art);
        self.art.ring = Some((0.0, r.has_focus()));
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                tr_with("Now playing: {name}", &[("name", &c.item.name)]),
            )
        });
        if r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&c.item.name)
            .clicked()
        {
            self.open(ui.ctx(), Panel::Music);
        }
    }

    fn avatar(&mut self, ui: &mut Ui) {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        let circle = Rect::from_center_size(rect.center(), Vec2::splat(32.0));
        self.avatar.slot = Some(circle);
        if std::mem::take(&mut self.return_focus) {
            r.request_focus();
            ui.ctx().request_repaint();
        }
        let t = ui.ctx().animate_bool(r.id, r.hovered());
        self.avatar.ring = Some((t, r.has_focus()));
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Account and settings"))
        });
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.open(ui.ctx(), Panel::Profile);
        }
    }

    fn small(&mut self, ui: &mut Ui, pb: &Playback, place: &Place) {
        let r = ui.max_rect();
        let p = ui.painter().clone();
        let mut x = r.left() + 32.0;
        if pb.is_audio() {
            let art =
                Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), Vec2::splat(24.0));
            self.art.slot = Some(art);
            w::equalizer(
                &p,
                pos2(r.right() - 22.0, r.center().y),
                theme::green(),
                !pb.state.paused,
            );
            x += 14.0;
        }
        line(
            &p,
            pos2(x, r.center().y - 8.5),
            place.title,
            semibold(13.5),
            theme::text(),
            260.0,
        );
    }

    fn errand(&self, ui: &Ui, now: f64) {
        let Some(e) = self.errands.shown(now) else {
            return;
        };
        let r = ui.max_rect();
        let p = ui.painter();
        errand::state(p, pos2(r.left() + 29.0, r.center().y), e, now);
        if let Some(since) = self.errands.long(now) {
            let feet = pos2(r.right() - 34.0, r.center().y + 15.0);
            super::poring::beside(p, feet, since);
        }
        let at = pos2(r.left() + 52.0, r.center().y);
        let g = layout(p, e.text(), semibold(14.0), theme::text(), 520.0, 3);
        if g.rows.len() > 1 {
            p.galley(at - vec2(0.0, g.size().y / 2.0), g, theme::text());
        } else {
            let id = Id::unique("island-errand");
            motion::morph(p, id, at, e.text(), semibold(14.0), theme::text());
        }
    }

    fn message(&self, ui: &Ui) {
        let Some((text, glyph)) = self.toasts.front() else {
            return;
        };
        let r = ui.max_rect();
        let p = ui.painter();
        symbol::paint(
            p,
            pos2(r.left() + 28.0, r.center().y),
            glyph,
            regular(20.0),
            theme::text(),
        );
        let g = layout(
            p,
            text,
            semibold(14.0),
            theme::text(),
            (r.width() - 70.0).max(40.0),
            5,
        );
        p.galley(
            pos2(r.left() + 48.0, r.center().y - g.size().y / 2.0),
            g,
            theme::text(),
        );
    }

    fn search_field(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let r = ui.max_rect();
        ui.scope_builder(
            UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    if round(ui, icon::ARROW_LEFT, tr("Back (Esc)"), 38.0, true).clicked() {
                        cx.act(Action::Back);
                    }
                    let id = search_id();
                    let edit = egui::TextEdit::singleline(&mut self.search)
                        .id(id)
                        .hint_text(
                            RichText::new(tr("Movies, shows, people, music…"))
                                .color(theme::faint()),
                        )
                        .frame(egui::Frame::NONE)
                        .font(regular(16.0))
                        .align(egui::Align2::LEFT_CENTER)
                        .desired_width(r.width() - 130.0)
                        .min_size(vec2(0.0, 40.0));
                    let edit = ui.add(edit);
                    edit.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Search"))
                    });
                    if std::mem::take(&mut self.focus_search) {
                        edit.request_focus();
                        // Typing replaces the last search.
                        let mut state =
                            egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                        let all = egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(self.search.chars().count()),
                        );
                        state.cursor.set_char_range(Some(all));
                        state.store(ui.ctx(), id);
                    }
                    if !self.search.is_empty()
                        && round(ui, icon::X, tr("Clear"), 34.0, false).clicked()
                    {
                        self.search.clear();
                        edit.request_focus();
                    }
                });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect::from_min_max(pos2(-1000.0, -1000.0), pos2(1000.0, 1000.0));

    fn at(x: f32) -> Rect {
        Rect::from_center_size(pos2(x, 0.0), Vec2::splat(32.0))
    }

    fn step(f: &mut Flyer, x: f32) -> f32 {
        f.slot = Some(at(x));
        f.step(1.0 / 60.0, false, BOUNDS).unwrap().0.center().x
    }

    #[test]
    fn a_picture_keeps_to_a_slot_that_is_settling_and_flies_to_a_new_one() {
        let mut f = Flyer::default();
        assert_eq!(step(&mut f, 0.0), 0.0);
        for x in [6.0, 11.0, 14.0, 15.0] {
            assert_eq!(step(&mut f, x), x);
        }
        let first = step(&mut f, 200.0);
        assert!(first > 15.0 && first < 100.0, "jumped to {first}");
        // Once on its way it flies on, however little the goal moves.
        assert!(step(&mut f, 201.0) < 150.0);
        for _ in 0..120 {
            step(&mut f, 201.0);
        }
        assert_eq!(step(&mut f, 201.0), 201.0);
    }

    #[test]
    fn only_the_dock_changes_shape_without_changing_content() {
        assert!(Mode::Nav.is_dock() && Mode::Compact.is_dock());
        assert!(!Mode::Search.is_dock() && !Mode::Panel(Panel::Profile).is_dock());
    }
}
