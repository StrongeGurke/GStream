//! The Dynamic Island: navigation, search, messages and music controls in one morphing pill.

use std::collections::VecDeque;

use eframe::egui::{
    self, Area, Color32, Id, Key, Order, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::models::Item;

use super::now_playing::{seek_bar, transport};
use super::widgets::{self as w, layout, line, round};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::playback::Playback;
use crate::theme::{self, MUTED, Spring, TEXT, alpha, regular, semibold};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Hidden,
    Nav,
    Compact,
    Toast,
    Music,
    Search,
}

pub struct Island {
    width: Spring,
    height: Spring,
    mode: Mode,
    since: f64,
    toasts: VecDeque<(String, &'static str)>,
    toast_since: f64,
    compact: bool,
    music_open: bool,
    pub search: String,
    focus_search: bool,
    nav_width: f32,
}

/// Where we are, for highlighting and the compact title.
pub struct Place<'a> {
    pub title: &'a str,
    /// Key of the active tab: `home` or a library id.
    pub tab: &'a str,
    pub searching: bool,
    pub video: bool,
    pub can_go_back: bool,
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
            toasts: VecDeque::new(),
            toast_since: 0.0,
            compact: false,
            music_open: false,
            search: String::new(),
            focus_search: false,
            nav_width: 600.0,
        }
    }
}

impl Island {
    pub fn toast(&mut self, text: impl Into<String>, glyph: &'static str) {
        let text = text.into();
        if self.toasts.back().is_some_and(|(t, _)| *t == text) {
            return;
        }
        self.toasts.push_back((text, glyph));
        // Never let old news pile up.
        while self.toasts.len() > 3 {
            self.toasts.remove(1);
        }
    }

    /// Replaces a message of the same kind right away, e.g. while turning the volume.
    pub fn flash(&mut self, text: String, glyph: &'static str, now: f64) {
        if self.toasts.is_empty() {
            self.toast_since = now;
        }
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

    fn pick_mode(&mut self, now: f64, place: &Place, audio: bool) -> Mode {
        if let Some((text, _)) = self.toasts.front() {
            let seconds = toast_seconds(text);
            if self.mode != Mode::Toast && self.toast_since + seconds < now {
                self.toast_since = now;
            }
            if now - self.toast_since < seconds {
                return Mode::Toast;
            }
            self.toasts.pop_front();
            if !self.toasts.is_empty() {
                self.toast_since = now;
                return Mode::Toast;
            }
        }
        self.music_open &= audio;
        match () {
            () if place.video => Mode::Hidden,
            () if self.music_open => Mode::Music,
            () if place.searching => Mode::Search,
            () if self.compact => Mode::Compact,
            () => Mode::Nav,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx, pb: &mut Playback, place: &Place) {
        let screen = ctx.content_rect();
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt));
        let mode = self.pick_mode(now, place, pb.is_audio());
        if mode != self.mode {
            self.mode = mode;
            self.since = now;
        }
        if mode == Mode::Toast {
            let end = self.toast_since + self.toasts.front().map_or(0.0, |t| toast_seconds(&t.0));
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((end - now).max(0.02)));
        }

