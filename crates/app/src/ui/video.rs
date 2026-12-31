//! Controls on top of the video, full-size and as a mini player.

mod menus;

use std::time::Duration;

use eframe::egui::{
    self, Color32, Direction, Key, Popup, Rect, RichText, Sense, Shape, Ui, UiBuilder,
    ViewportCommand, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::from_ticks;
use gstream_api::models::Item;

use super::now_playing::{play_button, queue};
use super::widgets::{self as w, bar, clock, labels, line, pill, round, shadowed};
use crate::cx::{Action, Cx, Dialog};
use crate::i18n::{mark, tr, tr_with};
use crate::playback::{Playback, subtitle_name};
use crate::theme::{self, MARGIN, regular, semibold};

pub use menus::sleep_choices;

const HIDE_AFTER: f64 = 2.8;
const QUEUE_HEIGHT: f32 = 380.0;
/// Narrower than this, the controls take a second line.
const NARROW: f32 = 600.0;

/// How much higher everything above the controls has to be for it.
fn second_line(rect: Rect) -> f32 {
    if rect.width() < NARROW { 50.0 } else { 0.0 }
}

const QUALITIES: [(&str, Option<i64>); 9] = [
    (mark("Original"), None),
    ("4K · 80 Mbps", Some(80_000_000)),
    ("4K · 40 Mbps", Some(40_000_000)),
    ("1080p · 20 Mbps", Some(20_000_000)),
    ("1080p · 10 Mbps", Some(10_000_000)),
    ("1080p · 6 Mbps", Some(6_000_000)),
    ("720p · 4 Mbps", Some(4_000_000)),
    ("480p · 2 Mbps", Some(2_000_000)),
    ("360p · 0.7 Mbps", Some(700_000)),
];

pub fn qualities() -> &'static [(&'static str, Option<i64>)] {
    &QUALITIES
}

