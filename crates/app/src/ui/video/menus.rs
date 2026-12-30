//! The menus of the player: subtitles, sound, and everything else.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;

use super::super::widgets::{self as w, choice, round};
use super::super::{equalizer, symbol};
use super::{ASPECTS, QUALITIES, VideoUi};
use crate::cx::{Action, Cx, Dialog};
use crate::i18n::{tr, tr_with};
use crate::playback::{Playback, Sleep, subtitle_name};
use crate::theme::{self, regular, semibold};

fn title(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new(text).size(12.0).color(theme::muted()));
    });
}

/// A size as steps of ten percent.
fn percent(ui: &mut Ui, name: &str, value: &mut f32) {
    let shown = format!("{:.0}%", *value * 100.0);
    stepper(ui, name, &shown, |d| {
        *value = (*value + d as f32 * 0.1).clamp(0.4, 3.0);
    });
}

impl VideoUi {
    pub(super) fn sub_menu(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        ui.spacing_mut().item_spacing.y = 1.0;
        let Some(c) = &pb.current else { return };
        let (first, second, item) = (c.sub, c.second_sub, c.item.clone());
        let streams: Vec<(i32, String, bool)> = c
            .stream
            .source
            .streams("Subtitle")
            .map(|s| (s.index, subtitle_name(s), s.is_text_subtitle_stream))
            .collect();
        let name = |index: Option<i32>| {
            let found = streams.iter().find(|s| Some(s.0) == index);
            found.map_or(tr("Off"), |s| s.1.as_str())
        };
        title(ui, tr("At the bottom"));
        let many = streams.len() > w::LONG_LIST;
        let mut entries = |ui: &mut Ui, typed: &str| {
            if choice(ui, "", tr("Off"), first.is_none()) {
                pb.set_subtitle(cx.client, cx.cfg, None);
            }
            for (index, name, _) in &streams {
                if w::matches(name, typed) && choice(ui, "", name, first == Some(*index)) {
                    pb.set_subtitle(cx.client, cx.cfg, Some(*index));
                }
            }
        };
        if many {
            w::search_list(ui, "subtitle-tracks", entries);
        } else {
            entries(ui, "");
        }
        if first.is_some() && streams.len() > 1 {
            title(ui, tr("A second one at the top"));
            super::super::motion::submenu(ui, icon::TRANSLATE, name(second), |ui| {
                ui.set_width(280.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                egui::ScrollArea::vertical()
                    .id_salt("second-tracks")
                    .max_height(300.0)
                    .show(ui, |ui| {
                        if choice(ui, "", tr("Off"), second.is_none()) {
                            pb.set_second_subtitle(cx.client, None);
                        }
                        for (index, name, _) in streams.iter().filter(|s| Some(s.0) != first) {
                            if choice(ui, "", name, second == Some(*index)) {
                                pb.set_second_subtitle(cx.client, Some(*index));
                            }
                        }
                    });
            });
        }
        ui.separator();
        if first.is_some() {
            delay_row(ui, tr("Delay"), &mut self.sub_delay, |v| {
                pb.set_property("sub-delay", v)
            });
        }
        let before = cx.cfg.player.clone();
        let p = &mut cx.cfg.player;
        percent(ui, tr("Size"), &mut p.sub_scale);
        if second.is_some() {
            delay_row(ui, tr("Delay at the top"), &mut self.second_delay, |v| {
                pb.set_property("secondary-sub-delay", v)
            });
            percent(ui, tr("Size at the top"), &mut p.second_scale);
            let at = format!("{}%", p.second_pos);
            stepper(ui, tr("Distance from the top"), &at, |d| {
                p.second_pos = (p.second_pos as i32 + d * 2).clamp(0, 60) as u32;
            });
        }
        let pictures = |index: Option<i32>| streams.iter().any(|s| Some(s.0) == index && !s.2);
        if pictures(first) || pictures(second) {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let text = tr("Subtitles made of pictures keep their own font and color.");
                let text = RichText::new(text).size(12.0).color(theme::muted());
                ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Wrap));
            });
        }
        if cx.cfg.player != before {
            cx.act(Action::ApplyPlayer);
        }
        let policy = &cx.me.policy;
        if (policy.is_administrator || policy.enable_subtitle_management)
            && w::entry(ui, icon::MAGNIFYING_GLASS, tr("Find subtitles…"))
        {
            cx.act(Action::Dialog(Dialog::Subtitles(item)));
        }
    }

    pub(super) fn audio_menu(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        ui.spacing_mut().item_spacing.y = 1.0;
        let Some(c) = &pb.current else { return };
        let selected = c.audio;
        let streams: Vec<(i32, String)> = c
            .stream
            .source
            .streams("Audio")
            .map(|s| (s.index, s.display_title.clone()))
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("audio-tracks")
            .max_height(300.0)
            .min_scrolled_height(300.0)
            .show(ui, |ui| {
                for (index, name) in &streams {
                    if choice(ui, "", name, selected == Some(*index)) {
                        pb.set_audio(cx.client, cx.cfg, *index);
                    }
                }
            });
        ui.separator();
        delay_row(ui, tr("Delay"), &mut self.audio_delay, |v| {
            pb.set_property("audio-delay", v)
        });
        let eq = equalizer::summary(&cx.cfg.player.equalizer, &cx.cfg.presets);
        let text = format!("{} · {eq}", tr("Equalizer"));
        if w::entry(ui, icon::SLIDERS_HORIZONTAL, &text) {
            cx.act(Action::Dialog(Dialog::Equalizer));
        }
        let mut normalize = cx.cfg.player.normalize;
        if choice(ui, icon::EQUALIZER, tr("Even out loudness"), normalize) {
            normalize = !normalize;
            cx.cfg.player.normalize = normalize;
            cx.act(Action::ApplyPlayer);
        }
    }

    pub(super) fn settings_menu(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback) {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.set_width(230.0);
        let Some(c) = &pb.current else { return };
        let method = c.stream.method;
        let (verdict, picked) = (c.verdict.clone(), c.picked);
        let versions: Vec<(String, String)> = c
            .versions()
            .iter()
            .map(|s| (s.id.clone(), s.name.clone()))
            .collect();
        let source = c.stream.source.id.clone();
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            symbol::alone(ui, icon::BROADCAST, regular(16.0), theme::muted());
            ui.label(
                RichText::new(tr(method.label()))
                    .size(12.0)
                    .color(theme::muted()),
            );
        });
        let limit = pb.bitrate.unwrap_or(cx.cfg.max_bitrate);
        super::super::motion::submenu(ui, icon::MONITOR_PLAY, tr("Quality"), |ui| {
            if !cx.me.policy.enable_video_playback_transcoding {
                ui.set_width(250.0);
                choice(ui, "", tr("Original"), true);
                let text = tr(
                    "This server doesn't convert video for your account, so everything plays in original quality.",
                );
                ui.label(RichText::new(text).size(12.0).color(theme::muted()));
                return;
            }
            for (name, value) in QUALITIES {
                if choice(ui, "", tr(name), limit == value) {
                    pb.bitrate = Some(value);
                    pb.reopen(cx.client, cx.cfg, None);
                }
            }
        });
        super::super::motion::submenu(
            ui,
            icon::GAUGE,
            &tr_with("Speed · {speed}×", &[("speed", &pb.speed)]),
            |ui| {
                ui.set_width(200.0);
                for s in [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
                    if choice(ui, "", &format!("{s}×"), (pb.speed - s).abs() < 0.01) {
                        pb.set_speed(s);
                    }
                }
            },
        );
        super::super::motion::submenu(
            ui,
            icon::CROP,
            &tr_with(
                "Picture · {aspect}",
                &[("aspect", &tr(ASPECTS[self.aspect].0))],
            ),
            |ui| {
                ui.set_width(200.0);
                for (i, (name, aspect, crop)) in ASPECTS.into_iter().enumerate() {
                    if choice(ui, "", tr(name), i == self.aspect) {
                        self.aspect = i;
                        pb.set_property("video-aspect-override", aspect);
                        pb.set_property("panscan", crop);
                    }
                }
            },
        );
        if versions.len() > 1 {
            super::super::motion::submenu(ui, icon::STACK, tr("Version"), |ui| {
                ui.set_width(380.0);
                let by_itself = tr("Best version");
                if choice(ui, icon::SPARKLE, by_itself, !picked) && picked {
                    pb.choose_version(cx.client, cx.cfg);
                }
                ui.separator();
                for (id, name) in &versions {
                    if choice(ui, "", name, *id == source) && *id != source {
                        pb.reopen(cx.client, cx.cfg, Some(id.clone()));
                    }
                    // What speaks for it, in two lines at most.
                    let reasons = verdict.of(id).map_or(&[][..], |j| &j.reasons);
                    for r in reasons.iter().take(2) {
                        ui.horizontal(|ui| {
                            ui.add_space(38.0);
                            let text = RichText::new(&r.text).size(12.0).color(theme::muted());
                            ui.add(egui::Label::new(text).truncate());
                        });
                    }
                }
            });
        }
        ui.separator();
        sleep_menu(ui, pb);
        let (glyph, text, on) = match pb.current.as_ref().and_then(|c| c.section) {
            None => (icon::REPEAT, tr("Repeat a section: start (R)"), false),
            Some((_, None)) => (icon::REPEAT, tr("Repeat a section: end (R)"), true),
            Some(_) => (icon::REPEAT, tr("Stop repeating (R)"), true),
        };
        if pb.can_seek() && choice(ui, glyph, text, on) {
            pb.mark_section();
        }
        if w::entry(ui, icon::CAMERA, tr("Save this picture (T)")) {
            pb.take_picture();
        }
        if choice(ui, icon::CHART_BAR, tr("Playback info (I)"), self.stats) {
            self.stats = !self.stats;
        }
        if w::entry(ui, icon::KEYBOARD, tr("Keyboard shortcuts")) {
            cx.act(Action::Dialog(Dialog::Shortcuts));
        }
    }
}

