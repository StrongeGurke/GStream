//! Full-page music player with queue and lyrics.

use eframe::egui::{self, Align, Color32, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, vec2};
use egui_phosphor::regular as icon;
use gstream_api::from_ticks;
use gstream_api::models::{Item, Kind};

use super::motion;
use super::symbol;
use super::widgets::{self as w, Row, bar, clock, empty, layout, round};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::i18n::tr;
use crate::playback::{Playback, Repeat};
use crate::theme::{self, MARGIN, alpha, display, semibold};

#[derive(Default)]
pub struct NowPlaying {
    lyrics: bool,
    line: usize,
}

impl NowPlaying {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        let Some(current) = &pb.current else {
            empty(
                ui,
                icon::MUSIC_NOTES,
                tr("Nothing is playing"),
                tr("Pick an album or a song to get started."),
            );
            return;
        };
        let item = current.item.clone();
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        // The cover, hugely blurred by its own low resolution, tints the page.
        if let Some(mut art) = item.poster() {
            let mut dim = p.clone();
            dim.set_opacity(p.opacity() * 0.22);
            art.tag.push_str("&blur=60");
            cx.images.paint(&dim, cx.client, rect, Some(&art), 0.0);
            p.add(egui::Shape::gradient_rect(
                rect,
                egui::Direction::TopDown,
                [Color32::TRANSPARENT, theme::bg()],
            ));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));

        let wide = rect.width() > 900.0;
        let body = rect
            .shrink2(vec2(MARGIN, 0.0))
            .with_min_y(rect.top() + theme::top())
            .with_max_y(rect.bottom() - 30.0 - super::widgets::above_dock(ui.ctx()));
        let (left, right) = if wide {
            body.split_left_right_at_fraction(0.45)
        } else {
            body.split_top_bottom_at_fraction(0.62)
        };
        let mut l = ui.new_child(
            UiBuilder::new()
                .id_salt("np-left")
                .max_rect(left.shrink2(vec2(10.0, 0.0))),
        );
        player(&mut l, cx, pb, &item);
        let right = if wide {
            right.with_min_x(right.left() + 30.0)
        } else {
            right.with_min_y(right.top() + 14.0)
        };
        let mut r = ui.new_child(UiBuilder::new().id_salt("np-right").max_rect(right));
        let has_lyrics = pb
            .current
            .as_ref()
            .and_then(|c| c.lyrics.ready())
            .is_some_and(|l| !l.lyrics.is_empty());
        r.horizontal(|ui| {
            let mut lyrics = self.lyrics && has_lyrics;
            let tabs = [(false, tr("Up next")), (true, tr("Lyrics"))];
            let tabs = &tabs[..if has_lyrics { 2 } else { 1 }];
            if motion::tabs_in_row(ui, tr("now playing"), &mut lyrics, tabs) {
                self.lyrics = lyrics;
                self.line = usize::MAX;
            }
        });
        r.add_space(8.0);
        if self.lyrics && has_lyrics {
            self.lyrics(&mut r, pb);
        } else {
            queue(&mut r, cx, pb, false);
        }
    }

    fn lyrics(&mut self, ui: &mut Ui, pb: &mut Playback) {
        let Some(l) = pb.current.as_ref().and_then(|c| c.lyrics.ready()).cloned() else {
            return;
        };
        let position = pb.state.position + 0.15;
        let synced = l.lyrics.iter().any(|x| x.start.is_some_and(|s| s > 0));
        let active = if synced {
            l.lyrics
                .iter()
                .rposition(|x| x.start.is_some_and(|s| from_ticks(s) <= position))
                .unwrap_or(0)
        } else {
            usize::MAX
        };
        let moved = active != self.line;
        self.line = active;
        let mut seek = None;
        let scrolled = ScrollArea::vertical()
            .id_salt("lyrics")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 14.0;
                ui.add_space(20.0);
                for (i, x) in l.lyrics.iter().enumerate() {
                    let t = ui.ctx().animate_bool_with_time(
                        ui.scope_id().with(("ly", i)),
                        i == active || !synced,
                        crate::ui::motion::secs(0.25),
                    );
                    let color = theme::faint().lerp_to_gamma(Color32::WHITE, t);
                    let g = layout(
                        ui.painter(),
                        &x.text,
                        semibold(21.0),
                        color,
                        ui.available_width() - 20.0,
                        10,
                    );
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(ui.available_width(), g.size().y),
                        Sense::click(),
                    );
                    ui.painter()
                        .galley_with_override_text_color(r.min, g, color);
                    if synced
                        && resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        seek = x.start.map(from_ticks);
                    }
                    if i == active && moved {
                        ui.scroll_to_rect(r, Some(egui::Align::Center));
                    }
                }
                ui.add_space(200.0);
            });
        super::touch::page(ui, &scrolled);
        if let Some(to) = seek {
            pb.seek(to);
        }
    }
}

