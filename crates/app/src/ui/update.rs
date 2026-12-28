//! Settings → Updates: what is new, and the button that installs it.

use std::sync::LazyLock;

use eframe::egui::{
    self, Align, CursorIcon, Id, Layout, Rect, RichText, Role, Sense, Ui, UiBuilder, WidgetInfo,
    pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::Release;
use gstream_api::update::is_newer;

use super::settings::switch;
use super::status::{Sign, headline};
use super::widgets::{self as w, pill};
use super::{motion, symbol};
use crate::cx::{Action, Cx};
use crate::i18n::{tr, tr_with};
use crate::theme::{self, regular, semibold};
use crate::update::{Obstacle, Problem, Step, VERSION};

/// The versions up to this one, so that there is something to read without asking anybody.
static OWN: LazyLock<Vec<Release>> =
    LazyLock::new(|| changelog(include_str!("../../../../CHANGELOG.md")));

fn changelog(text: &str) -> Vec<Release> {
    text.split("\n## ")
        .skip(1)
        .filter_map(|part| {
            let (version, notes) = part.split_once('\n')?;
            let version = version.trim();
            version
                .starts_with(|c: char| c.is_ascii_digit())
                .then(|| Release {
                    version: version.to_owned(),
                    date: String::new(),
                    notes: notes.trim().to_owned(),
                })
        })
        .collect()
}

/// What GitHub knows, completed by what came with this version.
fn history(online: &[Release]) -> Vec<Release> {
    let mut out = online.to_vec();
    for own in OWN.iter() {
        match out.iter_mut().find(|r| r.version == own.version) {
            Some(r) if r.notes.is_empty() => r.notes.clone_from(&own.notes),
            Some(_) => {}
            None => out.push(own.clone()),
        }
    }
    out.sort_by(|a, b| {
        if is_newer(&a.version, &b.version) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    out
}

fn problem(p: Problem) -> &'static str {
    match p {
        Problem::Network => tr("The download broke off. Nothing was changed."),
        Problem::Interrupted => {
            tr("The connection was changed during the download. Nothing was changed.")
        }
        Problem::Untrusted => tr(
            "This download isn't signed by GStream's developer, so it was thrown away. Nothing was changed.",
        ),
        Problem::Folder => tr(
            "The files of GStream can't be replaced here. Close other windows of GStream and try again.",
        ),
        Problem::Busy => tr("Another window of GStream is updating already."),
    }
}

/// The notification about a new version, with the button that gets and installs it.
pub fn notice(ctx: &egui::Context, cx: &mut Cx) {
    let Some(version) = cx.updates.available().map(|r| r.version.clone()) else {
        return;
    };
    if cx.updates.later {
        return;
    }
    let step = cx.updates.step();
    let blocked = cx.updates.obstacle();
    egui::Area::new(Id::unique("update-notice"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_TOP, vec2(-18.0, 84.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(270.0);
                    let title = tr_with("GStream {version} is available", &[("version", &version)]);
                    w::wrapped(ui, &title, semibold(14.5), theme::text());
                    let detail = match step {
                        Step::Loading(done, total) if total > 0 => tr_with(
                            "{done} of {total} MB",
                            &[
                                ("done", &(done / 1_000_000)),
                                ("total", &(total / 1_000_000)),
                            ],
                        ),
                        Step::Loading(..) => tr("Asking GitHub").to_owned(),
                        Step::Checking => tr("Signature, checksum and contents").to_owned(),
                        Step::Ready => tr("Checked. A restart finishes it.").to_owned(),
                        Step::Failed(p) => problem(p).to_owned(),
                        Step::Idle if blocked.is_some() => {
                            tr("This copy can't update itself.").to_owned()
                        }
                        Step::Idle => tr("Signed, and your settings stay.").to_owned(),
                    };
                    w::wrapped(ui, &detail, regular(12.5), theme::muted());
                    ui.horizontal(|ui| {
                        match step {
                            Step::Loading(..) => {
                                if pill(ui, icon::X, tr("Cancel"), false).clicked() {
                                    cx.updates.cancel();
                                }
                            }
                            Step::Checking => {}
                            Step::Ready => {
                                if pill(ui, icon::ARROW_CLOCKWISE, tr("Restart now"), true)
                                    .clicked()
                                {
                                    cx.act(Action::Restart);
                                }
                            }
                            _ if blocked.is_none() => {
                                if pill(ui, icon::ARROW_CIRCLE_UP, tr("Update"), true).clicked() {
                                    cx.updates.restart = true;
                                    cx.updates.prepare(cx.rt);
                                }
                            }
                            _ => {
                                if pill(ui, icon::GITHUB_LOGO, "GitHub", true).clicked() {
                                    let url =
                                        concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
                                    cx.act(Action::OpenUrl(url.into()));
                                }
                            }
                        }
                        if pill(ui, icon::LIST, tr("Details"), false).clicked() {
                            cx.go(crate::cx::Route::Updates);
                            cx.updates.later = true;
                        }
                        if pill(ui, "", tr("Later"), false).clicked() {
                            cx.updates.later = true;
                        }
                    });
                });
        });
}

fn card(ui: &mut Ui, cx: &mut Cx) {
    let step = cx.updates.step();
    let blocked = cx.updates.obstacle();
    let new = cx.updates.available().map(|r| r.version.clone());
    let checking = cx.updates.is_checking();
    let megabytes = |b: u64| format!("{:.0}", b as f64 / 1e6);
    let mut sign = Sign {
        color: theme::text(),
        glyph: icon::ARROW_CIRCLE_UP,
        progress: 0.0,
        busy: false,
    };
    let (title, detail) = match (&new, step) {
        (Some(v), Step::Loading(done, total)) => {
            sign.glyph = icon::DOWNLOAD_SIMPLE;
            if total > 0 {
                sign.progress = done as f32 / total as f32;
            } else {
                sign.busy = true;
            }
            let mut detail = if total > 0 {
                tr_with(
                    "{done} of {total} MB",
                    &[("done", &megabytes(done)), ("total", &megabytes(total))],
                )
            } else {
                tr("Asking GitHub").to_owned()
            };
            if cx.cfg.tor.enabled {
                detail += "  ·  ";
                detail += tr("through Tor");
            }
            (tr_with("Loading GStream {version}", &[("version", v)]), detail)
        }
        (Some(v), Step::Checking) => {
            sign.glyph = icon::SHIELD_CHECK;
            sign.busy = true;
            (
                tr_with("Checking GStream {version}", &[("version", v)]),
                tr("Signature, checksum and contents").to_owned(),
            )
        }
        (Some(v), Step::Ready) => {
            (sign.glyph, sign.color, sign.progress) = (icon::CHECK, theme::green(), 1.0);
            (
                tr_with("GStream {version} is ready", &[("version", v)]),
                tr("Checked and unpacked. GStream closes for a moment and comes back with everything as it was.").to_owned(),
            )
        }
        (Some(v), Step::Failed(p)) => {
            (sign.glyph, sign.color) = (icon::WARNING, theme::amber());
            (
                tr_with("GStream {version} wasn't installed", &[("version", v)]),
                problem(p).to_owned(),
            )
        }
        (Some(v), Step::Idle) => (
            tr_with("GStream {version} is available", &[("version", v)]),
            match blocked {
                None => tr_with(
                    "You have {version}. Settings, sign-ins and everything else stay as they are.",
                    &[("version", &VERSION)],
                ),
                Some(Obstacle::Development) => {
                    tr("This is a development build, which doesn't replace itself.").to_owned()
                }
                Some(Obstacle::NoKey) => tr("This build has no key to check updates with, so it doesn't install any.").to_owned(),
                Some(Obstacle::ReadOnly) => tr("GStream may not change its own folder. Use the installer from GitHub, or keep GStream in a folder of your own.").to_owned(),
            },
        ),
        (None, _) if checking => {
            sign.busy = true;
            (format!("GStream {VERSION}"), tr("Asking GitHub").to_owned())
        }
        (None, _) => {
            let detail = match (&cx.updates.error, cx.updates.checked) {
                (Some(_), _) => tr("Couldn't reach GitHub"),
                (None, true) => tr("You have the latest version"),
                (None, false) => tr("Not checked yet"),
            };
            if cx.updates.checked && cx.updates.error.is_none() {
                (sign.glyph, sign.color, sign.progress) = (icon::CHECK, theme::green(), 1.0);
            } else {
                sign.color = theme::faint();
            }
            (format!("GStream {VERSION}"), detail.to_owned())
        }
    };
    headline(ui, "update", &sign, &title, &detail, |ui| {
        match (new.is_some(), step) {
            (true, Step::Loading(..)) => {
                if pill(ui, icon::X, tr("Cancel"), false).clicked() {
                    cx.updates.cancel();
                }
            }
            (true, Step::Checking) => {
                ui.add_space(1.0);
            }
            (true, Step::Ready) => {
                if pill(ui, icon::ARROW_CLOCKWISE, tr("Restart now"), true).clicked() {
                    cx.act(Action::Restart);
                }
            }
            (true, _) if blocked.is_none() => {
                let text = if step == Step::Idle {
                    tr("Update now")
                } else {
                    tr("Try again")
                };
                let hint = tr(
                    "Loads, checks and installs the new version, then restarts GStream. While something plays, it waits for you.",
                );
                if pill(ui, icon::ARROW_CIRCLE_UP, text, true)
                    .on_hover_text(hint)
                    .clicked()
                {
                    cx.updates.restart = true;
                    cx.updates.prepare(cx.rt);
                }
            }
            (true, _) if blocked == Some(Obstacle::ReadOnly) => {
                if pill(ui, icon::GITHUB_LOGO, "GitHub", true).clicked() {
                    let url = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
                    cx.act(Action::OpenUrl(url.into()));
                }
            }
            _ => {}
        }
        if !matches!(step, Step::Loading(..) | Step::Checking | Step::Ready)
            && !checking
            && pill(ui, icon::MAGNIFYING_GLASS, tr("Check for updates"), false).clicked()
        {
            cx.act(Action::CheckUpdates);
        }
    });
}

pub fn settings(ui: &mut Ui, cx: &mut Cx) {
    card(ui, cx);
    switch(
        ui,
        tr("Look for updates"),
        tr(
            "Asks GitHub once per start, through Tor if Tor mode is on. It never downloads anything by itself.",
        ),
        &mut cx.cfg.check_updates,
    );
    if cx.cfg.check_updates {
        switch(
            ui,
            tr("Get updates ready by themselves"),
            tr(
                "Loads and checks a new version as soon as it is found, and says so. Installing it still takes your click.",
            ),
            &mut cx.cfg.prepare_updates,
        );
    }
    ui.add_space(10.0);
    ui.label(RichText::new(tr("Version history")).font(semibold(16.0)));
    let list = history(&cx.updates.releases);
    for (i, r) in list.iter().enumerate() {
        release(ui, r, i == 0);
    }
}

fn release(ui: &mut Ui, r: &Release, first: bool) {
    let id = Id::unique(("release", &r.version));
    let mut open = ui.data_mut(|d| *d.get_temp_mut_or(id, first));
    egui::Frame::NONE
        .fill(theme::surface())
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            let size = vec2(ui.available_width(), 36.0);
            let (rect, row) = ui.allocate_exact_size(size, Sense::click());
            if row.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
            let name = format!("GStream {}", r.version);
            row.widget_info(|| WidgetInfo::selected(Role::Button, true, open, &name));
            let row = row.on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter();
            w::focus_ring(p, &row, rect.expand2(vec2(8.0, 2.0)), 14.0);
            let mut line = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            line.label(RichText::new(&name).font(semibold(14.5)));
            let state = if r.version == VERSION {
                Some((tr("installed"), theme::green()))
            } else if is_newer(&r.version, VERSION) {
                Some((tr("new"), theme::text()))
            } else {
                None
            };
            if let Some((text, color)) = state {
                line.label(RichText::new(text).font(semibold(12.0)).color(color));
            }
            line.label(
                RichText::new(&r.date)
                    .font(regular(12.5))
                    .color(theme::faint()),
            );
            let glyph = if open {
                icon::CARET_UP
            } else {
                icon::CARET_DOWN
            };
            let at = pos2(rect.right() - 8.0, rect.center().y);
            symbol::paint(ui.painter(), at, glyph, regular(16.0), theme::muted());
            if open {
                motion::fresh(
                    ui,
                    &format!("notes {}", r.version),
                    0,
                    vec2(0.0, -6.0),
                    |ui| {
                        notes(ui, &r.notes);
                    },
                );
            }
        });
}

