//! The island where a thumb is: a dock at the bottom that grows into the search field and into the
//! sheets, with what is new splitting off above it. See `docs/ANDROID-UX.md`.

use std::time::Duration;

use eframe::egui::{
    self, Area, Color32, Id, Order, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::{Island, Panel, Place, Section, errand, motion, symbol};
use crate::cx::{Action, Cx, Route};
use crate::i18n::tr;
use crate::playback::Playback;
use crate::sync::Sync;
use crate::theme::{self, regular, semibold};
use crate::ui::widgets::{self as w, layout, line};

/// Between the island and the edges of the screen.
pub const GAP: f32 = 8.0;
pub const DOCK: f32 = 64.0;
/// While a page is scrolled down.
pub const COMPACT: f32 = 52.0;
pub const FIELD: f32 = 56.0;
/// What is playing, above the dock.
pub const BAR: f32 = 64.0;
/// A slot of the dock: wide enough for any thumb.
const SLOT: f32 = 56.0;
const ENDS: f32 = 6.0;

/// Where the bar of what is playing sits: on the dock.
pub fn bar_rect(screen: Rect) -> Rect {
    let width = (screen.width() - 2.0 * GAP).min(480.0);
    let bottom = screen.bottom() - GAP - DOCK - GAP;
    let min = pos2(screen.center().x - width / 2.0, bottom - BAR);
    Rect::from_min_size(min, vec2(width, BAR))
}

/// Where the picture of a film that is playing small goes within the bar.
pub fn thumb(bar: Rect) -> Rect {
    Rect::from_min_size(bar.min, vec2(BAR * 16.0 / 9.0, BAR))
}

/// How much of the bottom of a page lies under the dock, the field of the search or the bar.
pub fn covered(bar: bool) -> f32 {
    DOCK + 2.0 * GAP + if bar { BAR + GAP } else { 0.0 }
}

const SLOTS: [Section; 5] = [
    Section::Home,
    Section::Discover,
    Section::Search,
    Section::Library,
    Section::You,
];

fn face_of(section: Section) -> (&'static str, &'static str) {
    match section {
        Section::Home => (icon::HOUSE, tr("Home")),
        Section::Discover => (icon::COMPASS, tr("Discover")),
        Section::Search => (icon::MAGNIFYING_GLASS, tr("Search")),
        Section::Library => (icon::SQUARES_FOUR, tr("Libraries")),
        Section::You => (icon::USER, tr("Account")),
    }
}

impl Island {
    /// The five places of the app. The one that is open widens into a capsule with its name, and
    /// the light flows over to it.
    pub(super) fn dock(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        sync: &Sync,
        place: &Place,
        compact: bool,
    ) {
        let full = ui.max_rect();
        let id = Id::unique("dock");
        let active = place.section;
        let names: Vec<_> = (SLOTS.iter())
            .map(|s| {
                let name = face_of(*s).1;
                layout(ui.painter(), name, semibold(13.5), theme::text(), 130.0, 1)
            })
            .collect();
        let named = |i: usize| SLOTS[i] == active && !compact;
        let goal: Vec<f32> = (0..SLOTS.len())
            .map(|i| {
                if named(i) {
                    SLOT + names[i].size().x + 8.0
                } else {
                    SLOT
                }
            })
            .collect();
        self.nav_width = goal.iter().sum::<f32>() + 2.0 * ENDS;
        let widths: Vec<f32> = (0..SLOTS.len())
            .map(|i| motion::spring(ui.ctx(), id.with(("slot", i)), goal[i]))
            .collect();
        let mut x = full.center().x - widths.iter().sum::<f32>() / 2.0;
        let mut rects = Vec::with_capacity(SLOTS.len());
        for width in &widths {
            let min = pos2(x, full.top());
            rects.push(Rect::from_min_size(min, vec2(*width, full.height())));
            x += width;
        }

        let under = ui.painter().add(egui::Shape::Noop);
        let tall = (full.height() - 16.0).max(36.0);
        let light = SLOTS.iter().position(|s| *s == active).map(|i| {
            let slot = rects[i].shrink2(vec2(2.0, (full.height() - tall) / 2.0));
            let from = full.center().x;
            let left = motion::spring(ui.ctx(), id.with("x"), slot.left() - from) + from;
            let width = motion::spring(ui.ctx(), id.with("w"), slot.width());
            Rect::from_min_size(pos2(left, slot.top()), vec2(width, slot.height()))
        });
        if let Some(light) = light {
            let round = light.height() / 2.0;
            let shape = egui::epaint::RectShape::filled(light, round, theme::accent());
            ui.painter().set(under, shape);
        }

        let mut tapped = None;
        for (i, section) in SLOTS.into_iter().enumerate() {
            let (glyph, name) = face_of(section);
            let rect = rects[i];
            let r = ui.interact(rect, id.with(("hit", i)), Sense::click());
            let scale = 1.0 - 0.1 * motion::press(&r);
            let shown =
                motion::spring(ui.ctx(), id.with(("name", i)), f32::from(named(i)) * 100.0) / 100.0;
            // The symbol stays in the middle of its slot and moves left as the name comes.
            let spare = (names[i].size().x + 8.0) * shown / 2.0;
            let at = pos2(rect.center().x - spare, rect.center().y);
            if section == Section::You {
                let face = Rect::from_center_size(at, Vec2::splat(28.0 * scale));
                self.avatar.slot = Some(face);
                self.avatar.ring = Some((0.0, r.has_focus()));
            }
            let paint = |p: &egui::Painter, color: Color32| {
                if section != Section::You {
                    symbol::paint(p, at, glyph, regular(23.0 * scale), color);
                }
                if shown > 0.05 {
                    let top = rect.center().y - names[i].size().y / 2.0;
                    let mut p = p.clone();
                    p.multiply_opacity(shown.min(1.0));
                    let text = pos2(at.x + 18.0, top);
                    let galley = names[i].clone();
                    p.add(
                        egui::epaint::TextShape::new(text, galley, color)
                            .with_override_text_color(color),
                    );
                }
            };
            let clip = ui.painter().clip_rect().intersect(rect);
            paint(&ui.painter().with_clip_rect(clip), theme::muted());
            if let Some(light) = light.filter(|l| l.intersects(rect)) {
                paint(
                    &ui.painter().with_clip_rect(clip.intersect(light)),
                    theme::on_accent(),
                );
            }
            w::focus_ring(ui.painter(), &r, rect.shrink(4.0), 22.0);
            r.widget_info(|| {
                let role = egui::Role::RadioButton;
                egui::WidgetInfo::selected(role, true, section == active, name)
            });
            if r.clicked() {
                tapped = Some(section);
            }
        }

        // Dots on the account for what runs beside everything else.
        let dots = [
            cx.cfg.tor.enabled.then(theme::lilac),
            sync.active().then(theme::green),
        ];
        let you = rects[SLOTS.len() - 1];
        for (n, color) in dots.into_iter().flatten().enumerate() {
            let at = you.center() + vec2(13.0 - 9.0 * n as f32, -14.0);
            ui.painter().circle_filled(at, 3.5, color);
        }

        match tapped {
            Some(Section::Home) => cx.go(Route::Home),
            // A place of the dock starts over from Home, so that back leads there.
            Some(Section::Discover) if active != Section::Discover => {
                cx.go(Route::Home);
                cx.go(Route::Explore);
            }
            Some(Section::Search) => cx.go(Route::Search),
            Some(Section::Library) => self.open(ui.ctx(), Panel::Libraries),
            Some(Section::You) => self.open(ui.ctx(), Panel::Profile),
            _ => {}
        }
    }

    /// What is new, as a pill of its own above the island, which stays usable. Returns where its
    /// symbol is.
    pub(super) fn above(
        &mut self,
        ctx: &egui::Context,
        island: Rect,
        toast: bool,
        now: f64,
        still: bool,
    ) -> egui::Pos2 {
        let screen = ctx.content_rect();
        let room = (screen.width() - 2.0 * GAP).min(480.0);
        let sent = self.errands.shown(now);
        let text = match &sent {
            Some(e) => Some(e.text().to_owned()),
            None if toast => self.toasts.front().map(|t| t.0.clone()),
            None => None,
        };
        let age = if sent.is_some() {
            1.0
        } else {
            ((now - self.toast_since) / 0.22) as f32
        };
        let k = motion::spring(
            ctx,
            Id::unique("above"),
            if text.is_some() { 100.0 } else { 0.0 },
        ) / 100.0;
        let mut symbol_at = pos2(screen.center().x, island.top() - 30.0);
        let Some(text) = text else {
            return symbol_at;
        };
        if age < 1.0 {
            ctx.request_repaint();
        }
        let k = if still { 1.0 } else { k.clamp(0.0, 1.0) };
        let measure = ctx.layer_painter(egui::LayerId::background());
        let g = layout(
            &measure,
            &text,
            semibold(14.0),
            theme::text(),
            room - 74.0,
            4,
        );
        let size = vec2(g.size().x + 70.0, (g.size().y + 24.0).max(46.0));
        let bottom = island.top() - GAP + (1.0 - k) * 24.0;
        // Over a sheet that fills the screen it lies on the sheet.
        let top = (bottom - size.y).max(screen.top() + GAP);
        let min = pos2(screen.center().x - size.x / 2.0, top);
        let rect = Rect::from_min_size(min, size);
        symbol_at = pos2(rect.left() + 28.0, rect.center().y);
        let area = Area::new(Id::unique("island-above"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false);
        let tapped = area.show(ctx, |ui| {
            let (rect, r) = ui.allocate_exact_size(size, Sense::click());
            ui.set_opacity(k);
            let p = ui.painter();
            p.rect(
                rect,
                23.0,
                Color32::from_rgb(18, 18, 21),
                Stroke::new(1.0, Color32::from_white_alpha(34)),
                StrokeKind::Inside,
            );
            match sent {
                Some(e) => errand::state(p, symbol_at, e, now),
                None => {
                    let glyph = self.toasts.front().map_or(icon::INFO, |t| t.1);
                    symbol::paint(p, symbol_at, glyph, regular(20.0), theme::text());
                }
            }
            let at = pos2(rect.left() + 50.0, rect.center().y - g.size().y / 2.0);
            p.galley(at, g, theme::text());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
            r.clicked()
        });
        if tapped.inner && toast {
            self.toasts.clear();
        }
        symbol_at
    }

    /// Back, at the top left of a page that came from another. The system's gesture does the same.
    pub(super) fn back_button(ctx: &egui::Context, cx: &mut Cx) {
        let at = ctx.content_rect().min + vec2(GAP, 6.0);
        let area = Area::new(Id::unique("back"))
            .order(Order::Foreground)
            .fixed_pos(at)
            .constrain(false);
        let clicked = area.show(ctx, |ui| {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
            let scale = 1.0 - 0.1 * motion::press(&r);
            let p = ui.painter();
            p.circle_filled(rect.center(), 21.0 * scale, Color32::from_black_alpha(190));
            symbol::paint(
                p,
                rect.center(),
                icon::ARROW_LEFT,
                regular(21.0 * scale),
                Color32::WHITE,
            );
            w::focus_ring(p, &r, rect, 22.0);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Back")));
            r.clicked()
        });
        if clicked.inner {
            cx.act(Action::Back);
        }
    }

    /// Music that plays, on the dock. A tap opens it.
    pub(super) fn music_bar(&mut self, ctx: &egui::Context, cx: &mut Cx, pb: &mut Playback) {
        let Some(item) = pb.current.as_ref().map(|c| c.item.clone()) else {
            return;
        };
        let bar = bar_rect(ctx.content_rect());
        let area = Area::new(Id::unique("music-bar"))
            .order(Order::Foreground)
            .fixed_pos(bar.min)
            .constrain(false);
        area.show(ctx, |ui| {
            let (rect, r) = ui.allocate_exact_size(bar.size(), Sense::click());
            card(ui.painter(), rect);
            let art = Rect::from_center_size(
                pos2(rect.left() + 34.0, rect.center().y),
                Vec2::splat(48.0),
            );
            let p = ui.painter().clone();
            cx.images
                .paint(&p, cx.client, art, item.poster().as_ref(), 11.0);
            let x = art.right() + 12.0;
            let room = rect.right() - 108.0 - x;
            let y = rect.center().y;
            line(
                &p,
                pos2(x, y - 18.0),
                &item.name,
                semibold(14.0),
                theme::text(),
                room,
            );
            let artist = item.artist_line();
            line(
                &p,
                pos2(x, y + 2.0),
                &artist,
                regular(12.5),
                theme::muted(),
                room,
            );
            let mut play = ui.new_child(egui::UiBuilder::new().id_salt("play").max_rect(
                Rect::from_center_size(pos2(rect.right() - 78.0, y), Vec2::splat(44.0)),
            ));
            crate::ui::now_playing::play_button(&mut play, pb, 44.0);
            let mut next = ui.new_child(egui::UiBuilder::new().id_salt("next").max_rect(
                Rect::from_center_size(pos2(rect.right() - 28.0, y), Vec2::splat(44.0)),
            ));
            if w::round(&mut next, icon::SKIP_FORWARD, tr("Next (N)"), 44.0, false).clicked() {
                pb.next(cx.client, cx.cfg);
            }
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
            if r.clicked() {
                self.open(ui.ctx(), Panel::Music);
            }
        });
        // The clock of the song moves on without anything else happening.
        if !pb.state.paused {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

/// The ground of the bars above the dock.
pub fn card(p: &egui::Painter, rect: Rect) {
    let shadow = egui::Shadow {
        offset: [0, 2],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(160),
    };
    p.add(shadow.as_shape(rect, 20.0));
    p.rect(
        rect,
        20.0,
        Color32::from_rgb(18, 18, 21),
        Stroke::new(1.0, Color32::from_white_alpha(28)),
        StrokeKind::Inside,
    );
}