        let max = screen.width() - 32.0;
        let target = match mode {
            Mode::Hidden => vec2(90.0, 0.0),
            Mode::Nav => vec2(self.nav_width, 54.0),
            Mode::Compact => {
                let g = layout(
                    &ctx.layer_painter(egui::LayerId::background()),
                    place.title,
                    semibold(13.5),
                    TEXT,
                    260.0,
                    1,
                );
                vec2(
                    g.size().x + 64.0 + if pb.is_audio() { 34.0 } else { 0.0 },
                    38.0,
                )
            }
            Mode::Toast => {
                let text = self.toasts.front().map_or("", |t| t.0.as_str());
                let g = layout(
                    &ctx.layer_painter(egui::LayerId::background()),
                    text,
                    semibold(14.0),
                    TEXT,
                    560.0,
                    2,
                );
                vec2(g.size().x + 74.0, g.size().y + 28.0)
            }
            Mode::Music => vec2(430.0, 198.0),
            Mode::Search => vec2(560.0, 58.0),
        };
        let target = vec2(target.x.min(max), target.y);
        let moving = if cx.cfg.reduce_motion {
            (self.width, self.height) = (Spring::at(target.x), Spring::at(target.y));
            false
        } else {
            let a = self.width.step(target.x, dt);
            let b = self.height.step(target.y, dt);
            a || b
        };
        if moving {
            ctx.request_repaint();
        }
        let size = vec2(self.width.pos.max(0.0), self.height.pos.max(0.0));
        if mode == Mode::Hidden && size.y < 2.0 {
            return;
        }
        let rect = Rect::from_min_size(
            pos2(screen.center().x - size.x / 2.0, screen.top() + 14.0),
            size,
        );
        let layer = Area::new(Id::unique("island"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .constrain(false);
        let area = layer.show(ctx, |ui| {
            let (rect, body) = ui.allocate_exact_size(size, Sense::click());
            let radius = (size.y / 2.0).min(30.0);
            let p = ui.painter();
            let shadow = egui::Shadow {
                offset: [0, 6],
                blur: 26,
                spread: 0,
                color: Color32::from_black_alpha(170),
            };
            p.add(shadow.as_shape(rect, radius));
            p.rect_filled(
                rect,
                radius,
                Color32::from_rgba_unmultiplied(10, 10, 12, 246),
            );
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, Color32::from_white_alpha(30)),
                StrokeKind::Inside,
            );

            // Content belongs to the target size and fades in once the shape is mostly there.
            let inner = Rect::from_center_size(rect.center(), target);
            let mut content = ui.new_child(
                UiBuilder::new()
                    .id_salt(("island", mode as u8))
                    .max_rect(inner),
            );
            content.set_clip_rect(rect.intersect(ui.clip_rect()));
            let t = if cx.cfg.reduce_motion {
                1.0
            } else {
                theme::ease_out(((now - self.since) as f32 - 0.05) / 0.2)
            };
            content.set_opacity(t);
            if t < 1.0 {
                ctx.request_repaint();
            }
            match mode {
                Mode::Hidden => {}
                Mode::Nav => self.nav(&mut content, cx, pb, place),
                Mode::Compact => self.small(&mut content, cx, pb, place),
                Mode::Toast => self.message(&content),
                Mode::Music => self.music(&mut content, cx, pb),
                Mode::Search => self.search_field(&mut content, cx),
            }
            body
        });
        match mode {
            Mode::Compact if area.response.contains_pointer() || area.inner.clicked() => {
                self.compact = false
            }
            Mode::Toast if area.inner.clicked() => {
                self.toasts.clear();
            }
            Mode::Music => {
                let outside = ctx.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
                });
                if (outside && now - self.since > 0.2) || ctx.input(|i| i.key_pressed(Key::Escape))
                {
                    self.music_open = false;
                }
            }
            _ => {}
        }
    }

    fn nav(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, place: &Place) {
        let full = ui.max_rect();
        let screen = ui.ctx().content_rect().width() - 32.0;
        let views: Vec<Item> = cx.views.to_vec();
        let row = ui.scope_builder(
            UiBuilder::new().max_rect(full.shrink2(vec2(8.0, 0.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if place.can_go_back
                        && round(ui, icon::ARROW_LEFT, "Back (Alt+←)", 38.0, true).clicked()
                    {
                        cx.act(Action::Back);
                    }
                    // Everything besides tabs takes about 250 points.
                    let fixed = 262.0
                        + if pb.is_audio() { 48.0 } else { 0.0 }
                        + if place.can_go_back { 40.0 } else { 0.0 };
                    let mut room = screen - fixed;
                    if self.tab(ui, "home", "Home", place, &mut room) {
                        cx.go(Route::Home);
                    }
                    let mut rest = Vec::new();
                    for v in &views {
                        if room > 60.0 && self.fits(ui, &v.name, room) {
                            if self.tab(ui, &v.id, &v.name, place, &mut room) {
                                w::activate(cx, v);
                            }
                        } else {
                            rest.push(v);
                        }
                    }
                    if !rest.is_empty() {
                        crate::ui::widgets::menu(&round(
                            ui,
                            icon::CARET_DOWN,
                            "More libraries",
                            34.0,
                            false,
                        ))
                        .show(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for v in rest {
                                if w::entry(ui, w::glyph_of(v.kind), &v.name) {
                                    w::activate(cx, v);
                                }
                            }
                        });
                    }
                    ui.add_space(6.0);
                    if round(
                        ui,
                        icon::MAGNIFYING_GLASS,
                        "Search (Ctrl+F)",
                        38.0,
                        place.searching,
                    )
                    .clicked()
                    {
                        cx.go(Route::Search);
                    }
                    if round(ui, icon::HEART, "Favorites", 38.0, place.tab == "favorites").clicked()
                    {
                        cx.go(Route::Favorites);
                    }
                    if pb.is_audio() {
                        self.music_dot(ui, cx, pb);
                    }
                    self.avatar(ui, cx);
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
        layout(ui.painter(), text, semibold(13.5), TEXT, 170.0, 1)
            .size()
            .x
            + 30.0
            < room
    }

    fn tab(&self, ui: &mut Ui, key: &str, text: &str, place: &Place, room: &mut f32) -> bool {
        let on = place.tab == key;
        let g = layout(ui.painter(), text, semibold(13.5), TEXT, 170.0, 1);
        let size = vec2(g.size().x + 28.0, 38.0);
        *room -= size.x + 2.0;
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        if on {
            // One shared highlight that slides between tabs.
            let id = Id::unique("island-highlight");
            let left = ui.ctx().animate_value_with_time(
                id.with("x"),
                rect.left() - ui.max_rect().left(),
                0.22,
            ) + ui.max_rect().left();
            let width = ui
                .ctx()
                .animate_value_with_time(id.with("w"), rect.width(), 0.22);
            p.rect_filled(
                Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height())),
                19.0,
                Color32::WHITE,
            );
        }
        let t = ui.ctx().animate_bool_with_time(r.id.with("on"), on, 0.18);
        let hover = ui.ctx().animate_bool(r.id, r.hovered());
        let color = MUTED
            .lerp_to_gamma(Color32::WHITE, hover)
            .lerp_to_gamma(Color32::BLACK, t);
        p.galley_with_override_text_color(rect.center() - g.size() / 2.0, g, color);
        w::focus_ring(p, &r, rect.shrink(2.0), 17.0);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, text));
        r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn music_dot(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &Playback) {
        let Some(c) = &pb.current else { return };
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        let p = ui.painter().clone();
        let art = Rect::from_center_size(rect.center(), Vec2::splat(32.0));
        cx.images
            .paint(&p, cx.client, art, c.item.poster().as_ref(), 9.0);
        p.rect_filled(art, 9.0, Color32::from_black_alpha(110));
        w::equalizer(&p, art.center(), Color32::WHITE, !pb.state.paused);
        w::focus_ring(&p, &r, art, 9.0);
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("Now playing: {}", c.item.name),
            )
        });
        if r.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&c.item.name)
            .clicked()
        {
            self.music_open = true;
        }
    }

    fn avatar(&self, ui: &mut Ui, cx: &mut Cx) {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        let c = rect.center();
        let p = ui.painter().clone();
        let circle = Rect::from_center_size(c, Vec2::splat(32.0));
        let picture = cx.me.primary_image_tag.clone().and_then(|tag| {
            cx.images.get(
                cx.client,
                format!("/UserImage?userId={}&tag={tag}", cx.me.id),
            )
        });
        if let Some((tex, _)) = picture {
            let uv = crate::images::cover(tex.resolution(), circle);
            p.add(crate::images::textured(
                circle,
                egui::CornerRadius::same(16),
                &tex,
                uv,
                p.opacity(),
            ));
        } else {
            p.circle_filled(c, 16.0, theme::HOVER);
            let initial = cx
                .me
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                initial,
                semibold(14.0),
                TEXT,
            );
        }
        if r.hovered() {
            p.circle_stroke(c, 16.5, Stroke::new(1.5, Color32::from_white_alpha(160)));
        }
        w::focus_ring(&p, &r, circle, 16.0);
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Account and settings")
        });
        crate::ui::widgets::menu(&r.on_hover_cursor(egui::CursorIcon::PointingHand)).show(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(format!("  {}", cx.me.name)).font(semibold(14.0)));
            if w::entry(ui, icon::USERS_THREE, "Watch together…") {
                cx.act(Action::Dialog(Dialog::SyncPlay));
            }
            if w::entry(ui, icon::SCREENCAST, "Devices & remote…") {
                cx.act(Action::Dialog(Dialog::Devices(None)));
            }
            if w::entry(ui, icon::LIGHTNING, "Quick Connect…") {
                cx.act(Action::Dialog(Dialog::QuickConnect));
            }
            ui.separator();
            for (i, a) in cx.cfg.accounts.clone().iter().enumerate() {
                if Some(i) != cx.cfg.active
                    && w::entry(
                        ui,
                        icon::USER_SWITCH,
                        &format!("{} · {}", a.user_name, a.server_name),
                    )
                {
                    cx.act(Action::SwitchAccount(i));
                }
            }
            if w::entry(ui, icon::GEAR, "Settings (Ctrl+,)") {
                cx.go(Route::Settings);
            }
            if w::entry(ui, icon::SIGN_OUT, "Sign out") {
                cx.act(Action::SignOut);
            }
        });
    }

    fn small(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &Playback, place: &Place) {
        let r = ui.max_rect();
        let p = ui.painter().clone();
        let mut x = r.left() + 32.0;
        if let Some(c) = pb.current.as_ref().filter(|c| c.is_audio()) {
            let art =
                Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), Vec2::splat(24.0));
            cx.images
                .paint(&p, cx.client, art, c.item.poster().as_ref(), 7.0);
            w::equalizer(
                &p,
                pos2(r.right() - 22.0, r.center().y),
                theme::GREEN,
                !pb.state.paused,
            );
            x += 14.0;
        }
        line(
            &p,
            pos2(x, r.center().y - 8.5),
            place.title,
            semibold(13.5),
            TEXT,
            260.0,
        );
    }

    fn message(&self, ui: &Ui) {
        let Some((text, glyph)) = self.toasts.front() else {
            return;
        };
        let r = ui.max_rect();
        let p = ui.painter();
        p.text(
            pos2(r.left() + 28.0, r.center().y),
            egui::Align2::CENTER_CENTER,
            glyph,
            regular(20.0),
            TEXT,
        );
        let g = layout(
            p,
            text,
            semibold(14.0),
            TEXT,
            (r.width() - 70.0).max(40.0),
            2,
        );
        p.galley(
            pos2(r.left() + 48.0, r.center().y - g.size().y / 2.0),
            g,
            TEXT,
        );
    }

    fn music(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        let Some(item) = pb.current.as_ref().map(|c| c.item.clone()) else {
            return;
        };
        let r = ui.max_rect().shrink(18.0);
        let p = ui.painter().clone();
        let art = Rect::from_min_size(r.min, Vec2::splat(64.0));
        cx.images
            .paint(&p, cx.client, art, item.poster().as_ref(), 13.0);
        line(
            &p,
            pos2(art.right() + 14.0, r.top() + 11.0),
            &item.name,
            semibold(15.5),
            TEXT,
            r.width() - 150.0,
        );
        line(
            &p,
            pos2(art.right() + 14.0, r.top() + 33.0),
            &item.artist_line(),
            regular(13.0),
            MUTED,
            r.width() - 150.0,
        );
        w::equalizer(
            &p,
            pos2(r.right() - 54.0, r.top() + 22.0),
            alpha(TEXT, 0.9),
            !pb.state.paused,
        );
        let corner = Rect::from_min_size(pos2(r.right() - 36.0, r.top() + 4.0), Vec2::splat(36.0));
        let mut corner = ui.new_child(UiBuilder::new().id_salt("expand").max_rect(corner));
        if round(
            &mut corner,
            icon::ARROWS_OUT_SIMPLE,
            "Open player",
            36.0,
            false,
        )
        .clicked()
        {
            self.music_open = false;
            cx.go(Route::NowPlaying);
        }
        let below = Rect::from_min_max(pos2(r.left(), art.bottom() + 6.0), r.max);
        let mut below = ui.new_child(UiBuilder::new().id_salt("seek").max_rect(below));
        below.spacing_mut().item_spacing.y = 0.0;
        seek_bar(&mut below, pb, r.width());
        let mut controls =
            below.new_child(UiBuilder::new().id_salt("tp").max_rect(Rect::from_min_size(
                pos2(r.center().x - 137.0, r.bottom() - 50.0),
                vec2(274.0, 52.0),
            )));
        transport(&mut controls, cx, pb, &item);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn search_field(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let r = ui.max_rect();
        ui.scope_builder(
            UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    if round(ui, icon::ARROW_LEFT, "Back (Esc)", 38.0, true).clicked() {
                        cx.act(Action::Back);
                    }
                    let id = Id::unique("island-search");
                    let edit = egui::TextEdit::singleline(&mut self.search)
                        .id(id)
                        .hint_text(
                            RichText::new("Movies, shows, people, music…").color(theme::FAINT),
                        )
                        .frame(egui::Frame::NONE)
                        .font(regular(16.0))
                        .align(egui::Align2::LEFT_CENTER)
                        .desired_width(r.width() - 130.0)
                        .min_size(vec2(0.0, 40.0));
                    let edit = ui.add(edit);
                    edit.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search")
                    });
                    if std::mem::take(&mut self.focus_search) {
                        edit.request_focus();
                    }
                    if !self.search.is_empty() && round(ui, icon::X, "Clear", 34.0, false).clicked()
                    {
                        self.search.clear();
                        edit.request_focus();
                    }
                });
            },
        );
    }
}
