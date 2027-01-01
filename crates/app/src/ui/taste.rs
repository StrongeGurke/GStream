//! What somebody can say about a title, taking it back, and the settings of discovery.

use eframe::egui::{self, Id, RichText, Ui, vec2};
use egui_phosphor::regular as icon;
use gstream_api::discover::Title;
use gstream_api::models::{Item, Kind};
use gstream_api::taste::{Ident, Opinion};

use super::motion;
use super::settings::{heading, row, switch};
use super::widgets::{self as w, pill};
use crate::cx::{Action, Cx};
use crate::discovery::Home;
use crate::i18n::{mark, tr, tr_count, tr_with};
use crate::theme::{self, regular, semibold};

const OPINIONS: [(Opinion, &str, &str); 6] = [
    (Opinion::More, icon::THUMBS_UP, mark("More like this")),
    (Opinion::Less, icon::THUMBS_DOWN, mark("Less like this")),
    (
        Opinion::NotInterested,
        icon::PROHIBIT,
        mark("Not interested"),
    ),
    (Opinion::Hidden, icon::EYE_SLASH, mark("Hide this title")),
    (Opinion::Seen, icon::CHECK_CIRCLE, mark("Already watched")),
    (
        Opinion::Ignore,
        icon::MINUS_CIRCLE,
        mark("Don't base suggestions on this"),
    ),
];

fn name(o: Opinion) -> &'static str {
    let found = OPINIONS.iter().find(|(x, ..)| *x == o);
    tr(found.map_or("", |(_, _, n)| n))
}

/// What stands said about a title: the thumb the server keeps for one of the library, else what
/// this PC noted.
fn said(cx: &Cx, about: &Ident, item: Option<&Item>) -> Option<Opinion> {
    match item.and_then(|i| cx.data_of(i).likes) {
        Some(true) => Some(Opinion::More),
        Some(false) => Some(Opinion::Less),
        None => cx.cfg.discovery.about(&cx.cfg.account_key(), about),
    }
}

fn say(about: &Ident, genres: &[String], opinion: Option<Opinion>, item: Option<&Item>) -> Action {
    Action::Say {
        about: about.clone(),
        genres: genres.to_vec(),
        opinion,
        item: item.cloned().map(Box::new),
    }
}

/// Whether the other thumb was chosen: this one steps back then.
fn passed_over(said: Option<Opinion>, thumb: Opinion) -> bool {
    matches!(said, Some(Opinion::More | Opinion::Less)) && said != Some(thumb)
}

