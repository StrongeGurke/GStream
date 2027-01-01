//! What the island shows when it is expanded: the profile dashboard, music and small tools.

use crate::i18n::{tr, tr_with};
use eframe::egui::{
    self, Color32, Key, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
    emath::TSTransform, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::dialogs::Step;
use super::island::{Island, Panel};
use super::now_playing::{queue, seek_bar, transport};
use super::symbol;
use super::widgets::{self as w, bar, chip, layout, line, round};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::playback::Playback;
use crate::sync::Sync;
use crate::theme::{self, alpha, regular, semibold};

pub const PAD: f32 = 20.0;

/// Lets the `i`-th element of a panel fade in and float to its place, one after the other.
/// `t` counts seconds since the panel opened.
pub fn rise<R>(ui: &mut Ui, t: f32, i: usize, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = theme::ease_out((t - 0.04 - i as f32 * 0.035) / 0.26);
    if k < 1.0 {
        ui.ctx().request_repaint();
    }
    ui.scope(|ui| {
        ui.multiply_opacity(k);
        let shift = TSTransform::from_translation(vec2(0.0, (1.0 - k) * 14.0));
        ui.with_visual_transform(shift, add).inner
    })
    .inner
}

/// Round picture of the signed-in user.
pub fn face(p: &egui::Painter, cx: &mut Cx, rect: Rect) {
    let me = cx.me;
    w::avatar(p, cx, rect, crate::people::picture(me), &me.name);
}

/// Full-width row that acts as a button.
fn row_button(
    ui: &mut Ui,
    height: f32,
    label: &str,
    paint: impl FnOnce(&egui::Painter, Rect, f32),
) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus());
    let p = ui.painter();
    p.rect_filled(rect, 14.0, alpha(theme::hover(), t * 0.8));
    paint(p, rect, t);
    w::focus_ring(p, &r, rect.shrink(2.0), 12.0);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Tile with an icon, a title and what is going on there.
fn tile(ui: &mut Ui, width: f32, glyph: &str, title: &str, status: &str, live: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 58.0), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    let p = ui.painter();
    let body = rect.shrink(if r.is_pointer_button_down_on() {
        1.5
    } else {
        0.0
    });
    p.rect_filled(body, 16.0, theme::raised().lerp_to_gamma(theme::hover(), t));
    // Two tiles beside each other are narrow on a phone.
    let (symbol_at, text_at) = if super::TOUCH {
        (21.0, 40.0)
    } else {
        (27.0, 50.0)
    };
    symbol::paint(
        p,
        pos2(rect.left() + symbol_at, rect.center().y),
        glyph,
        regular(21.0),
        if live { theme::green() } else { theme::text() },
    );
    let room = width - text_at - 14.0;
    let title_g = layout(p, title, semibold(13.5), theme::text(), room, 1);
    let status_g = layout(p, status, regular(12.0), theme::muted(), room, 1);
    let height = title_g.size().y + 2.0 + status_g.size().y;
    let at = pos2(rect.left() + text_at, rect.center().y - height / 2.0);
    let below = at + vec2(0.0, title_g.size().y + 2.0);
    p.galley(at, title_g, theme::text());
    p.galley(below, status_g, theme::muted());
    w::focus_ring(p, &r, rect, 16.0);
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{title}: {status}"))
    });
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A library or another place in the list of the island.
fn entry_row(ui: &mut Ui, t: f32, n: usize, glyph: &str, name: &str) -> bool {
    let height = if super::TOUCH { 52.0 } else { 42.0 };
    rise(ui, t, n.min(10), |ui| {
        row_button(ui, height, name, |p, r, _| {
            let at = pos2(r.left() + 24.0, r.center().y);
            symbol::paint(p, at, glyph, regular(18.0), theme::muted());
            let room = r.width() - 60.0;
            let g = layout(p, name, semibold(13.5), theme::text(), room, 1);
            let at = pos2(r.left() + 46.0, r.center().y - g.size().y / 2.0);
            p.galley(at, g, theme::text());
        })
    })
}

