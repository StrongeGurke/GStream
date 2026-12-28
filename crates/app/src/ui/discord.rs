//! What Discord shows, with a preview: in the settings, the setup and the island.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Painter, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::Client;
use gstream_api::models::{Item, Kind, Link as Page};
use gstream_api::net;

use super::settings::{row, select, switch};
use super::status::{self, Sign};
use super::widgets::{self as w, chip, pill};
use super::{motion, symbol};
use crate::cx::{Action, Cx};
use crate::discord::{self, Playing, Status};
use crate::i18n::{mark, tr, tr_with};
use crate::images::{Images, cover, textured};
use crate::presence::{
    BUILT_IN, BUILT_IN_TEMPLATES, Button, Discord, FIELDS, Headline, LOGO, Level, Link, Look,
    Media, Now, PLACEHOLDERS, Picture, STANDARD, Share, Template, Time, Verb, compose, is_asset,
    level, unknown,
};
use crate::theme::{self, regular, semibold};

const PORTAL: &str = "https://discord.com/developers/applications";
/// Stands for the cover of an example.
const EXAMPLE: &str = "https://image.tmdb.org/t/p/w500/example.jpg";

// --- State ---

fn title(cfg: &Discord) -> String {
    if !cfg.enabled {
        return tr("Discord status is off").into();
    }
    if cfg.id().is_none() {
        return tr("Application ID missing").into();
    }
    match discord::status() {
        Status::Off | Status::Connecting => tr("Connecting to Discord").into(),
        Status::Missing => tr("Discord isn't running").into(),
        Status::Connected if cfg.hush => tr("Connected, showing nothing").into(),
        Status::Connected => tr("Connected to Discord").into(),
        Status::Refused(_) => tr("Discord refused").into(),
    }
}

/// Fits next to a symbol.
pub fn short(cfg: &Discord) -> &'static str {
    match discord::status() {
        _ if !cfg.enabled => tr("Off"),
        _ if cfg.id().is_none() => tr("Not set up"),
        _ if cfg.hush => tr("Private"),
        Status::Connected => tr("Connected"),
        Status::Refused(_) => tr("Discord refused"),
        _ => tr("Not connected"),
    }
}

fn detail(cfg: &Discord) -> String {
    if !cfg.enabled {
        return tr("Your friends don't see what you play.").into();
    }
    if cfg.id().is_none() {
        return tr("Discord only accepts programs with an ID. It takes a minute to make your own.")
            .into();
    }
    match discord::status() {
        Status::Off | Status::Connecting => {
            tr("GStream talks to the Discord app on this PC.").into()
        }
        Status::Missing => tr("As soon as it runs and something plays, GStream connects.").into(),
        Status::Connected => match discord::playing().map(|p| level(cfg, &p.now())) {
            None => tr("Something appears on your profile when you play something.").into(),
            Some(Level::Full) => tr("Your profile shows what is playing.").into(),
            Some(Level::Vague) => {
                tr("Your profile shows that something is playing, but not what.").into()
            }
            Some(Level::Nothing) => tr("Your profile shows nothing right now.").into(),
        },
        Status::Refused(why) => tr_with("Its answer: {why}", &[("why", &why)]),
    }
}

fn sign(cfg: &Discord) -> Sign {
    let s = discord::status();
    let ready = cfg.enabled && cfg.id().is_some();
    let on = ready && s == Status::Connected;
    let trouble = cfg.enabled && (!ready || matches!(s, Status::Refused(_)));
    Sign {
        color: if trouble {
            theme::amber()
        } else if on {
            theme::green()
        } else if ready {
            theme::text()
        } else {
            theme::faint()
        },
        glyph: icon::DISCORD_LOGO,
        progress: if on { 1.0 } else { 0.0 },
        busy: ready && s == Status::Connecting,
    }
}

fn card(ui: &mut Ui, cfg: &mut Discord) {
    let (sign, title, detail) = (sign(cfg), title(cfg), detail(cfg));
    let label = tr("Discord status");
    status::card(
        ui,
        "discord",
        &sign,
        &title,
        &detail,
        &mut cfg.enabled,
        label,
    );
}

// --- Preview ---