/// The part of a title's menu about suggestions.
fn menu(
    ui: &mut Ui,
    cx: &mut Cx,
    about: &Ident,
    item: Option<&Item>,
    genres: &[String],
    offered: &[Opinion],
) {
    let said = said(cx, about, item);
    motion::submenu(ui, icon::SPARKLE, tr("Suggestions"), |ui| {
        ui.set_width(270.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        for (opinion, glyph, text) in OPINIONS {
            if !offered.contains(&opinion) {
                continue;
            }
            let on = said == Some(opinion);
            if w::choice(ui, glyph, tr(text), on) {
                cx.act(say(about, genres, (!on).then_some(opinion), item));
            }
        }
        if !genres.is_empty() {
            ui.separator();
            for g in genres.iter().take(4) {
                let text = tr_with("Hide {genre}", &[("genre", g)]);
                if w::entry(ui, icon::FUNNEL_X, &text) {
                    cx.act(Action::HideGenre(g.clone(), true));
                }
            }
        }
    });
}

/// The two that matter most as buttons of their own. One takes the other back, and the same click
/// again takes back what was said.
pub fn thumbs(
    ui: &mut Ui,
    cx: &mut Cx,
    about: &Ident,
    item: Option<&Item>,
    genres: &[String],
    size: f32,
) {
    let said = said(cx, about, item);
    for (opinion, glyph, text) in &OPINIONS[..2] {
        let on = said == Some(*opinion);
        let id = Id::unique(("passed-over", &about.name, glyph));
        let back = ui.ctx().animate_bool_with_time(
            id,
            passed_over(said, *opinion),
            motion::secs(motion::SWIFT),
        );
        let opacity = ui.opacity();
        ui.multiply_opacity(1.0 - 0.6 * back);
        if w::round(ui, glyph, tr(text), size, on).clicked() {
            cx.act(say(about, genres, (!on).then_some(*opinion), item));
        }
        ui.set_opacity(opacity);
    }
}

/// The same two on a cover somebody points at, small and in the corner opposite to "play". Returns
/// what a click on one of them says.
#[allow(clippy::too_many_arguments)]
pub fn hovered(
    ui: &Ui,
    p: &egui::Painter,
    cx: &Cx,
    about: &Ident,
    item: &Item,
    cover: egui::Rect,
    show: f32,
    clicked: bool,
) -> Option<Action> {
    let said = said(cx, about, Some(item));
    let mut out = None;
    for (n, (opinion, glyph, _)) in OPINIONS[..2].iter().enumerate() {
        let on = said == Some(*opinion);
        let at = cover.left_bottom() + vec2(24.0 + n as f32 * 34.0, -28.0);
        let hit = egui::Rect::from_center_size(at, egui::Vec2::splat(32.0));
        let over = ui.rect_contains_pointer(hit);
        let back = if over {
            theme::hover()
        } else {
            egui::Color32::from_black_alpha(150)
        };
        p.circle_filled(at, if over { 15.0 } else { 14.0 }, theme::alpha(back, show));
        let color = if on { theme::accent() } else { theme::text() };
        let dim = if passed_over(said, *opinion) {
            0.4
        } else {
            1.0
        };
        let id = Id::unique(("card-thumb", &item.id, n));
        let size = 15.0 * motion::pop(ui.ctx(), id, on);
        motion::fill(p, id, at, glyph, size, on, theme::alpha(color, show * dim));
        if over && clicked {
            out = Some(say(
                about,
                &item.genres,
                (!on).then_some(*opinion),
                Some(item),
            ));
        }
    }
    out
}

/// `thumbs` leaves out what has buttons beside the menu.
pub fn item_menu(ui: &mut Ui, cx: &mut Cx, item: &Item, thumbs: bool) {
    let Some(about) = Ident::of(item) else {
        return;
    };
    let mut offered = vec![Opinion::NotInterested, Opinion::Hidden];
    if !thumbs {
        offered.extend([Opinion::More, Opinion::Less]);
    }
    // "Already watched" is "Mark as watched" here, which the server should know too.
    if cx.data_of(item).played || item.kind == Kind::Series {
        offered.push(Opinion::Ignore);
    }
    menu(ui, cx, &about, Some(item), &item.genres, &offered);
}

pub fn title_menu(ui: &mut Ui, cx: &mut Cx, t: &Title) {
    let offered = [
        Opinion::More,
        Opinion::Less,
        Opinion::NotInterested,
        Opinion::Hidden,
        Opinion::Seen,
    ];
    menu(ui, cx, &Ident::from_title(t), None, &t.genres, &offered);
}

/// Offers to take the last opinion back, for a few seconds. Ctrl+Z does the same.
pub fn undo(ctx: &egui::Context, cx: &mut Cx, since: &mut Option<f64>) {
    const SHOWN: f64 = 7.0;
    let Some(at) = *since else {
        return;
    };
    let left = at + SHOWN - ctx.input(|i| i.time);
    if left <= 0.0 {
        *since = None;
        return;
    }
    ctx.request_repaint_after_secs(left as f32);
    let key = !ctx.egui_wants_keyboard_input()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
    if key {
        cx.act(Action::Undo);
    }
    egui::Area::new(Id::unique("undo-opinion"))
        .order(egui::Order::Foreground)
        .anchor(
            egui::Align2::CENTER_BOTTOM,
            vec2(0.0, -26.0 - super::widgets::above_dock(ctx)),
        )
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(16, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let text = RichText::new(tr("Noted for your suggestions."));
                        ui.label(text.font(semibold(13.5)));
                        if pill(ui, icon::ARROW_COUNTER_CLOCKWISE, tr("Undo"), true).clicked() {
                            cx.act(Action::Undo);
                        }
                    });
                });
        });
}