#[derive(Default)]
pub struct VideoUi {
    active_at: f64,
    pointer: Option<egui::Pos2>,
    /// The controls were there when the finger came down.
    was_awake: bool,
    pub stats: bool,
    aspect: usize,
    sub_delay: f64,
    second_delay: f64,
    audio_delay: f64,
    /// Id of the item for which "up next" was dismissed.
    dismissed: String,
    /// Short message for the island, e.g. "Volume 80%".
    pub flash: Option<(String, &'static str)>,
    menu_open: bool,
    /// The item that is still opening, and since when.
    opening: Option<(String, f64)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Place {
    /// Fills the window.
    #[default]
    Full,
    /// Small, in the corner of the page being browsed.
    Mini,
    /// The whole window is small and stays on top of others.
    Pip,
}

/// What the app should do with the window after this frame.
#[derive(Default)]
pub struct Outcome {
    pub leave: bool,
    pub fullscreen: Option<bool>,
    /// Toggle picture in picture, or expand from a small player.
    pub pip: bool,
    pub close: bool,
}

const ASPECTS: [(&str, &str, &str); 5] = [
    (mark("Fit"), "no", "0"),
    (mark("Fill (crop)"), "no", "1"),
    ("16:9", "16:9", "0"),
    ("4:3", "4:3", "0"),
    ("21:9", "2.35:1", "0"),
];

impl VideoUi {
    /// Per-file settings go back to normal with each new file.
    pub fn reset(&mut self) {
        self.sub_delay = 0.0;
        self.second_delay = 0.0;
        self.audio_delay = 0.0;
    }

    /// Whether controls (and the island) should be visible.
    pub fn awake(&self, now: f64, pb: &Playback) -> bool {
        now - self.active_at < HIDE_AFTER
            || pb.state.paused
            || self.menu_open
            || !pb.current.as_ref().is_some_and(|c| c.loaded)
    }

    pub fn wake(&mut self, now: f64) {
        self.active_at = now;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        pb: &mut Playback,
        fullscreen: bool,
        place: Place,
    ) -> Outcome {
        // Any input at all says that somebody is watching, see "Still watching?".
        let touched =
            ui.input(|i| i.pointer.is_moving() || i.pointer.any_down() || !i.keys_down.is_empty());
        if touched {
            pb.attended();
        }
        let mut out = Outcome::default();
        let rect = ui.max_rect();
        let now = ui.input(|i| i.time);
        let Some(current) = &pb.current else {
            return out;
        };
        let (item, loaded) = (current.item.clone(), current.loaded);

        let pointer = ui.input(|i| i.pointer.latest_pos());
        // A finger shows the controls or hides them. Only then it can reach them, unlike a mouse,
        // which brings them up on its way.
        let touch = cfg!(target_os = "android");
        if touch && ui.input(|i| i.pointer.any_pressed()) {
            self.was_awake = self.awake(now, pb);
        }
        if pointer != self.pointer {
            self.pointer = pointer;
            // Lifting the finger isn't a movement.
            if pointer.is_some() || !touch {
                self.active_at = now;
            }
        }
        let surface = ui.interact(rect, ui.scope_id().with("surface"), Sense::click_and_drag());
        surface.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Video, true, tr("Video")));
        let small = place != Place::Full;
        if surface.clicked() && place == Place::Mini {
            out.pip = true;
        } else if surface.clicked() && Popup::is_any_open(ui.ctx()) {
            // Only closes the menu.
        } else if surface.clicked() && loaded && touch {
            // A quick tap is over within one frame, so nothing else may have noticed it.
            self.active_at = if self.was_awake {
                now - HIDE_AFTER
            } else {
                now
            };
        } else if surface.clicked() && loaded {
            pb.set_paused(!pb.state.paused);
            self.active_at = now;
        }
        if surface.double_clicked() && !small {
            out.fullscreen = Some(!fullscreen);
        }
        if place == Place::Pip && surface.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let wheel = if surface.hovered() && place != Place::Mini {
            ui.input(|i| i.smooth_scroll_delta().y)
        } else {
            0.0
        };
        if wheel.abs() > 0.5 {
            let v = pb.state.volume + f64::from(wheel.signum()) * 1.0;
            pb.set_volume(cx.cfg, v.min(100.0f64.max(pb.state.volume)));
            self.flash_volume(pb);
        }
        if place != Place::Mini {
            self.keys(ui, cx, pb, fullscreen, &mut out);
        }

        let p = ui.painter().clone();
        if loaded {
            self.opening = None;
        }
        if !loaded {
            // Artwork instead of a black screen while the stream opens.
            p.rect_filled(rect, 0.0, theme::bg());
            let mut dim = p.clone();
            dim.set_opacity(0.35);
            cx.images.paint(
                &dim,
                cx.client,
                rect,
                item.backdrop().or_else(|| item.wide()).as_ref(),
                0.0,
            );
            if pb.waiting {
                super::tor::floating(ui, rect.center());
            } else if pb.failure.is_none() {
                let since = match &self.opening {
                    Some((id, at)) if *id == item.id => *at,
                    _ => {
                        self.opening = Some((item.id.clone(), now));
                        now
                    }
                };
                // A title that is streamed is looked for first, which needs saying.
                let long = now - since >= super::discover::QUIET;
                if long && !small && crate::discover::is_streamed(&item) {
                    super::discover::wait(ui, rect, &item, since);
                } else {
                    w::spin(&p, rect.center(), 24.0, theme::text());
                }
            }
        } else if pb.state.buffering {
            w::spin(&p, rect.center(), 24.0, theme::text());
        }

        let awake = self.awake(now, pb);
        let t = theme::ease_out(ui.ctx().animate_bool_with_time(
            ui.scope_id().with("controls"),
            awake,
            crate::ui::motion::secs(0.22),
        ));
        if awake {
            // Visible: keep the clock moving and wake up in time to hide.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        } else {
            if surface.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
            // Hidden: one frame per second for reports and segments.
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        self.menu_open = false;
        if t > 0.0 {
            let mut controls = ui.new_child(UiBuilder::new().id_salt("controls").max_rect(rect));
            controls.set_opacity(t);
            if !awake {
                controls.disable();
            }
            if small {
                self.mini_controls(&mut controls, pb, &mut out);
            } else {
                self.controls(
                    &mut controls,
                    cx,
                    pb,
                    &item,
                    fullscreen,
                    (1.0 - t) * 14.0,
                    &mut out,
                );
            }
        }
        if pb.failure.is_some() && !small {
            super::recovery::show(ui, cx, pb, &mut out);
        } else if !small {
            self.prompts(ui, cx, pb);
        }
        pb.show_stats(self.stats);
        if self.stats && !small {
            super::diagnostics::show(ui, cx, pb, rect);
        }
        out
    }

    fn flash_volume(&mut self, pb: &Playback) {
        let v = pb.state.volume;
        let glyph = if v < 1.0 {
            icon::SPEAKER_X
        } else {
            icon::SPEAKER_HIGH
        };
        self.flash = Some((
            tr_with("Volume {v}%", &[("v", &format_args!("{:.0}", v))]),
            glyph,
        ));
    }

    fn keys(
        &mut self,
        ui: &Ui,
        cx: &mut Cx,
        pb: &mut Playback,
        fullscreen: bool,
        out: &mut Outcome,
    ) {
        if ui.ctx().egui_wants_keyboard_input() || Popup::is_any_open(ui.ctx()) {
            return;
        }
        let focused = ui.memory(|m| m.focused().is_some());
        let pressed = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        let (back, forward) = (f64::from(cx.cfg.skip_back), f64::from(cx.cfg.skip_forward));
        if pressed(Key::Escape) {
            if fullscreen {
                out.fullscreen = Some(false)
            } else {
                out.leave = true
            }
        }
        if pressed(Key::K) || (!focused && pressed(Key::Space)) {
            pb.set_paused(!pb.state.paused);
            self.wake(ui.input(|i| i.time));
        }
        // Arrows move the focus while a control has it (keyboard navigation).
        if !focused {
            let position = pb.state.position;
            if pressed(Key::ArrowLeft) || pressed(Key::J) {
                pb.seek(position - back);
                self.flash = Some((format!("-{back:.0}s"), icon::REWIND));
            }
            if pressed(Key::ArrowRight) || pressed(Key::L) {
                pb.seek(position + forward);
                self.flash = Some((format!("+{forward:.0}s"), icon::FAST_FORWARD));
            }
            for (key, step) in [(Key::ArrowUp, 5.0), (Key::ArrowDown, -5.0)] {
                if pressed(key) {
                    let v = pb.state.volume + step;
                    pb.set_volume(cx.cfg, v.min(100.0f64.max(pb.state.volume)));
                    self.flash_volume(pb);
                }
            }
        }
        if pressed(Key::F) || pressed(Key::F11) {
            out.fullscreen = Some(!fullscreen);
        }
        if pressed(Key::M) {
            let muted = !pb.state.muted;
            pb.set_muted(muted);
            self.flash = Some((
                if muted { tr("Muted") } else { tr("Sound on") }.into(),
                if muted {
                    icon::SPEAKER_X
                } else {
                    icon::SPEAKER_HIGH
                },
            ));
        }
        if pressed(Key::P) {
            out.pip = true;
        }
        if pressed(Key::N) {
            pb.next(cx.client, cx.cfg);
        }
        if pressed(Key::B) {
            pb.previous(cx.client, cx.cfg);
        }
        if pressed(Key::T) {
            pb.take_picture();
        }
        if pressed(Key::R) {
            self.flash = Some((pb.mark_section().into(), icon::REPEAT));
        }
        if pressed(Key::I) {
            self.stats = !self.stats;
        }
        if pressed(Key::S)
            && let Some((label, to)) = pb.skippable(cx.cfg)
        {
            pb.seek(to);
            self.flash = Some((
                crate::playback::skipped(label).to_owned(),
                icon::FAST_FORWARD,
            ));
        }
        for (key, kind) in [(Key::C, "Subtitle"), (Key::A, "Audio")] {
            if pressed(key) {
                self.cycle(cx, pb, kind);
            }
        }
        for (key, step) in [(Key::OpenBracket, -0.25), (Key::CloseBracket, 0.25)] {
            if pressed(key) {
                pb.set_speed(pb.speed + step);
                self.flash = Some((format!("{}×", pb.speed), icon::GAUGE));
            }
        }
        for (key, step) in [(Key::G, -0.1), (Key::H, 0.1)] {
            if pressed(key) {
                self.sub_delay += step;
                pb.set_property("sub-delay", &format!("{:.2}", self.sub_delay));
                self.flash = Some((
                    tr_with(
                        "Subtitle delay {sub_delay}s",
                        &[("sub_delay", &format_args!("{:+.1}", self.sub_delay))],
                    ),
                    icon::SUBTITLES,
                ));
            }
        }
        let digits = [
            Key::Num0,
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (n, key) in digits.into_iter().enumerate() {
            if pressed(key) {
                pb.seek_near(pb.duration() * n as f64 / 10.0);
            }
        }
    }

    fn cycle(&mut self, cx: &Cx, pb: &mut Playback, kind: &str) {
        let Some(c) = &pb.current else { return };
        let streams: Vec<(i32, String)> = c
            .stream
            .source
            .streams(kind)
            .map(|s| {
                let name = if kind == "Audio" {
                    s.display_title.clone()
                } else {
                    subtitle_name(s)
                };
                (s.index, name)
            })
            .collect();
        if kind == "Audio" {
            if streams.len() < 2 {
                return;
            }
            let at = streams
                .iter()
                .position(|s| Some(s.0) == c.audio)
                .map_or(0, |i| (i + 1) % streams.len());
            pb.set_audio(cx.client, cx.cfg, streams[at].0);
            self.flash = Some((streams[at].1.clone(), icon::WAVEFORM));
        } else {
            let at = c
                .sub
                .and_then(|s| streams.iter().position(|x| x.0 == s))
                .map_or(0, |i| i + 1);
            let next = streams.get(at);
            pb.set_subtitle(cx.client, cx.cfg, next.map(|s| s.0));
            self.flash = Some((
                next.map_or(tr("Subtitles off").into(), |s| s.1.clone()),
                icon::SUBTITLES,
            ));
        }
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        pb: &mut Playback,
        item: &Item,
        fullscreen: bool,
        slide: f32,
        out: &mut Outcome,
    ) {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        let shade = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 230.0), rect.max);
        p.add(Shape::gradient_rect(
            shade,
            Direction::TopDown,
            [Color32::TRANSPARENT, Color32::from_black_alpha(225)],
        ));
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), 130.0));
        p.add(Shape::gradient_rect(
            top,
            Direction::TopDown,
            [Color32::from_black_alpha(150), Color32::TRANSPARENT],
        ));

        let mut head = ui.new_child(UiBuilder::new().id_salt("head").max_rect(
            Rect::from_min_size(rect.min + vec2(18.0, 16.0), vec2(120.0, 44.0)),
        ));
        if round(
            &mut head,
            icon::ARROW_LEFT,
            tr("Back (keeps playing)"),
            44.0,
            true,
        )
        .clicked()
        {
            out.leave = true;
        }

        // A phone held upright has no room for one line of buttons.
        let narrow = rect.width() < NARROW;
        let up = second_line(rect);
        let area = Rect::from_min_max(
            pos2(rect.left() + MARGIN, rect.bottom() - 132.0 - up + slide),
            pos2(rect.right() - MARGIN, rect.bottom() - 18.0 + slide),
        );
        let (title, sub) = labels(item);
        let title = w::layout(
            &p,
            &title,
            theme::display(21.0),
            theme::text(),
            area.width() * 0.7,
            1,
        );
        shadowed(
            &p,
            area.min - vec2(0.0, if sub.is_empty() { 14.0 } else { 34.0 }),
            title,
            theme::text(),
        );
        line(
            &p,
            area.min - vec2(0.0, 6.0),
            &sub,
            regular(14.0),
            Color32::from_gray(205),
            area.width() * 0.7,
        );

        let mut body = ui.new_child(
            UiBuilder::new()
                .id_salt("body")
                .max_rect(area.with_min_y(area.top() + 24.0)),
        );
        body.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if pb.can_seek() {
            self.timeline(&mut body, cx, pb, area.width());
        } else {
            let live = pb.current.as_ref().is_some_and(|c| c.stream.live);
            body.label(
                RichText::new(if live { tr("● LIVE") } else { "" })
                    .font(semibold(13.0))
                    .color(theme::red()),
            );
        }
        body.spacing_mut().interact_size.y = 46.0;
        body.horizontal(|ui| {
            play_button(ui, pb, 46.0);
            ui.add_space(4.0);
            let many = pb.queue.len() > 1;
            if many && round(ui, icon::SKIP_BACK, tr("Previous (B)"), 40.0, true).clicked() {
                pb.previous(cx.client, cx.cfg);
            }
            if pb.can_seek() {
                let (b, f) = (cx.cfg.skip_back, cx.cfg.skip_forward);
                if round(
                    ui,
                    icon::REWIND,
                    &tr_with("Back {b} seconds (←)", &[("b", &b)]),
                    40.0,
                    true,
                )
                .clicked()
                {
                    pb.seek(pb.state.position - f64::from(b));
                }
                if round(
                    ui,
                    icon::FAST_FORWARD,
                    &tr_with("Forward {f} seconds (→)", &[("f", &f)]),
                    40.0,
                    true,
                )
                .clicked()
                {
                    pb.seek(pb.state.position + f64::from(f));
                }
            }
            if many {
                let name = tr("Next (N)");
                let mut r = w::round_untold(ui, icon::SKIP_FORWARD, name, 40.0, true);
                r = match pb.upcoming() {
                    Some(next) => r.on_hover_ui(|ui| {
                        let (card, _) = ui.allocate_exact_size(NEXT, Sense::hover());
                        next_up(ui.painter(), cx, card, next, name);
                    }),
                    None => r.on_hover_text(name),
                };
                if r.clicked() {
                    pb.next(cx.client, cx.cfg);
                }
            }
            // Phones have buttons for the volume.
            #[cfg(not(target_os = "android"))]
            self.volume(ui, cx, pb);
            if pb.can_seek() {
                ui.add_space(12.0);
                let mut time = format!("{} / {}", clock(pb.state.position), clock(pb.duration()));
                let live = pb.duration() <= 0.0;
                if !live && !pb.state.paused && !narrow {
                    let left = (pb.duration() - pb.state.position).max(0.0) / pb.speed.max(0.1);
                    let at = ends_at(crate::system::time_of_day(), left);
                    time = format!("{time}  ·  {}", tr_with("Ends at {time}", &[("time", &at)]));
                }
                ui.label(
                    RichText::new(time)
                        .font(regular(13.0))
                        .color(Color32::from_gray(215)),
                );
            }
            if !narrow {
                self.tools(ui, cx, pb, fullscreen, out);
            }
        });
        if narrow {
            body.horizontal(|ui| self.tools(ui, cx, pb, fullscreen, out));
        }
    }

    #[cfg(not(target_os = "android"))]
    fn volume(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        let quiet = pb.state.muted || pb.state.volume < 1.0;
        let glyph = if quiet {
            icon::SPEAKER_X
        } else {
            icon::SPEAKER_HIGH
        };
        if round(
            ui,
            glyph,
            if quiet {
                tr("Unmute (M)")
            } else {
                tr("Mute (M)")
            },
            40.0,
            true,
        )
        .clicked()
        {
            pb.set_muted(!pb.state.muted);
        }
        let shown = if pb.state.muted {
            0.0
        } else {
            pb.state.volume as f32 / 100.0
        };
        let v = bar(ui, 92.0, shown, 0.0, tr("Volume"));
        if (v.response.dragged() || v.response.clicked())
            && let Some(f) = v.pointer
        {
            pb.set_volume(cx.cfg, f64::from(f) * 100.0);
        }
    }

    /// Tracks, settings and what happens to the window, from the right.
    fn tools(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        pb: &mut Playback,
        fullscreen: bool,
        out: &mut Outcome,
    ) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (glyph, tip) = if fullscreen {
                (icon::CORNERS_IN, tr("Exit full screen (F)"))
            } else {
                (icon::CORNERS_OUT, tr("Full screen (F)"))
            };
            if round(ui, glyph, tip, 40.0, true).clicked() {
                out.fullscreen = Some(!fullscreen);
            }
            if round(
                ui,
                icon::PICTURE_IN_PICTURE,
                tr("Picture in picture (P)"),
                40.0,
                true,
            )
            .clicked()
            {
                out.pip = true;
            }
            if round(
                ui,
                icon::USERS_THREE,
                tr("Watch together"),
                40.0,
                pb.group.is_some(),
            )
            .clicked()
            {
                cx.act(Action::Dialog(Dialog::SyncPlay));
            }
            if pb.queue.len() > 1 {
                let r = round(ui, icon::QUEUE, tr("Queue"), 40.0, true);
                let opened = r.clicked();
                self.menu_open |= super::motion::menu(&r)
                    .width(420.0)
                    .show(|ui| {
                        let entries = pb.queue.len() as f32 * 50.0 + 34.0;
                        let most = QUEUE_HEIGHT.min(ui.ctx().content_rect().height() * 0.5);
                        ui.set_height(entries.min(most));
                        queue(ui, cx, pb, opened);
                    })
                    .is_some();
            }
            let r = round(
                ui,
                icon::SLIDERS_HORIZONTAL,
                tr("Playback settings"),
                40.0,
                true,
            );
            self.menu_open |= super::motion::menu(&r)
                .width(280.0)
                .show(|ui| self.settings_menu(ui, cx, pb))
                .is_some();
            let r = round(ui, icon::WAVEFORM, tr("Audio (A)"), 40.0, true);
            self.menu_open |= super::motion::menu(&r)
                .width(280.0)
                .show(|ui| self.audio_menu(ui, cx, pb))
                .is_some();
            let on = pb.current.as_ref().is_some_and(|c| c.sub.is_some());
            let r = round(ui, icon::SUBTITLES, tr("Subtitles (C)"), 40.0, on);
            // Stays open while searching.
            let many = pb
                .current
                .as_ref()
                .is_some_and(|c| c.stream.source.streams("Subtitle").count() > w::LONG_LIST);
            if r.clicked() {
                w::new_search(ui.ctx(), "subtitle-tracks");
            }
            let mut menu = super::motion::menu(&r).width(280.0);
            if many {
                menu = menu.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            }
            self.menu_open |= menu.show(|ui| self.sub_menu(ui, cx, pb)).is_some();
        });
    }

    fn timeline(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, width: f32) {
        let duration = pb.duration();
        let fraction = |s: f64| (s / duration) as f32;
        let b = bar(
            ui,
            width,
            fraction(pb.state.position),
            fraction(pb.state.cached_until),
            tr("Position"),
        );
        let p = ui.painter().clone();
        let Some(c) = &pb.current else { return };
        let chapters = c.detail.ready().map_or(&[][..], |d| &d.chapters);
        if chapters.len() > 1 {
            for ch in &chapters[1..] {
                let x =
                    b.rect.left() + b.rect.width() * fraction(from_ticks(ch.start_position_ticks));
                p.rect_filled(
                    Rect::from_center_size(pos2(x, b.rect.center().y), vec2(2.0, b.rect.height())),
                    0.0,
                    Color32::from_black_alpha(170),
                );
            }
        }
        if let Some(f) = b
            .pointer
            .filter(|_| b.response.hovered() || b.response.dragged())
        {
            let at = f64::from(f) * duration;
            let chapter = chapters
                .iter()
                .rfind(|c| from_ticks(c.start_position_ticks) <= at)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            let detail = c.detail.ready();
            let source = &c.stream.source.id;
            preview(
                ui,
                cx,
                detail,
                source,
                at,
                &chapter,
                pos2(b.rect.left() + b.rect.width() * f, b.rect.top()),
            );
        }
        if (b.response.drag_stopped() || b.response.clicked())
            && let Some(f) = b.pointer
        {
            pb.seek_near(f64::from(f) * duration);
        }
    }

    /// "Skip intro" and "Up next", shown independently of the other controls.
    fn prompts(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        let rect = ui.max_rect();
        // Always above the controls: moving the mouse shows them, and the button must not move away.
        let bottom = rect.bottom() - 178.0 - second_line(rect);
        let up_next = pb
            .upcoming()
            .filter(|_| {
                cx.cfg.autoplay_next
                    && pb.group.is_none()
                    && self.dismissed != pb.queue[pb.index].id
            })
            .cloned();
        let left = pb.duration() - pb.state.position;
        let near_end = pb.can_seek()
            && pb.duration() > 300.0
            && left > 0.0
            && (left < 25.0 || pb.outro_start().is_some_and(|o| pb.state.position >= o));
        if let (true, Some(next)) = (near_end, up_next) {
            let size = vec2(390.0, 120.0);
            let card =
                Rect::from_min_size(pos2(rect.right() - MARGIN - size.x, bottom - size.y), size);
            let p = ui.painter().clone();
            p.rect_filled(card, 24.0, Color32::from_rgba_unmultiplied(12, 12, 14, 240));
            p.rect_stroke(
                card,
                24.0,
                egui::Stroke::new(1.0, Color32::from_white_alpha(30)),
                egui::StrokeKind::Inside,
            );
            next_up(&p, cx, card.shrink(12.0), &next, tr("Up next"));
            let progress = 1.0 - (left / 25.0).clamp(0.0, 1.0) as f32;
            let track = Rect::from_min_size(card.min + vec2(12.0, 104.0), vec2(142.0, 4.0));
            p.rect_filled(track, 2.0, theme::hover());
            p.rect_filled(
                Rect::from_min_size(track.min, vec2(track.width() * progress, 4.0)),
                2.0,
                theme::text(),
            );
            let x = card.left() + 168.0;
            let row = Rect::from_min_size(pos2(x, card.top() + 64.0), vec2(210.0, 44.0));
            let mut row = ui.new_child(UiBuilder::new().id_salt("upnext").max_rect(row));
            row.horizontal(|ui| {
                if pill(ui, icon::PLAY, tr("Play now"), true).clicked() {
                    pb.next(cx.client, cx.cfg);
                }
                if round(ui, icon::X, tr("Keep watching"), 40.0, false).clicked() {
                    self.dismissed.clone_from(&pb.queue[pb.index].id);
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        } else if let Some((label, to)) = pb.skippable(cx.cfg) {
            let at = Rect::from_min_size(
                pos2(rect.right() - MARGIN - 170.0, bottom - 44.0),
                vec2(170.0, 44.0),
            );
            let mut b = ui.new_child(
                UiBuilder::new()
                    .id_salt("skip")
                    .max_rect(at)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            if pill(&mut b, icon::FAST_FORWARD, label, true).clicked() {
                pb.seek(to);
            }
        }
    }

    /// Reduced controls for the small floating player.
    pub fn mini_controls(&mut self, ui: &mut Ui, pb: &mut Playback, out: &mut Outcome) {
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, Color32::from_black_alpha(110));
        let mut center = ui.new_child(
            UiBuilder::new()
                .id_salt("mini-play")
                .max_rect(Rect::from_center_size(rect.center(), vec2(46.0, 46.0))),
        );
        play_button(&mut center, pb, 46.0);
        let top = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(rect.width() - 16.0, 34.0));
        let mut top = ui.new_child(
            UiBuilder::new()
                .id_salt("mini-top")
                .max_rect(top)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if round(&mut top, icon::X, tr("Stop"), 32.0, true).clicked() {
            out.close = true;
        }
        if round(&mut top, icon::ARROWS_OUT_SIMPLE, tr("Expand"), 32.0, true).clicked() {
            out.pip = true;
        }
        if pb.can_seek() {
            let f = (pb.state.position / pb.duration()) as f32;
            let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max);
            ui.painter()
                .rect_filled(track, 0.0, Color32::from_white_alpha(50));
            ui.painter().rect_filled(
                Rect::from_min_size(track.min, vec2(track.width() * f, 3.0)),
                0.0,
                theme::accent(),
            );
        }
    }
}

/// Trickplay thumbnail (if the server has them), chapter and time above the timeline.
const NEXT: egui::Vec2 = vec2(366.0, 80.0);

/// The still of what comes next, with its name beside it.
fn next_up(p: &egui::Painter, cx: &mut Cx, card: Rect, next: &Item, heading: &str) {
    let still = Rect::from_min_size(card.min, vec2(142.0, 80.0));
    w::artwork(p, cx, next, still, still, w::Art::Wide);
    let (x, width) = (still.right() + 14.0, card.right() - still.right() - 14.0);
    let at = |y: f32| pos2(x, card.top() + y);
    line(p, at(1.0), heading, regular(12.0), theme::muted(), width);
    let (title, sub) = labels(next);
    let name = if sub.is_empty() { &title } else { &sub };
    line(p, at(18.0), name, semibold(14.0), theme::text(), width);
}

fn preview(
    ui: &Ui,
    cx: &mut Cx,
    detail: Option<&Item>,
    source: &str,
    at: f64,
    chapter: &str,
    anchor: egui::Pos2,
) {
    let p = ui.painter();
    let best = detail.and_then(|d| {
        let sizes = d
            .trickplay
            .get(source)
            .or_else(|| d.trickplay.values().next())?;
        sizes
            .values()
            .min_by_key(|t| t.width.abs_diff(320))
            .map(|t| (d.id.clone(), t.clone()))
    });
    let width = 230.0;
    let mut y = anchor.y - 34.0;
    let x = anchor.x.clamp(
        ui.clip_rect().left() + width / 2.0 + 12.0,
        ui.clip_rect().right() - width / 2.0 - 12.0,
    );
    if let Some((id, t)) =
        best.filter(|(_, t)| t.interval > 0 && t.tile_width > 0 && t.tile_height > 0 && t.width > 0)
    {
        let frame =
            ((at * 1000.0 / f64::from(t.interval)) as u32).min(t.thumbnail_count.saturating_sub(1));
        let per = t.tile_width * t.tile_height;
        let path = format!(
            "/Videos/{id}/Trickplay/{width}/{per}.jpg?mediaSourceId={source}",
            width = t.width,
            per = frame / per
        );
        let size = vec2(width, width * t.height as f32 / t.width as f32);
        let r = Rect::from_min_size(pos2(x - width / 2.0, anchor.y - 40.0 - size.y), size);
        p.rect_filled(r.expand(2.0), 14.0, Color32::from_black_alpha(220));
        if let Some((tex, _)) = cx.images.get(cx.client, path) {
            let uv = tile_uv(frame % per, &t, tex.resolution());
            p.add(crate::images::textured(
                r,
                egui::CornerRadius::same(12),
                &tex,
                uv,
                p.opacity(),
            ));
        }
        p.rect_stroke(
            r,
            12.0,
            egui::Stroke::new(1.0, Color32::from_white_alpha(60)),
            egui::StrokeKind::Outside,
        );
        y = r.top() - 12.0;
    }
    let text = if chapter.is_empty() {
        clock(at)
    } else {
        format!("{chapter}  ·  {}", clock(at))
    };
    let g = w::layout(p, &text, semibold(12.5), theme::text(), 320.0, 1);
    let y = if y < anchor.y - 40.0 {
        anchor.y - 24.0
    } else {
        y
    };
    let r = Rect::from_center_size(pos2(x, y), g.size() + vec2(18.0, 8.0));
    p.rect_filled(r, r.height() / 2.0, Color32::from_black_alpha(210));
    p.galley(r.center() - g.size() / 2.0, g, theme::text());
}

/// The last tile sheet of a video is usually shorter, so rows are measured in pixels.
fn tile_uv(n: u32, t: &gstream_api::models::Trickplay, [w, h]: [usize; 2]) -> Rect {
    let (col, row) = ((n % t.tile_width) as f32, (n / t.tile_width) as f32);
    let size = vec2(t.width as f32 / w as f32, t.height as f32 / h as f32);
    Rect::from_min_size(pos2(col * size.x, row * size.y), size)
}

/// The time of day at which something with `left` seconds to go is over, when it is `now`.
fn ends_at(now: u32, left: f64) -> String {
    let at = (u64::from(now) + left.round() as u64) % 86_400;
    format!("{:02}:{:02}", at / 3600, at % 3600 / 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_end_after_midnight_is_in_the_morning() {
        assert_eq!(super::ends_at(22 * 3600, 3600.0 + 59.0), "23:00");
        assert_eq!(super::ends_at(23 * 3600 + 1800, 3600.0), "00:30");
    }

    use super::*;

    #[test]
    fn trickplay_tiles() {
        let t = gstream_api::models::Trickplay {
            width: 320,
            height: 180,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count: 113,
            interval: 10_000,
        };
        // Second sheet with only two rows: 113 = 100 + 13.
        let uv = tile_uv(12, &t, [3200, 360]);
        assert!((uv.left() - 0.2).abs() < 1e-5 && (uv.top() - 0.5).abs() < 1e-5);
        assert!((uv.width() - 0.1).abs() < 1e-5 && (uv.height() - 0.5).abs() < 1e-5);
    }
}