/// Something to show while nothing plays. Old enough to belong to everybody.
fn example(m: Media) -> Item {
    let page = |name: &str, url: &str| Page {
        name: name.into(),
        url: url.into(),
    };
    let i = Item {
        external_urls: vec![page("IMDb", "https://www.imdb.com/title/tt0063350/")],
        remote_trailers: vec![page("Trailer", "https://www.youtube.com/watch?v=example")],
        community_rating: Some(7.6),
        ..Item::default()
    };
    match m {
        Media::Movie => Item {
            kind: Kind::Movie,
            name: "Night of the Living Dead".into(),
            production_year: Some(1968),
            genres: vec!["Horror".into()],
            ..i
        },
        Media::Episode => Item {
            kind: Kind::Episode,
            name: "The Clampetts Strike Oil".into(),
            series_name: "The Beverly Hillbillies".into(),
            season_name: tr_with("Season {n}", &[("n", &1)]),
            parent_index_number: Some(1),
            index_number: Some(1),
            production_year: Some(1962),
            genres: vec!["Comedy".into()],
            ..i
        },
        Media::Music => Item {
            kind: Kind::Audio,
            name: "Gymnopédie No. 1".into(),
            artists: vec!["Erik Satie".into()],
            album: "Trois Gymnopédies".into(),
            production_year: Some(1888),
            genres: vec!["Classical".into()],
            ..i
        },
        Media::Live => Item {
            kind: Kind::TvChannel,
            name: "NASA TV".into(),
            current_program: Some(Box::new(Item {
                kind: Kind::Program,
                name: "Earth from Orbit".into(),
                ..Item::default()
            })),
            ..i
        },
    }
}

/// The card on a Discord profile, as close as it makes sense. `art` is there after sign-in.
fn preview(ui: &mut Ui, cfg: &Discord, media: Media, art: Option<(&mut Images, &Client)>) {
    let live = discord::playing().filter(|p| Media::of(&p.item) == media);
    let sample = example(media);
    let length = if media == Media::Music { 201.0 } else { 5760.0 };
    let clock = chrono::Utc::now().timestamp();
    let now = match &live {
        Some(p) => p.now(),
        None => Now {
            item: &sample,
            source: None,
            position: length * 0.4,
            duration: length,
            paused: false,
            cover: Some(EXAMPLE),
            libraries: Some(&[]),
            server: "",
            clock,
        },
    };
    let a = compose(cfg, &now);
    if live.is_some() && a.as_ref().is_some_and(|a| a.start.is_some()) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));
    }
    // Everything but the time decides whether this is a new picture.
    let key = a.as_ref().map(|a| {
        let mut json = a.to_json();
        json["timestamps"] = a.start.is_some().into();
        json.to_string()
    });
    egui::Frame::NONE
        .fill(Color32::from_rgb(20, 20, 24))
        .stroke(Stroke::new(1.0, theme::line()))
        .corner_radius(20.0)
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            // About as wide as on a profile.
            let width = ui.available_width().min(460.0);
            motion::fresh(ui, "discord-preview", key, vec2(0.0, 8.0), |ui| {
                ui.set_width(width);
                let Some(a) = a else {
                    ui.allocate_ui(vec2(width, 118.0), |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.label(RichText::new(tr("Nothing is shown.")).color(theme::muted()));
                        });
                    });
                    return;
                };
                let app = if a.name.is_empty() {
                    "GStream"
                } else {
                    &a.name
                };
                let head = match a.verb {
                    Verb::Playing => tr("Playing"),
                    Verb::Watching => tr("Watching {name}"),
                    Verb::Listening => tr("Listening to {name}"),
                    Verb::Competing => tr("Competing in {name}"),
                };
                let head = head.replace("{name}", app);
                w::line(
                    &ui.painter().clone(),
                    ui.cursor().min,
                    &head,
                    semibold(12.0),
                    theme::muted(),
                    width,
                );
                ui.add_space(26.0);
                let (rect, r) = ui.allocate_exact_size(vec2(width, 92.0), Sense::hover());
                let p = ui.painter().clone();
                let mut left = rect.left();
                if !a.large.is_empty() {
                    let picture = Rect::from_min_size(rect.min, Vec2::splat(92.0));
                    let own = live.as_deref();
                    image(&p, picture, &a.large, 12.0, media, own, art);
                    left = picture.right() + 16.0;
                    if !a.small.is_empty() {
                        let c = picture.right_bottom() - vec2(9.0, 9.0);
                        p.circle_filled(c, 17.0, Color32::from_rgb(20, 20, 24));
                        let small = Rect::from_center_size(c, Vec2::splat(28.0));
                        image(&p, small, &a.small, 14.0, media, own, None);
                    }
                }
                let room = rect.right() - left;
                let mut y = rect.top() + 2.0;
                let title = if a.name.is_empty() {
                    "GStream"
                } else {
                    &a.name
                };
                for (text, font, color) in [
                    (title, semibold(15.0), theme::text()),
                    (&a.details, regular(13.5), theme::text()),
                    (&a.state, regular(13.5), theme::muted()),
                    // Listening shows it as a third line.
                    (
                        if a.verb == Verb::Listening {
                            &a.large_text
                        } else {
                            ""
                        },
                        regular(13.5),
                        theme::muted(),
                    ),
                ] {
                    if !text.is_empty() {
                        y = w::line(&p, pos2(left, y), text, font, color, room).bottom() + 2.0;
                    }
                }
                if let Some(start) = a.start {
                    let at = (clock - start).max(0) as f64;
                    let y = rect.bottom() - 9.0;
                    match a.end.map(|e| (e - start) as f64).filter(|d| *d > 0.0) {
                        Some(d) => progress(&p, left, rect.right(), y, at, d),
                        None => {
                            let text = w::clock(at);
                            let at = pos2(left, y - 8.0);
                            w::line(&p, at, &text, semibold(12.5), theme::green(), room);
                        }
                    }
                }
                let spoken = [head.as_str(), &a.details, &a.state].join(", ");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &spoken));
                let texts = [&a.large_text, &a.small_text];
                let texts: Vec<&str> = texts
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .map(|t| &**t)
                    .collect();
                if !texts.is_empty() {
                    r.on_hover_text(texts.join("\n"));
                }
                if !a.buttons.is_empty() {
                    ui.add_space(12.0);
                }
                for (label, url) in &a.buttons {
                    let (rect, r) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
                    ui.painter().rect_filled(rect, 10.0, theme::hover());
                    let g = w::layout(
                        ui.painter(),
                        label,
                        semibold(13.0),
                        theme::text(),
                        width - 24.0,
                        1,
                    );
                    ui.painter()
                        .galley(rect.center() - g.size() / 2.0, g, theme::text());
                    r.on_hover_text(url);
                }
            });
        });
}