// --- Settings ---

#[derive(Default)]
pub struct Page {
    /// Asked before everything is forgotten.
    clearing: bool,
    search: String,
}

impl Page {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        switch(
            ui,
            tr("Personal suggestions"),
            tr(
                "Worked out on this PC from what your server says you watched, liked and marked as favorite, and from what you tell GStream here. Nothing of it is sent to anybody.",
            ),
            &mut cx.cfg.discovery.personal,
        );
        row(
            ui,
            tr("Refresh suggestions"),
            tr("They also follow by themselves after you watched something."),
            |ui| {
                if pill(ui, icon::ARROWS_CLOCKWISE, tr("Refresh"), false).clicked() {
                    cx.cfg.discovery.version += 1;
                    cx.act(Action::Toast(
                        tr("Suggestions are worked out again.").into(),
                    ));
                }
            },
        );
        switch(
            ui,
            tr("Popular titles without Seerr"),
            tr(
                "Loads the lists of popular films and series from Stremio's public catalogue (cinemeta). It learns your IP address, nothing about you.",
            ),
            &mut cx.cfg.requests.popular,
        );
        switch(
            ui,
            tr("Search the public catalogue too"),
            tr(
                "Off by default: what you type in the search then also goes to Stremio's public catalogue. Your library and history never do.",
            ),
            &mut cx.cfg.discovery.search_outside,
        );
        heading(ui, tr("Rows of the home page"));
        rows(ui, &mut cx.cfg.home, cx.cfg.discovery.personal);
        saved(ui, cx);
        self.genres(ui, cx);
        self.said(ui, cx);
    }

    fn genres(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let hidden = cx.cfg.feedback().hidden_genres;
        heading(ui, tr("Hidden genres"));
        if hidden.is_empty() {
            quiet(ui, tr("None. The menu of a title can hide its genres."));
        }
        ui.horizontal_wrapped(|ui| {
            for g in &hidden {
                if w::chip_with(ui, "", g, icon::X, false)
                    .on_hover_text(tr("Show again"))
                    .clicked()
                {
                    cx.act(Action::HideGenre(g.clone(), false));
                }
            }
        });
    }

    fn said(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let said = cx.cfg.feedback();
        heading(ui, tr("What you said about titles"));
        if said.remarks.is_empty() {
            quiet(
                ui,
                tr("Nothing yet. Right-click a title and open “Suggestions”."),
            );
        } else if said.remarks.len() > w::LONG_LIST {
            w::input(
                ui,
                "said-search",
                &mut self.search,
                tr("Search"),
                false,
                260.0,
            );
        }
        let typed = self.search.to_lowercase();
        let found = |r: &&gstream_api::taste::Remark| w::matches(&r.about.name, &typed);
        // Enough to find what was meant; the search leads to the rest.
        for r in said.remarks.iter().rev().filter(found).take(40) {
            let year = r.about.year.map(|y| format!(" ({y})")).unwrap_or_default();
            let shown = format!("{}{year}", r.about.name);
            row(ui, &shown, name(r.opinion), |ui| {
                if pill(ui, icon::X, tr("Forget"), false).clicked() {
                    cx.act(Action::Say {
                        about: r.about.clone(),
                        genres: Vec::new(),
                        opinion: None,
                        item: None,
                    });
                }
            });
        }
        if said.is_empty() {
            self.clearing = false;
            return;
        }
        row(
            ui,
            tr("Forget everything"),
            tr(
                "Opinions and hidden genres of this account. What you watched stays on your server.",
            ),
            |ui| {
                if !self.clearing {
                    self.clearing = pill(ui, icon::TRASH, tr("Forget"), false).clicked();
                    return;
                }
                if w::danger(ui, icon::TRASH, tr("Forget everything")).clicked() {
                    let key = cx.cfg.account_key();
                    cx.cfg.discovery.forget(&key);
                    self.clearing = false;
                }
                if pill(ui, icon::X, tr("Cancel"), false).clicked() {
                    self.clearing = false;
                }
            },
        );
    }
}