fn player(ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, item: &Item) {
    let area = ui.max_rect();
    let side = area.width().min(area.height() - 190.0).clamp(120.0, 560.0);
    ui.vertical_centered(|ui| {
        ui.add_space(((area.height() - side - 190.0) / 2.0).max(0.0));
        // The cover breathes: slightly smaller while paused.
        let t = theme::ease_out(ui.ctx().animate_bool_with_time(
            ui.scope_id().with("cover"),
            !pb.state.paused,
            crate::ui::motion::secs(0.3),
        ));
        let (slot, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
        let art = Rect::from_center_size(slot.center(), vec2(side, side) * (0.92 + 0.08 * t));
        let p = ui.painter().clone();
        if !cx
            .images
            .paint(&p, cx.client, art, item.poster().as_ref(), 22.0)
        {
            symbol::paint(
                &p,
                art.center(),
                icon::MUSIC_NOTES,
                theme::regular(80.0),
                theme::faint(),
            );
        }
        ui.add_space(10.0);
        let title = layout(
            ui.painter(),
            &item.name,
            display(24.0),
            theme::text(),
            side,
            1,
        );
        let (r, _) = ui.allocate_exact_size(title.size(), Sense::hover());
        ui.painter().galley(r.min, title, theme::text());
        ui.spacing_mut().item_spacing.y = 4.0;
        let artist = item.artist_items.first().or(item.album_artists.first());
        if ui
            .link(RichText::new(item.artist_line()).color(theme::muted()))
            .clicked()
            && let Some(a) = artist
        {
            cx.go(Route::Detail(Item {
                id: a.id.clone(),
                name: a.name.clone(),
                kind: Kind::MusicArtist,
                ..Default::default()
            }));
        }
        seek_bar(ui, pb, side);
        ui.allocate_ui(vec2(324.0, 52.0), |ui| transport(ui, cx, pb, item));
    });
}

pub fn seek_bar(ui: &mut Ui, pb: &mut Playback, width: f32) {
    let duration = pb.duration().max(0.001);
    let b = bar(
        ui,
        width,
        (pb.state.position / duration) as f32,
        (pb.state.cached_until / duration) as f32,
        tr("Position"),
    );
    if (b.response.drag_stopped() || b.response.clicked())
        && let Some(f) = b.pointer
    {
        pb.seek(f64::from(f) * duration);
    }
    let shown = if b.response.dragged() {
        f64::from(b.pointer.unwrap_or(0.0)) * duration
    } else {
        pb.state.position
    };
    let (r, _) = ui.allocate_exact_size(vec2(width, 14.0), Sense::hover());
    let p = ui.painter();
    p.text(
        r.left_center(),
        egui::Align2::LEFT_CENTER,
        clock(shown),
        theme::regular(12.0),
        theme::muted(),
    );
    p.text(
        r.right_center(),
        egui::Align2::RIGHT_CENTER,
        clock(duration),
        theme::regular(12.0),
        theme::muted(),
    );
}

pub fn transport(ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, item: &Item) {
    // The row starts at full height, so that small buttons line up with the big one.
    ui.spacing_mut().interact_size.y = 52.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let shuffled = pb.is_shuffled();
        if round(ui, icon::SHUFFLE, tr("Shuffle"), 38.0, shuffled).clicked() {
            pb.set_shuffle(!shuffled);
        }
        if round(ui, icon::SKIP_BACK, tr("Previous"), 42.0, true).clicked() {
            pb.previous(cx.client, cx.cfg);
        }
        play_button(ui, pb, 52.0);
        if round(ui, icon::SKIP_FORWARD, tr("Next"), 42.0, true).clicked() {
            pb.next(cx.client, cx.cfg);
        }
        let (glyph, tip, next) = match pb.repeat {
            Repeat::Off => (icon::REPEAT, tr("Repeat: off"), Repeat::All),
            Repeat::All => (icon::REPEAT, tr("Repeat: all"), Repeat::One),
            Repeat::One => (icon::REPEAT_ONCE, tr("Repeat: one"), Repeat::Off),
        };
        if round(ui, glyph, tip, 38.0, pb.repeat != Repeat::Off).clicked() {
            pb.repeat = next;
        }
        let moon = round(ui, icon::MOON, tr("Sleep timer"), 38.0, pb.sleep.is_some());
        super::motion::menu(&moon)
            .width(210.0)
            .show(|ui| super::video::sleep_choices(ui, pb));
        let on = cx.cfg.player.equalizer.on;
        if round(ui, icon::SLIDERS_HORIZONTAL, tr("Equalizer"), 38.0, on).clicked() {
            cx.act(Action::Dialog(Dialog::Equalizer));
        }
        let fav = cx.data_of(item).is_favorite;
        if round(
            ui,
            icon::HEART,
            if fav {
                tr("Remove from favorites")
            } else {
                tr("Add to favorites")
            },
            38.0,
            fav,
        )
        .clicked()
        {
            cx.act(Action::Favorite(item.clone(), !fav));
        }
    });
}