fn progress(p: &Painter, left: f32, right: f32, y: f32, at: f64, length: f64) {
    let (a, b) = (w::clock(at.min(length)), w::clock(length));
    let a = w::layout(p, &a, regular(11.5), theme::muted(), 80.0, 1);
    let b = w::layout(p, &b, regular(11.5), theme::muted(), 80.0, 1);
    let (from, to) = (left + a.size().x + 10.0, right - b.size().x - 10.0);
    let bar = Rect::from_min_max(pos2(from, y - 2.0), pos2(to, y + 2.0));
    p.rect_filled(bar, 2.0, Color32::from_white_alpha(45));
    let k = (at / length).clamp(0.0, 1.0) as f32;
    p.rect_filled(bar.with_max_x(egui::lerp(from..=to, k)), 2.0, theme::text());
    let half = a.size().y / 2.0;
    p.galley(pos2(left, y - half), a, theme::muted());
    p.galley(pos2(to + 10.0, y - half), b, theme::muted());
}

/// GStream's own picture is shown as it is, the cover as the library has it. Everything else is
/// only known to Discord.
fn image(
    p: &Painter,
    rect: Rect,
    source: &str,
    radius: f32,
    media: Media,
    live: Option<&Playing>,
    art: Option<(&mut Images, &Client)>,
) {
    if source == LOGO {
        let id = Id::unique("discord-logo");
        let tex = p.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id));
        let tex = tex.or_else(|| {
            let bytes = include_bytes!("../../../../assets/icon-256.png");
            let image = crate::images::decode(bytes)?;
            let options = egui::TextureOptions::LINEAR;
            let tex = p.ctx().load_texture("discord-logo", image, options);
            p.ctx().data_mut(|d| d.insert_temp(id, tex.clone()));
            Some(tex)
        });
        if let Some(tex) = tex {
            let uv = cover(tex.resolution(), rect);
            let radius = CornerRadius::same(radius as u8);
            p.add(textured(rect, radius, &tex, uv, p.opacity()));
        }
        return;
    }
    let known = live.filter(|l| l.now().cover == Some(source));
    if let (Some(l), Some((images, client))) = (known, art) {
        images.paint(p, client, rect, l.item.poster().as_ref(), radius);
        return;
    }
    p.rect_filled(rect, radius, Color32::from_rgb(44, 44, 54));
    let glyph = match media {
        _ if source != EXAMPLE && known.is_none() => icon::IMAGE,
        Media::Movie => icon::FILM_SLATE,
        Media::Episode => icon::TELEVISION_SIMPLE,
        Media::Music => icon::MUSIC_NOTES,
        Media::Live => icon::BROADCAST,
    };
    symbol::paint(
        p,
        rect.center(),
        glyph,
        regular(rect.width() * 0.42),
        theme::muted(),
    );
}