fn quiet(ui: &mut Ui, text: &str) {
    w::wrapped(ui, text, regular(13.0), theme::muted());
}

/// The saved views of this account, with a way to drop them.
fn saved(ui: &mut Ui, cx: &mut Cx) {
    let account = cx.cfg.account_key();
    let mine: Vec<(usize, String)> = (cx.cfg.pins.iter().enumerate())
        .filter(|(_, p)| p.account == account)
        .map(|(n, p)| (n, p.name.clone()))
        .collect();
    let unlisted = cx
        .cfg
        .unlisted
        .iter()
        .filter(|u| u.account == account)
        .count();
    if unlisted > 0 {
        let text = tr_count("{n} removed title", "{n} removed titles", unlisted);
        row(
            ui,
            &text,
            tr("Taken off “Continue watching” and “Next up”."),
            |ui| {
                if pill(ui, icon::ARROW_COUNTER_CLOCKWISE, tr("Show again"), false).clicked() {
                    cx.cfg.unlisted.retain(|u| u.account != account);
                }
            },
        );
    }
    if mine.is_empty() {
        return;
    }
    heading(ui, tr("Your saved views"));
    let mut gone = None;
    for (n, name) in mine {
        ui.push_id(n, |ui| {
            row(ui, &name, "", |ui| {
                let tip = tr_with("Remove {name}", &[("name", &name)]);
                if w::round(ui, icon::X, &tip, 30.0, false).clicked() {
                    gone = Some(n);
                }
            });
        });
    }
    if let Some(n) = gone {
        cx.cfg.pins.remove(n);
    }
}

fn rows(ui: &mut Ui, home: &mut Home, personal: bool) {
    switch(
        ui,
        tr("Spotlight"),
        tr("The large pictures at the top."),
        &mut home.spotlight,
    );
    let mut swap = None;
    let count = home.rows.len();
    for (n, (kind, on)) in home.rows.iter_mut().enumerate() {
        let name = tr(kind.name());
        let hint = if kind.is_personal() && !personal {
            tr("Needs personal suggestions.")
        } else if kind.hint().is_empty() {
            ""
        } else {
            tr(kind.hint())
        };
        ui.push_id(*kind as u8, |ui| {
            row(ui, name, hint, |ui| {
                w::toggle(ui, on, name);
                ui.add_space(6.0);
                for (glyph, text, to) in [
                    (icon::CARET_DOWN, tr("{name}: further down"), n + 1),
                    (icon::CARET_UP, tr("{name}: further up"), n.wrapping_sub(1)),
                ] {
                    let tip = text.replace("{name}", name);
                    ui.add_enabled_ui(to < count, |ui| {
                        if w::round(ui, glyph, &tip, 30.0, false).clicked() {
                            swap = Some((n, to));
                        }
                    });
                }
            });
        });
    }
    if let Some((a, b)) = swap {
        home.rows.swap(a, b);
    }
    let standard = Home {
        spotlight: home.spotlight,
        ..Home::default()
    };
    if *home != standard
        && pill(
            ui,
            icon::ARROW_COUNTER_CLOCKWISE,
            tr("Standard rows"),
            false,
        )
        .clicked()
    {
        *home = standard;
    }
}