impl Island {
    /// Title line of a panel, with a way back to the dashboard if it was opened from there.
    fn header(&mut self, ui: &mut Ui, title: &str) {
        ui.horizontal(|ui| {
            if self.from_profile {
                let r = round(ui, icon::ARROW_LEFT, tr("Back (Esc)"), 34.0, true);
                self.grab_focus(&r);
                if r.clicked() {
                    self.back();
                }
            }
            ui.add(egui::Label::new(RichText::new(title).font(theme::display(18.0))).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = round(ui, icon::X, tr("Close"), 34.0, false);
                self.grab_focus(&r);
                if r.clicked() {
                    self.close();
                }
            });
        });
        ui.add_space(4.0);
    }

    /// Opened with the keyboard: continue there.
    fn grab_focus(&mut self, r: &egui::Response) {
        if std::mem::take(&mut self.by_key) {
            r.request_focus();
        }
    }

    pub(super) fn profile(&mut self, ui: &mut Ui, cx: &mut Cx, sync: &Sync, t: f32) {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        // --- Who ---
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        self.avatar.slot = Some(Rect::from_min_size(rect.min, Vec2::splat(56.0)));
        let server = cx
            .cfg
            .active
            .and_then(|i| cx.cfg.accounts.get(i))
            .map(|a| a.server_name.clone())
            .unwrap_or_default();
        let mut head = ui.new_child(UiBuilder::new().id_salt("who").max_rect(rect));
        rise(&mut head, t, 4, |ui| {
            let p = ui.painter();
            let room = rect.width() - 72.0 - 84.0;
            let name = layout(p, &cx.me.name, theme::display(19.0), theme::text(), room, 1);
            let host = layout(p, &server, regular(13.0), theme::muted(), room, 1);
            let height = name.size().y + 3.0 + host.size().y;
            let at = pos2(rect.left() + 72.0, rect.center().y - height / 2.0);
            let below = at + vec2(0.0, name.size().y + 3.0);
            p.galley(at, name, theme::text());
            p.galley(below, host, theme::muted());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let r = round(ui, icon::GEAR, tr("Settings (Ctrl+,)"), 40.0, true);
                self.grab_focus(&r);
                if r.clicked() {
                    cx.go(Route::Settings);
                }
                // Phones have no keyboard to have shortcuts on.
                if !cfg!(target_os = "android")
                    && round(ui, icon::KEYBOARD, tr("Keyboard shortcuts"), 40.0, false).clicked()
                {
                    cx.act(Action::Dialog(Dialog::Shortcuts));
                }
            });
        });
        ui.add_space(6.0);

        // --- Tools ---
        let half = (ui.available_width() - 8.0) / 2.0;
        rise(ui, t, 1, |ui| {
            ui.horizontal(|ui| {
                let group = sync.group.as_ref();
                let status = group.map_or(tr("Not in a group"), |g| g.group_name.as_str());
                if tile(
                    ui,
                    half,
                    icon::USERS_THREE,
                    tr("Watch together"),
                    status,
                    group.is_some(),
                ) {
                    self.host(Dialog::SyncPlay, true);
                }
                if tile(
                    ui,
                    half,
                    icon::SCREENCAST,
                    tr("Devices"),
                    tr("Remote control"),
                    false,
                ) {
                    self.host(Dialog::Devices(None), true);
                }
            });
        });
        rise(ui, t, 2, |ui| {
            ui.horizontal(|ui| {
                let watched = tr("What you watched");
                if tile(
                    ui,
                    half,
                    icon::CLOCK_COUNTER_CLOCKWISE,
                    tr("History"),
                    watched,
                    false,
                ) {
                    cx.go(Route::History);
                }
                let approve = tr("Approve a sign-in");
                if tile(
                    ui,
                    half,
                    icon::LIGHTNING,
                    tr("Quick Connect"),
                    approve,
                    false,
                ) {
                    self.host(Dialog::QuickConnect, true);
                }
            });
        });

        rise(ui, t, 2, |ui| {
            ui.horizontal(|ui| {
                let hours = tr("Hours, genres, series");
                if tile(ui, half, icon::CHART_BAR, tr("Statistics"), hours, false) {
                    cx.go(Route::Stats);
                }
                let status = tr("Find playback issues");
                if tile(
                    ui,
                    half,
                    icon::STETHOSCOPE,
                    tr("Check server"),
                    status,
                    false,
                ) {
                    cx.go(Route::Analyzer);
                }
            });
        });

        rise(ui, t, 3, |ui| {
            ui.horizontal(|ui| {
                let on = cx.cfg.tor.enabled;
                let status = super::tor::short(crate::tor::status());
                if tile(ui, half, icon::SHIELD_CHECK, tr("Tor mode"), &status, on) {
                    // One click turns it on. Off needs a second one, there may be a reason for it.
                    cx.cfg.tor.enabled = true;
                    self.host(Dialog::Tor, true);
                }
                // Android's Discord takes no status from other apps.
                let d = &cx.cfg.discord;
                let on = d.enabled && !d.hush;
                let status = super::discord::short(d);
                if !cfg!(target_os = "android")
                    && tile(ui, half, icon::DISCORD_LOGO, "Discord", status, on)
                {
                    self.host(Dialog::Discord, true);
                }
            });
        });

        // --- Quick settings, unfolded on demand ---
        rise(ui, t, 3, |ui| self.quick_settings(ui, cx));

        // --- Accounts ---
        rise(ui, t, 4, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let others: Vec<(usize, String, String)> = cx
                .cfg
                .accounts
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != cx.cfg.active)
                .map(|(i, a)| (i, a.user_name.clone(), a.server_name.clone()))
                .collect();
            let height = (others.len() as f32 * 46.0).min(138.0);
            if height > 0.0 {
                ScrollArea::vertical()
                    .id_salt("accounts")
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        for (i, name, host) in &others {
                            let label = tr_with(
                                "Switch to {name} on {host}",
                                &[("name", &name), ("host", &host)],
                            );
                            let clicked = row_button(ui, 46.0, &label, |p, r, _| {
                                let c = pos2(r.left() + 27.0, r.center().y);
                                w::initial(p, Rect::from_center_size(c, Vec2::splat(30.0)), name);
                                let text = format!("{name}  ·  {host}");
                                let g = layout(
                                    p,
                                    &text,
                                    regular(13.5),
                                    theme::text(),
                                    r.width() - 66.0,
                                    1,
                                );
                                p.galley(
                                    pos2(r.left() + 52.0, r.center().y - g.size().y / 2.0),
                                    g,
                                    theme::text(),
                                );
                            });
                            if clicked {
                                cx.act(Action::SwitchAccount(*i));
                            }
                        }
                    });
            }
            let half = (ui.available_width() - 8.0) / 2.0;
            ui.horizontal(|ui| {
                for (glyph, text, action) in [
                    (icon::USER_PLUS, tr("Add account"), Action::AddAccount),
                    (icon::SIGN_OUT, tr("Sign out"), Action::SignOut),
                ] {
                    let size = vec2(half, 40.0);
                    let clicked = ui
                        .allocate_ui(size, |ui| {
                            row_button(ui, 40.0, text, |p, r, hover| {
                                let color = theme::muted().lerp_to_gamma(theme::text(), hover);
                                symbol::paint(
                                    p,
                                    pos2(r.left() + 27.0, r.center().y),
                                    glyph,
                                    regular(18.0),
                                    color,
                                );
                                p.text(
                                    pos2(r.left() + 50.0, r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    text,
                                    regular(13.5),
                                    color,
                                );
                            })
                        })
                        .inner;
                    if clicked {
                        cx.act(action);
                    }
                }
            });
        });
    }

    fn quick_settings(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.spacing_mut().item_spacing.y = 8.0;
        let open = ui.ctx().animate_bool_with_time(
            egui::Id::unique("quick-open"),
            self.quick,
            crate::ui::motion::secs(0.2),
        );
        if row_button(ui, 42.0, tr("Quick settings"), |p, r, _| {
            for (x, glyph) in [
                (r.left() + 27.0, icon::SLIDERS_HORIZONTAL),
                (
                    r.right() - 22.0,
                    if self.quick {
                        icon::CARET_UP
                    } else {
                        icon::CARET_DOWN
                    },
                ),
            ] {
                symbol::paint(
                    p,
                    pos2(x, r.center().y),
                    glyph,
                    regular(17.0),
                    theme::muted(),
                );
            }
            p.text(
                pos2(r.left() + 50.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                tr("Quick settings"),
                semibold(13.5),
                theme::text(),
            );
        }) {
            self.quick = !self.quick;
        }
        if !self.quick {
            return;
        }
        ui.multiply_opacity(open);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(14, 0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr("Streaming quality"))
                        .size(12.5)
                        .color(theme::muted()),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (name, value) in [
                        (tr("Original"), None),
                        ("20 Mbps", Some(20_000_000)),
                        ("8 Mbps", Some(8_000_000)),
                        ("4 Mbps", Some(4_000_000)),
                    ] {
                        if chip(ui, name, cx.cfg.max_bitrate == value).clicked() {
                            cx.cfg.max_bitrate = value;
                        }
                    }
                });
                ui.add_space(2.0);
                for (name, value) in [
                    (
                        tr("Play next episode automatically"),
                        &mut cx.cfg.autoplay_next,
                    ),
                    (
                        tr("Start videos in full screen"),
                        &mut cx.cfg.start_fullscreen,
                    ),
                    (tr("Reduce motion"), &mut cx.cfg.reduce_motion),
                ] {
                    ui.horizontal(|ui| {
                        ui.set_min_height(30.0);
                        ui.label(RichText::new(name).size(13.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            w::toggle(ui, value, name)
                        });
                    });
                }
                ui.add_space(4.0);
            });
    }

    pub(super) fn libraries(&mut self, ui: &mut Ui, cx: &mut Cx, t: f32) {
        self.header(ui, tr("Libraries"));
        let views = cx.views.to_vec();
        let mut list = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The dock of a phone has no room for these two beside the libraries.
            let own = [
                (icon::HEART, tr("Favorites"), Route::Favorites),
                (icon::CLOCK_COUNTER_CLOCKWISE, tr("History"), Route::History),
            ];
            let own = own.into_iter().filter(|_| super::TOUCH);
            for (i, v) in views.iter().enumerate() {
                if entry_row(ui, t, i, w::glyph_of(v.kind), &v.name) {
                    w::activate(cx, v);
                }
            }
            for (i, (glyph, name, route)) in own.enumerate() {
                if entry_row(ui, t, views.len() + i, glyph, name) {
                    cx.go(route);
                }
            }
        };
        if super::TOUCH {
            // The sheet itself scrolls.
            list(ui);
        } else {
            let height = (ui.ctx().content_rect().height() - 220.0).clamp(120.0, 420.0);
            ScrollArea::vertical()
                .id_salt("libraries")
                .max_height(height)
                .min_scrolled_height(height.min(views.len() as f32 * 42.0))
                .show(ui, list);
        }
    }

    /// Tools that are dialogs elsewhere live inside the island when there is room for it.
    pub(super) fn hosted(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        pb: &mut Playback,
        sync: &Sync,
        t: f32,
    ) {
        let Some(mut d) = self.hosted.take() else {
            self.close();
            return;
        };
        let title = d.title().to_owned();
        self.header(ui, &title);
        match rise(ui, t, 1, |ui| d.content(ui, cx, pb, sync)) {
            Step::Open => {}
            Step::Close => self.close(),
            Step::Done { message, close } => {
                if !message.is_empty() {
                    self.toast(message, icon::CHECK_CIRCLE);
                }
                if close {
                    self.close();
                }
            }
        }
        self.hosted = Some(d);
    }

    pub(super) fn music(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, t: f32) {
        let Some(item) = pb.current.as_ref().map(|c| c.item.clone()) else {
            return;
        };
        ui.spacing_mut().item_spacing.y = 4.0;
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(vec2(width, 64.0), Sense::hover());
        self.art.slot = Some(Rect::from_min_size(head.min, Vec2::splat(64.0)));
        let mut text = ui.new_child(UiBuilder::new().id_salt("title").max_rect(head));
        rise(&mut text, t, 0, |ui| {
            let p = ui.painter().clone();
            let x = head.left() + 78.0;
            let room = width - 78.0 - 100.0;
            line(
                &p,
                pos2(x, head.top() + 12.0),
                &item.name,
                semibold(15.5),
                theme::text(),
                room,
            );
            line(
                &p,
                pos2(x, head.top() + 34.0),
                &item.artist_line(),
                regular(13.0),
                theme::muted(),
                room,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = round(ui, icon::ARROWS_OUT_SIMPLE, tr("Open player"), 36.0, false);
                self.grab_focus(&r);
                if r.clicked() {
                    cx.go(Route::NowPlaying);
                }
                let (e, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                w::equalizer(
                    ui.painter(),
                    e.center(),
                    alpha(theme::text(), 0.9),
                    !pb.state.paused,
                );
            });
        });
        rise(ui, t, 1, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            seek_bar(ui, pb, width);
        });
        rise(ui, t, 2, |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
            let center = Rect::from_center_size(row.center(), vec2(324.0, 52.0));
            let mut c = ui.new_child(UiBuilder::new().id_salt("transport").max_rect(center));
            transport(&mut c, cx, pb, &item);
        });
        rise(ui, t, 3, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let muted = pb.state.muted || cx.cfg.volume <= 0.0;
                let glyph = if muted {
                    icon::SPEAKER_X
                } else {
                    icon::SPEAKER_HIGH
                };
                if round(ui, glyph, tr("Mute"), 34.0, false).clicked() {
                    pb.set_muted(!pb.state.muted);
                }
                let shown = if pb.state.muted { 0.0 } else { cx.cfg.volume };
                let b = bar(ui, width - 128.0, (shown / 100.0) as f32, 0.0, tr("Volume"));
                if (b.response.dragged() || b.response.clicked())
                    && let Some(f) = b.pointer
                {
                    pb.set_volume(cx.cfg, f64::from(f) * 100.0);
                }
                if round(ui, icon::QUEUE, tr("Queue"), 34.0, self.queue).clicked() {
                    self.queue = !self.queue;
                }
                if round(
                    ui,
                    icon::SCREENCAST,
                    tr("Play on another device"),
                    34.0,
                    false,
                )
                .clicked()
                {
                    self.host(Dialog::Devices(Some(item.clone())), false);
                }
            });
        });
        if self.queue {
            let open = ui.ctx().animate_bool_with_time(
                egui::Id::unique("queue-open"),
                self.queue,
                crate::ui::motion::secs(0.25),
            );
            ui.add_space(6.0);
            let room = (ui.ctx().content_rect().height() - 330.0).clamp(120.0, 300.0);
            let room = room.min(pb.queue.len() as f32 * 60.0 + 40.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, room), Sense::hover());
            ui.painter().line_segment(
                [rect.left_top(), rect.right_top()],
                Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
            let list = rect.with_min_y(rect.top() + 6.0);
            let mut list = ui.new_child(UiBuilder::new().id_salt("queue").max_rect(list));
            list.multiply_opacity(open);
            queue(&mut list, cx, pb, false);
        } else {
            ui.ctx().animate_bool_with_time(
                egui::Id::unique("queue-open"),
                false,
                crate::ui::motion::secs(0.0),
            );
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }

    /// Small bubble that splits off below an expanded island.
    pub(super) fn bubble(&self, ctx: &egui::Context, below: Rect, t: f32) {
        let Some((text, glyph)) = self.toasts.front() else {
            return;
        };
        let k = theme::ease_out(t / 0.22);
        if k < 1.0 {
            ctx.request_repaint();
        }
        let mut p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("bubble"),
        ));
        p.multiply_opacity(k);
        let g = layout(&p, text, semibold(13.5), theme::text(), 420.0, 5);
        let size = vec2(g.size().x + 62.0, g.size().y + 22.0);
        let top = below.bottom() - size.y + k * (size.y + 10.0);
        let rect = Rect::from_min_size(pos2(below.center().x - size.x / 2.0, top), size);
        p.rect(
            rect,
            size.y.min(40.0) / 2.0,
            Color32::from_rgb(20, 20, 23),
            Stroke::new(1.0, Color32::from_white_alpha(30)),
            egui::StrokeKind::Inside,
        );
        symbol::paint(
            &p,
            pos2(rect.left() + 24.0, rect.center().y),
            glyph,
            regular(18.0),
            theme::faint().lerp_to_gamma(theme::text(), 0.8),
        );
        p.galley(
            pos2(rect.left() + 42.0, rect.center().y - g.size().y / 2.0),
            g,
            theme::text(),
        );
    }

    /// One step back: out of a tool, or out of the panel. Returns whether there was one.
    pub fn back(&mut self) -> bool {
        match self.panel {
            None => return false,
            Some(Panel::Hosted) if self.from_profile => self.panel = Some(Panel::Profile),
            Some(_) => self.close(),
        }
        self.from_profile = false;
        true
    }

    /// Whether a sheet or tool of it is open.
    pub fn is_open(&self) -> bool {
        self.panel.is_some()
    }

    pub fn close(&mut self) {
        self.return_focus = self.panel.is_some() && std::mem::take(&mut self.opened_by_key);
        self.panel = None;
        self.from_profile = false;
    }

    pub(super) fn open(&mut self, ctx: &egui::Context, panel: Panel) {
        if crate::perf::wanted() {
            log::info!("nav: panel {panel:?}");
        }
        self.panel = Some(panel);
        self.from_profile = false;
        self.quick = false;
        self.by_key = ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
        self.opened_by_key = self.by_key;
        self.return_focus = false;
    }

    /// Opens a tool that needs a few controls and no page of its own.
    pub fn host(&mut self, d: Dialog, from_profile: bool) {
        self.hosted = Some(super::dialogs::DialogState::new(d));
        self.panel = Some(Panel::Hosted);
        self.from_profile = from_profile;
    }
}