/// The preview with a choice of what is in it.
fn stage(ui: &mut Ui, cfg: &Discord, art: Option<(&mut Images, &Client)>) -> Media {
    let id = Id::unique("discord-media");
    let playing = discord::playing().map(|p| Media::of(&p.item));
    let mut index = ui
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or_else(|| playing.map_or(0, |m| m as usize));
    let tabs = Media::ALL.map(|m| (m as usize, tr(m.name())));
    motion::tabs(ui, "discord-media", &mut index, &tabs);
    ui.data_mut(|d| d.insert_temp(id, index));
    let media = Media::ALL[index.min(3)];
    preview(ui, cfg, media, art);
    media
}

// --- Templates ---

fn templates(ui: &mut Ui, cfg: &mut Discord) {
    ui.horizontal_wrapped(|ui| {
        let current = cfg.current().name;
        for name in BUILT_IN_TEMPLATES {
            if chip(ui, tr(name), current == name).clicked() {
                cfg.template = name.into();
            }
        }
        for t in &cfg.templates {
            if chip(ui, &t.name, current == t.name).clicked() {
                cfg.template.clone_from(&t.name);
            }
        }
    });
}

fn manage(ui: &mut Ui, cfg: &mut Discord) {
    let own = !cfg.is_built_in();
    let hint = if own {
        tr("Changes are saved right away.")
    } else {
        tr("This one stays as it is. Change something, and GStream makes a copy for you.")
    };
    row(ui, tr("Template"), hint, |ui| {
        if own && w::round(ui, icon::TRASH, tr("Delete"), 38.0, false).clicked() {
            cfg.templates.retain(|t| t.name != cfg.template);
            cfg.template = STANDARD.into();
            return;
        }
        if w::round(ui, icon::COPY, tr("Duplicate"), 38.0, false).clicked() {
            let mut t = cfg.current();
            t.name = cfg.free_name(tr(&t.name));
            cfg.template.clone_from(&t.name);
            cfg.templates.push(t);
        }
        if own {
            // Half a name could be one that exists.
            let mut name = cfg.template.clone();
            let width = ui.available_width().min(220.0);
            late(ui, "discord-template", &mut name, tr("Name"), width);
            if name.trim() != cfg.template && !name.trim().is_empty() {
                let name = cfg.free_name(&name);
                let old = std::mem::replace(&mut cfg.template, name.clone());
                if let Some(t) = cfg.templates.iter_mut().find(|t| t.name == old) {
                    t.name = name;
                }
            }
        }
    });
}

/// An input that only counts when it's finished: with Enter, by going elsewhere, or by pasting.
fn late(ui: &mut Ui, id: &str, text: &mut String, hint: &str, width: f32) {
    let key = Id::unique(("late", id));
    let draft = ui.data(|d| d.get_temp::<String>(key));
    let mut draft = draft.unwrap_or_else(|| text.clone());
    let before = draft.chars().count();
    let r = w::input(ui, id, &mut draft, hint, false, width);
    let pasted = draft.chars().count() > before + 1;
    if r.has_focus() && !pasted {
        ui.data_mut(|d| d.insert_temp(key, draft));
    } else {
        ui.data_mut(|d| d.remove::<String>(key));
        if r.lost_focus() || pasted {
            *text = draft;
        }
    }
}

// --- Editor ---