/// The little Markdown our changelog uses.
fn notes(ui: &mut Ui, text: &str) {
    if text.is_empty() {
        ui.label(RichText::new(tr("No description")).color(theme::faint()));
    }
    ui.spacing_mut().item_spacing.y = 5.0;
    for block in blocks(text) {
        match block {
            Block::Heading(t) => {
                ui.add_space(6.0);
                w::wrapped(ui, &t, semibold(13.5), theme::text());
            }
            Block::Point(t) => {
                let width = ui.available_width() - 18.0;
                let g = w::layout(
                    ui.painter(),
                    &t,
                    regular(13.0),
                    theme::muted(),
                    width,
                    usize::MAX,
                );
                let size = vec2(ui.available_width(), g.size().y);
                let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
                r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &t));
                let dot = Rect::from_min_size(rect.min, vec2(10.0, 17.0)).center();
                ui.painter().circle_filled(dot, 2.0, theme::faint());
                ui.painter()
                    .galley(rect.min + vec2(18.0, 0.0), g, theme::muted());
            }
            Block::Text(t) => w::wrapped(ui, &t, regular(13.0), theme::muted()),
        }
    }
    ui.add_space(6.0);
}

#[derive(Debug, PartialEq)]
enum Block {
    Heading(String),
    Point(String),
    Text(String),
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    // Whether the next line still belongs to the last block.
    let mut goes_on = false;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            goes_on = false;
        } else if let Some(point) = t.strip_prefix("- ").or(t.strip_prefix("* ")) {
            out.push(Block::Point(plain(point)));
            goes_on = true;
        } else if t.starts_with('#') || (t.starts_with("**") && t.ends_with("**") && t.len() > 4) {
            out.push(Block::Heading(plain(t.trim_start_matches('#').trim())));
            goes_on = false;
        } else if let (true, Some(Block::Point(last) | Block::Text(last))) =
            (goes_on, out.last_mut())
        {
            last.push(' ');
            *last += &plain(t);
        } else {
            out.push(Block::Text(plain(t)));
            goes_on = true;
        }
    }
    out
}