/// "Stop after this" and friends.
pub fn sleep_menu(ui: &mut Ui, pb: &mut Playback) {
    let text = match pb.sleep {
        None => tr("Sleep timer").to_owned(),
        Some(Sleep::End) => tr("Sleep timer · after this").to_owned(),
        Some(Sleep::At(at)) => {
            let left = at.saturating_duration_since(Instant::now()).as_secs();
            tr_with("Sleep timer · {n} min", &[("n", &(left.div_ceil(60)))])
        }
    };
    super::super::motion::submenu(ui, icon::MOON, &text, |ui| {
        ui.set_width(200.0);
        sleep_choices(ui, pb);
    });
}

pub fn sleep_choices(ui: &mut Ui, pb: &mut Playback) {
    ui.spacing_mut().item_spacing.y = 1.0;
    if choice(ui, "", tr("Off"), pb.sleep.is_none()) {
        pb.sleep = None;
    }
    if choice(ui, "", tr("After this title"), pb.sleep == Some(Sleep::End)) {
        pb.sleep = Some(Sleep::End);
    }
    for minutes in [15, 30, 45, 60, 90, 120] {
        if choice(
            ui,
            "",
            &tr_with("In {minutes} minutes", &[("minutes", &minutes)]),
            false,
        ) {
            pb.sleep = Some(Sleep::At(
                Instant::now() + Duration::from_secs(minutes * 60),
            ));
        }
    }
}

fn stepper(ui: &mut Ui, name: &str, value: &str, mut step: impl FnMut(i32)) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new(name).size(13.5));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if round(
                ui,
                icon::PLUS,
                &tr_with("{name}: more", &[("name", &name)]),
                30.0,
                true,
            )
            .clicked()
            {
                step(1);
            }
            ui.label(RichText::new(value).font(semibold(13.0)));
            if round(
                ui,
                icon::MINUS,
                &tr_with("{name}: less", &[("name", &name)]),
                30.0,
                true,
            )
            .clicked()
            {
                step(-1);
            }
        });
    });
}

fn delay_row(ui: &mut Ui, name: &str, value: &mut f64, apply: impl Fn(&str)) {
    let shown = format!("{:+.1}s", *value);
    stepper(ui, name, &shown, |d| {
        *value += f64::from(d) * 0.1;
        apply(&format!("{:.2}", *value));
    });
}