/// A text with a menu of placeholders.
fn field(ui: &mut Ui, id: &str, title: &str, hint: &str, text: &mut String) {
    let wrong =
        unknown(text).map(|n| tr_with("There is no {name}.", &[("name", &format!("{{{n}}}"))]));
    row(ui, title, wrong.as_deref().unwrap_or(hint), |ui| {
        let id = format!("discord-{id}");
        let r = w::round(
            ui,
            icon::BRACKETS_CURLY,
            tr("Insert a placeholder"),
            38.0,
            false,
        );
        motion::menu(&r).width(330.0).show(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            egui::ScrollArea::vertical()
                .max_height(340.0)
                .show(ui, |ui| {
                    for (name, _, meaning) in PLACEHOLDERS {
                        let label = format!("{{{name}}}  ·  {}", tr(meaning));
                        if w::entry(ui, "", &label) {
                            insert(ui.ctx(), &id, text, &format!("{{{name}}}"));
                        }
                    }
                });
        });
        let width = ui.available_width();
        w::input(ui, &id, text, "", false, width);
    });
}

/// Where the cursor was, or at the end.
fn insert(ctx: &egui::Context, id: &str, text: &mut String, part: &str) {
    let state = egui::text_edit::TextEditState::load(ctx, Id::unique(id));
    let at = state.and_then(|s| s.cursor.char_range());
    let at = at.map_or(usize::MAX, |r| r.primary.index.0);
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    text.insert_str(byte, part);
}

fn picture(ui: &mut Ui, id: &str, title: &str, hint: &str, p: &mut Picture) {
    let kind = |p: &Picture| match p {
        Picture::Cover => 0,
        Picture::Logo => 1,
        Picture::Nothing => 2,
        Picture::Own(_) => 3,
    };
    let before = kind(p);
    let mut now = before;
    let options = [
        (mark("Cover"), 0),
        (mark("GStream logo"), 1),
        (mark("None"), 2),
        (mark("Own picture"), 3),
    ];
    select(ui, title, hint, &mut now, &options);
    if now != before {
        *p = match now {
            0 => Picture::Cover,
            1 => Picture::Logo,
            2 => Picture::Nothing,
            _ => Picture::Own(String::new()),
        };
    }
    if let Picture::Own(source) = p {
        let good = source.is_empty() || is_asset(source) || net::is_public(source, "");
        let hint = if good {
            tr("A public https address, or the name of a picture you uploaded to your application.")
        } else {
            tr("Not usable. It takes a public https address without keys, or a name.")
        };
        address(ui, id, tr("Address or name"), hint, source);
    }
}

fn address(ui: &mut Ui, id: &str, title: &str, hint: &str, text: &mut String) {
    row(ui, title, hint, |ui| {
        let width = ui.available_width();
        w::input(
            ui,
            &format!("discord-{id}"),
            text,
            "https://…",
            false,
            width,
        );
    });
}

fn look(ui: &mut Ui, l: &mut Look) {
    select(
        ui,
        tr("Activity"),
        "",
        &mut l.verb,
        &[
            (mark("Watching"), Verb::Watching),
            (mark("Listening"), Verb::Listening),
            (mark("Playing"), Verb::Playing),
            (mark("Competing"), Verb::Competing),
        ],
    );
    let brackets = tr("What is in [square brackets] disappears when a value in it is missing.");
    field(ui, "first", tr("First line"), brackets, &mut l.first);
    field(ui, "second", tr("Second line"), "", &mut l.second);
    let name = tr("Instead of the name of the application. Discord may ignore it.");
    field(ui, "name", tr("Name"), name, &mut l.name);
    select(
        ui,
        tr("In the member list"),
        tr("What follows your name there."),
        &mut l.headline,
        &[
            (mark("First line"), Headline::First),
            (mark("Second line"), Headline::Second),
            (mark("Name"), Headline::App),
        ],
    );
    select(
        ui,
        tr("Time"),
        "",
        &mut l.time,
        &[
            (mark("Progress"), Time::Progress),
            (mark("Time since the start"), Time::Elapsed),
            (mark("None"), Time::Nothing),
        ],
    );
    let covers = tr(
        "Covers come from public databases your server knows, such as TMDB. Without one there, the logo appears.",
    );
    picture(ui, "large", tr("Large picture"), covers, &mut l.large);
    if l.large != Picture::Nothing {
        field(
            ui,
            "large-text",
            tr("Text of the large picture"),
            "",
            &mut l.large_text,
        );
        picture(ui, "small", tr("Small picture"), "", &mut l.small);
        if l.small != Picture::Nothing {
            field(
                ui,
                "small-text",
                tr("Text of the small picture"),
                "",
                &mut l.small_text,
            );
        }
    }
    buttons(ui, &mut l.buttons);
}