/// Without emphasis, code marks and the addresses of links.
fn plain(t: &str) -> String {
    let mut out = t.replace("**", "").replace('`', "");
    while let Some(middle) = out.find("](") {
        let (Some(start), Some(end)) = (out[..middle].rfind('['), out[middle..].find(')')) else {
            break;
        };
        let label = out[start + 1..middle].to_owned();
        out.replace_range(start..=middle + end, &label);
    }
    out
}

/// In the navigation, once there is something new.
pub fn badge(ui: &mut Ui, cx: &mut Cx) {
    if cx.updates.available().is_none() {
        return;
    }
    let r = w::round(
        ui,
        icon::ARROW_CIRCLE_UP,
        tr("Update available"),
        38.0,
        false,
    );
    let dot = r.rect.center() + vec2(11.0, -10.0);
    ui.painter().circle_filled(dot, 3.5, theme::green());
    if r.clicked() {
        cx.go(crate::cx::Route::Updates);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changelog_covers_this_version() {
        assert!(
            OWN.iter()
                .any(|r| r.version == VERSION && !r.notes.is_empty())
        );
        let online = [Release {
            version: "99.0.0".into(),
            ..Default::default()
        }];
        let all = history(&online);
        assert_eq!(all[0].version, "99.0.0");
        assert_eq!(all.last().unwrap().version, "0.1.0");
    }

    #[test]
    fn reads_our_markdown() {
        let text =
            "**New**\n- One `x`\n  goes on\n- [Two](https://a/b) and **three**\n\nText\n# End";
        let expected = [
            Block::Heading("New".into()),
            Block::Point("One x goes on".into()),
            Block::Point("Two and three".into()),
            Block::Text("Text".into()),
            Block::Heading("End".into()),
        ];
        assert_eq!(blocks(text), expected);
        assert_eq!(plain("odd ]( here"), "odd ]( here");
    }
}