pub fn play_button(ui: &mut Ui, pb: &mut Playback, size: f32) {
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let t = ui.ctx().animate_bool(r.id, r.hovered());
    let p = ui.painter();
    p.circle_filled(
        rect.center(),
        size / 2.0 * (0.94 + 0.06 * t),
        theme::accent(),
    );
    let label = if pb.state.paused {
        tr("Play")
    } else {
        tr("Pause")
    };
    if pb.state.buffering {
        w::spin(p, rect.center(), size * 0.22, theme::on_accent());
    } else {
        let glyph = if pb.state.paused {
            icon::PLAY
        } else {
            icon::PAUSE
        };
        symbol::paint(
            p,
            rect.center(),
            glyph,
            theme::filled(size * 0.44),
            theme::on_accent(),
        );
    }
    w::focus_ring(p, &r, rect, size / 2.0);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        pb.set_paused(!pb.state.paused);
    }
}

/// What plays, in order. `reveal` scrolls to the current entry.
pub fn queue(ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, reveal: bool) {
    let (mut jump, mut remove) = (None, None);
    ScrollArea::vertical()
        .id_salt("queue")
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, item) in pb.queue.iter().enumerate() {
                ui.push_id(i, |ui| {
                    let active = i == pb.index;
                    if i < pb.index {
                        ui.set_opacity(0.5);
                    }
                    let episode = item.kind == Kind::Episode;
                    let r = Row {
                        item,
                        number: (i + 1).to_string(),
                        sub: if episode {
                            item.episode_code()
                        } else {
                            item.artist_line()
                        },
                        art: !episode,
                        active,
                    }
                    .show(ui, cx);
                    if reveal && active {
                        r.scroll_to_me(Some(Align::Center));
                    }
                    if r.clicked() {
                        jump = Some(i);
                    }
                    if r.hovered()
                        && ui.input_mut(|k| k.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
                    {
                        remove = Some(i);
                    }
                });
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr("Point at an entry and press Delete to remove it."))
                    .size(12.0)
                    .color(alpha(theme::faint(), 0.9)),
            );
        });
    if let Some(i) = jump {
        pb.jump(cx.client, cx.cfg, i);
    } else if let Some(i) = remove {
        pb.remove(i);
    }
}