fn buttons(ui: &mut Ui, list: &mut Vec<Button>) {
    let mut gone = None;
    for (i, b) in list.iter_mut().enumerate() {
        let title = tr_with("Button {n}", &[("n", &(i + 1))]);
        let kind = |l: &Link| match l {
            Link::Info => 0,
            Link::Trailer => 1,
            Link::Own(_) => 2,
        };
        field(ui, &format!("button-{i}"), &title, "", &mut b.label);
        let before = kind(&b.link);
        let mut now = before;
        let options = [
            (mark("Page about the title"), 0),
            (mark("Trailer"), 1),
            (mark("Own address"), 2),
        ];
        row(
            ui,
            tr("Leads to"),
            tr("Only shown when there is such a page."),
            |ui| {
                if w::round(ui, icon::TRASH, tr("Remove"), 38.0, false).clicked() {
                    gone = Some(i);
                }
                let name = options.iter().find(|o| o.1 == now).map_or("", |o| tr(o.0));
                let r = w::chip_with(ui, "", name, icon::CARET_DOWN, false);
                motion::menu(&r).show(|ui| {
                    for (name, v) in options {
                        if w::choice(ui, "", tr(name), v == now) {
                            now = v;
                        }
                    }
                });
            },
        );
        if now != before {
            b.link = match now {
                0 => Link::Info,
                1 => Link::Trailer,
                _ => Link::Own(String::new()),
            };
        }
        if let Link::Own(url) = &mut b.link {
            let hint = if url.is_empty() || net::is_public(url, "") {
                tr("Everybody who sees your profile can open it.")
            } else {
                tr("Not usable. It takes a public https address without keys.")
            };
            address(ui, &format!("link-{i}"), tr("Address"), hint, url);
        }
    }
    if let Some(i) = gone {
        list.remove(i);
    }
    if list.len() < 2 {
        let hint = tr("Up to two. Your friends see them, on your own profile Discord hides them.");
        row(ui, tr("Buttons"), hint, |ui| {
            if pill(ui, icon::PLUS, tr("Add"), false).clicked() {
                list.push(Button {
                    label: tr("About this title").into(),
                    link: Link::Info,
                });
            }
        });
    }
}

// --- Privacy ---

fn hush(ui: &mut Ui, cfg: &mut Discord) {
    switch(
        ui,
        tr("Keep it private for now"),
        tr("Shows nothing until you turn this off or GStream ends."),
        &mut cfg.hush,
    );
}

fn privacy(ui: &mut Ui, cfg: &mut Discord, views: &[Item]) {
    hush(ui, cfg);
    let p = &mut cfg.privacy;
    for m in Media::ALL {
        ui.push_id(m as usize, |ui| {
            select(
                ui,
                tr(m.name()),
                "",
                &mut p.share[m as usize],
                &[
                    (mark("Show everything"), Share::Everything),
                    (mark("Only the kind"), Share::Kind),
                    (mark("Show nothing"), Share::Nothing),
                ],
            );
        });
    }
    choices(
        ui,
        tr("Never show"),
        tr("Applies to every template. Choose what stays out."),
        FIELDS.map(|(f, name)| (f, tr(name).to_owned())),
        &mut p.hidden,
    );
    let libraries = views.iter().map(|v| (v.id.clone(), v.name.clone()));
    if !views.is_empty() {
        choices(
            ui,
            tr("Private libraries"),
            tr("Titles from these are never named."),
            libraries,
            &mut p.libraries,
        );
    }
    switch(
        ui,
        tr("Never name titles for adults"),
        tr(
            "Goes by the age rating on your server, from 18 on. Titles without one aren't recognized.",
        ),
        &mut p.no_adult,
    );
    switch(ui, tr("Show while paused"), "", &mut p.while_paused);
    row(
        ui,
        tr("Never in there"),
        tr(
            "The address of your server, file paths, sign-in data and private links. GStream checks everything for them, your own texts included.",
        ),
        |ui| {
            symbol::alone(ui, icon::SHIELD_CHECK, regular(24.0), theme::green());
        },
    );
}

/// Chips of which any number can be on.
fn choices<T: Ord + Clone>(
    ui: &mut Ui,
    title: &str,
    hint: &str,
    all: impl IntoIterator<Item = (T, String)>,
    on: &mut std::collections::BTreeSet<T>,
) {
    egui::Frame::NONE
        .fill(theme::surface())
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(20, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            w::wrapped(ui, title, semibold(14.5), theme::text());
            w::wrapped(ui, hint, regular(12.5), theme::muted());
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal_wrapped(|ui| {
                for (value, name) in all {
                    let active = on.contains(&value);
                    let glyph = if active { icon::EYE_SLASH } else { icon::EYE };
                    if w::chip_with(ui, glyph, &name, "", active).clicked() && !on.remove(&value) {
                        on.insert(value);
                    }
                }
            });
        });
}

// --- Application ---

/// Where the id comes from. Returns whether the user wants to go there.
fn application(ui: &mut Ui, cfg: &mut Discord) -> bool {
    let bad = !cfg.app.trim().is_empty() && !discord::is_id(cfg.app.trim());
    let hint = if bad {
        tr("That isn't an ID. It has 17 to 20 digits.")
    } else if BUILT_IN.is_some() {
        tr("Optional. This build of GStream brings one along.")
    } else {
        tr("Discord shows its name as the program. The ID is public, not a password.")
    };
    row(ui, tr("Application ID"), hint, |ui| {
        let width = ui.available_width();
        late(ui, "discord-app", &mut cfg.app, "123456789012345678", width);
    });
    let mut go = false;
    row(
        ui,
        tr("Make your own"),
        tr(
            "Sign in to Discord's developer page, choose “New Application”, call it GStream and copy the Application ID from “General Information”.",
        ),
        |ui| {
            go = pill(ui, icon::ARROW_SQUARE_OUT, tr("Open the page"), false).clicked();
        },
    );
    go
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(semibold(16.0)));
}

// --- Pages ---

pub fn settings(ui: &mut Ui, cx: &mut Cx) {
    let d = &mut cx.cfg.discord;
    card(ui, d);
    let missing = d.id().is_none();
    let mut portal = false;
    if missing {
        portal = application(ui, d);
    }
    heading(ui, tr("Preview"));
    let media = stage(ui, d, Some((&mut *cx.images, cx.client)));
    heading(ui, tr("Template"));
    templates(ui, d);
    manage(ui, d);
    let mut t = d.current();
    switch(
        ui,
        tr("The same for everything"),
        tr("Otherwise movies, series, music and live TV each have their own look."),
        &mut t.uniform,
    );
    let title = if t.uniform {
        tr("Look").to_owned()
    } else {
        format!("{}  ·  {}", tr("Look"), tr(media.name()))
    };
    heading(ui, &title);
    let slot = t.slot(media);
    ui.push_id(("discord-look", slot), |ui| look(ui, &mut t.looks[slot]));
    keep(d, t);
    heading(ui, tr("Privacy"));
    privacy(ui, d, cx.views);
    if !missing {
        heading(ui, tr("Application"));
        portal = application(ui, d);
    }
    if portal {
        cx.act(Action::OpenUrl(PORTAL.into()));
    }
}

fn keep(d: &mut Discord, t: Template) {
    if t != d.current() {
        d.keep(t);
    }
}

/// The short form in the island: on, off, private, another template.
pub fn panel(ui: &mut Ui, cx: &mut Cx) {
    ui.spacing_mut().item_spacing.y = 10.0;
    let d = &mut cx.cfg.discord;
    card(ui, d);
    if d.enabled {
        stage(ui, d, Some((&mut *cx.images, cx.client)));
        templates(ui, d);
        hush(ui, d);
    }
    if pill(ui, icon::GEAR, tr("More about Discord"), false).clicked() {
        cx.act(Action::Go(crate::cx::Route::Discord));
    }
}

/// During the setup.
pub fn setup(ui: &mut Ui, cfg: &mut Discord) {
    card(ui, cfg);
    if cfg.enabled && cfg.id().is_none() && application(ui, cfg) {
        ui.ctx().open_url(egui::OpenUrl::new_tab(PORTAL));
    }
    stage(ui, cfg, None);
    templates(ui, cfg);
}
