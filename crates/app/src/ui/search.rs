use crate::i18n::{mark, tr, tr_with};
use std::time::Instant;

use eframe::egui::{
    CursorIcon, Id, Key, Rect, RichText, Role, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, pos2,
    vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::discover::{Seerr, Title};
use gstream_api::models::{Item, Kind};
use gstream_api::taste::Ident;

use super::widgets::{
    Art, artwork, carousel, empty, failed, focus_ring, heading, info, item_menu, labels, layout,
    line, open, pill, playable, spinner,
};
use super::{motion, symbol};
use crate::beyond::{Allowed, Beyond, State};
use crate::cx::{Action, Cx, Route};
use crate::finder::Finder;
use crate::services::SeerrState;
use crate::task::Load;
use crate::theme::{self, MARGIN, display, regular, semibold};

/// The query text itself lives in the island.
#[derive(Default)]
pub struct Search {
    finder: Finder,
    groups: [Vec<Item>; GROUPS.len()],
    /// What was most likely meant.
    top: Option<Item>,
    genres: Load<Vec<Item>>,
    beyond: Beyond,
    /// Whether Seerr is signed in, and the session then.
    seerr: Option<(bool, Option<Seerr>)>,
    /// Titles of `beyond` that the rows above don't show already.
    outside: Vec<Title>,
    /// Versions of the titles and of the rows `outside` was made of.
    made_of: (u64, u64),
}

const GROUPS: [(&str, &[Kind], Art); 11] = [
    (mark("Movies"), &[Kind::Movie], Art::Poster),
    (mark("Shows"), &[Kind::Series], Art::Poster),
    (mark("Episodes"), &[Kind::Episode], Art::Wide),
    (mark("People"), &[Kind::Person], Art::Square),
    (mark("Collections"), &[Kind::BoxSet], Art::Poster),
    (mark("Artists"), &[Kind::MusicArtist], Art::Square),
    (mark("Albums"), &[Kind::MusicAlbum], Art::Square),
    (mark("Songs"), &[Kind::Audio], Art::Square),
    (mark("Books"), &[Kind::Book, Kind::AudioBook], Art::Poster),
    (mark("Photos"), &[Kind::Photo, Kind::PhotoAlbum], Art::Wide),
    (
        mark("Videos & more"),
        &[
            Kind::Video,
            Kind::MusicVideo,
            Kind::Playlist,
            Kind::TvChannel,
        ],
        Art::Wide,
    ),
];

impl Search {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, query: &str) {
        let query = query.trim();
        let version = self.finder.version;
        if let Some(wait) = self.finder.update(cx.client, cx.rt, query, Instant::now()) {
            ui.ctx().request_repaint_after(wait);
        }
        if self.finder.version != version {
            self.sort(query);
        }
        if query.is_empty() {
            self.idle(ui, cx);
            return;
        }
        self.look_beyond(ui, cx, query);
        let nothing = self.groups.iter().all(Vec::is_empty) && self.outside.is_empty();
        if nothing && let Some(e) = self.finder.error.clone() {
            // Not the same as finding nothing. The others may still have something.
            if !self.beyond.busy() && failed(ui, &e) {
                self.finder.retry();
            }
            if self.beyond.busy() {
                spinner(ui);
            }
            return;
        }
        if nothing {
            ui.add_space(theme::top() + 6.0);
            self.sources(ui, cx);
            if self.finder.busy() || self.beyond.busy() {
                spinner(ui);
                return;
            }
            let unsure = self.beyond.sources().iter().any(|s| s.1 != State::Answered);
            let text = if unsure {
                tr("Not every source answered, so there may be more.").to_owned()
            } else {
                tr_with(
                    "Nothing matches “{query}”, neither on your server nor beyond it.",
                    &[("query", &query)],
                )
            };
            empty(ui, icon::MAGNIFYING_GLASS, tr("No results"), &text);
            return;
        }
        let scrolled = ScrollArea::vertical()
            .id_salt("search")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add_space(theme::top() + 2.0);
                self.sources(ui, cx);
                if let Some(item) = &self.top {
                    top_result(ui, cx, item);
                    ui.add_space(14.0);
                }
                for (n, (title, _, art)) in GROUPS.iter().enumerate() {
                    let items = &self.groups[n];
                    // Rows fade in as they arrive.
                    let id = Id::unique(("search-row", *title));
                    let k = ui.ctx().animate_bool_with_time(
                        id,
                        !items.is_empty(),
                        crate::ui::motion::secs(0.18),
                    );
                    if !items.is_empty() {
                        ui.scope(|ui| {
                            ui.multiply_opacity(k.max(0.05));
                            carousel(ui, cx, tr(title), items, *art);
                        });
                    }
                }
                let beyond = tr("Beyond your library");
                super::discover::row(ui, cx, beyond, &self.outside, false, true);
                super::widgets::page_end(ui);
            });
        super::touch::page(ui, &scrolled);
    }

    fn look_beyond(&mut self, ui: &Ui, cx: &mut Cx, query: &str) {
        let signed_in = cx
            .services
            .status()
            .is_some_and(|s| s.seerr == SeerrState::SignedIn);
        if self.seerr.as_ref().map(|(on, _)| *on) != Some(signed_in) {
            // The sign-in is in the Credential Manager, which isn't asked in every frame.
            let session = cx.cfg.requests.session(&cx.me.id).filter(|_| signed_in);
            self.seerr = Some((signed_in, session));
        }
        let allowed = Allowed {
            seerr: self.seerr.as_ref().and_then(|(_, s)| s.clone()),
            catalogue: cx
                .cfg
                .discovery
                .search_outside
                .then(|| gstream_api::discover::CINEMETA.to_owned()),
        };
        if let Some(wait) = self.beyond.update(cx.rt, query, allowed, Instant::now()) {
            ui.ctx().request_repaint_after(wait);
        }
        cx.catalogue.want();
        let made_of = (self.beyond.version, self.finder.version);
        if self.made_of != made_of {
            self.made_of = made_of;
            let here: Vec<Ident> = self.groups[..2]
                .iter()
                .flatten()
                .filter_map(Ident::of)
                .collect();
            self.outside.clone_from(&self.beyond.titles);
            self.outside.retain(|t| {
                let ident = Ident::from_title(t);
                !here.iter().any(|h| h.surely(&ident))
            });
        }
    }

    /// Who was asked, how far each is and how much it found.
    fn sources(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let beyond = self.beyond.sources();
        if beyond.is_empty() && self.finder.error.is_none() {
            return;
        }
        let server = if self.finder.error.is_some() {
            State::Failed
        } else if self.finder.busy() {
            State::Asking
        } else {
            State::Answered
        };
        let here = self.groups.iter().map(Vec::len).sum();
        let mut all = vec![(mark("Your server"), server, here)];
        all.extend(beyond);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(MARGIN);
            ui.spacing_mut().item_spacing.x = 8.0;
            for (name, state, count) in &all {
                source(ui, tr(name), *state, *count);
            }
            let has = |wanted| all.iter().any(|(_, s, _)| *s == wanted);
            if has(State::SignedOut)
                && pill(ui, icon::PLUG, tr("Sign in to Seerr again"), false).clicked()
            {
                cx.go(Route::Requests);
            }
            if has(State::Failed)
                && pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked()
            {
                self.beyond.retry(cx.rt);
                if server == State::Failed {
                    self.finder.retry();
                }
            }
        });
        ui.add_space(6.0);
    }

    /// Once per answer instead of once per frame.
    fn sort(&mut self, query: &str) {
        for (group, (_, kinds, _)) in self.groups.iter_mut().zip(GROUPS) {
            group.clear();
            group.extend(
                self.finder
                    .items()
                    .filter(|i| kinds.contains(&i.kind))
                    .cloned(),
            );
        }
        self.top = best(query, &self.groups).cloned();
    }

    fn idle(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.genres.is_idle() {
            let client = cx.client.clone();
            self.genres = cx.rt.fetch(async move { client.genres("").await });
        }
        self.genres.poll();
        ui.add_space(theme::top() + 20.0);
        ui.horizontal(|ui| {
            ui.add_space(MARGIN);
            ui.vertical(|ui| {
                super::widgets::page_title(ui, tr("Search"));
                ui.label(
                    RichText::new(tr("Start typing, or browse by genre.")).color(theme::muted()),
                );
                ui.add_space(14.0);
                ui.set_max_width(ui.available_width() - MARGIN);
                if let Some(g) = self.genres.ready() {
                    super::library::genres(ui, cx, g, "", false);
                }
            });
        });
    }
}

/// Groups that something is looked for by name in, the likeliest first: movies, shows, people,
/// artists, albums and collections.
const NAMED: [usize; 6] = [0, 1, 3, 5, 6, 4];

/// The one result that stands out: its name is what was typed, or starts with it. Films and shows
/// go first where names are equally close, and otherwise the order of the server counts.
fn best<'a>(query: &str, groups: &'a [Vec<Item>]) -> Option<&'a Item> {
    let typed = query.trim().to_lowercase();
    // One letter says nothing about what is meant.
    typed.chars().nth(1)?;
    let near = |item: &&Item| {
        let name = item.name.to_lowercase();
        let rest = name.strip_prefix(&typed)?;
        Some(match rest.chars().next() {
            None => 0,
            Some(c) if !c.is_alphanumeric() => 1,
            Some(_) => 2,
        })
    };
    NAMED
        .iter()
        .flat_map(|n| &groups[*n])
        .filter_map(|i| Some((near(&i)?, i)))
        // The first of equals.
        .min_by_key(|(near, _)| *near)
        .map(|(_, i)| i)
}

/// The best result, large. Enter opens it without leaving the text field.
fn top_result(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    ui.horizontal(|ui| {
        ui.add_space(MARGIN);
        heading(ui, tr("Top result"));
    });
    let art = Art::of(item.kind);
    let height = 168.0;
    ui.horizontal(|ui| {
        ui.add_space(MARGIN);
        let width = (ui.available_width() - MARGIN).min(720.0);
        let size = vec2(width, height + 32.0);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        let lit = ui.ctx().animate_bool(r.id, r.hovered() || r.has_focus());
        let p = ui.painter().clone();
        p.rect_filled(
            rect,
            22.0,
            theme::surface().lerp_to_gamma(theme::raised(), lit),
        );
        let picture = vec2(height / art.ratio(), height);
        let picture = Rect::from_min_size(rect.min + vec2(16.0, 16.0), picture);
        let place = artwork(&p, cx, item, picture, picture, art);
        let left = picture.right() + 22.0;
        let room = rect.right() - 20.0 - left;
        let (title, sub) = labels(item);
        let title = layout(&p, &title, display(24.0), theme::text(), room, 2);
        let facts = match super::home::facts(item) {
            facts if facts.is_empty() => sub,
            facts => facts,
        };
        let mut y = picture.top() + 6.0;
        let below = y + title.size().y + 6.0;
        p.galley(pos2(left, y), title, theme::text());
        y = below;
        line(
            &p,
            pos2(left, y),
            &facts,
            regular(13.5),
            theme::muted(),
            room,
        );

        let row = Rect::from_min_max(
            pos2(left, picture.bottom() - 42.0),
            pos2(rect.right() - 20.0, picture.bottom()),
        );
        let mut row = ui.new_child(UiBuilder::new().id_salt("top").max_rect(row));
        let soon = crate::discover::not_yet(item).is_some();
        let play =
            playable(item.kind) && !soon && pill(&mut row, icon::PLAY, tr("Play"), true).clicked();
        let hint = p.layout_no_wrap(tr("Enter opens it").into(), regular(12.5), theme::faint());
        if room > 320.0 {
            let y = picture.bottom() - 21.0;
            let at = pos2(rect.right() - 20.0 - hint.size().x, y - hint.size().y / 2.0);
            let key = pos2(at.x - 14.0, y);
            symbol::paint(
                &p,
                key,
                icon::ARROW_ELBOW_DOWN_LEFT,
                regular(14.0),
                theme::faint(),
            );
            p.galley(at, hint, theme::faint());
        }
        focus_ring(&p, &r, rect, 22.0);
        info(&r, &format!("{}: {}", tr("Top result"), item.name));

        let typing = ui.memory(|m| m.has_focus(super::island::search_id()));
        if play {
            cx.act(Action::Play {
                item: item.clone(),
                from_start: false,
                shuffle: false,
            });
        } else if r.clicked() || (typing && ui.input(|i| i.key_pressed(Key::Enter))) {
            open(ui.ctx(), cx, item, place);
        }
        motion::context_menu(&r).show(|ui| item_menu(ui, cx, item));
        r.on_hover_cursor(CursorIcon::PointingHand);
    });
}

/// One source as a small capsule: a ring while it is asked, then the number of titles it knows.
fn source(ui: &mut Ui, name: &str, state: State, count: usize) {
    let (text, color) = match state {
        State::Asking => (String::new(), theme::muted()),
        State::Answered => (count.to_string(), theme::text()),
        State::SignedOut => (tr("signed out").into(), theme::amber()),
        State::Failed => (tr("doesn't answer").into(), theme::amber()),
    };
    let p = ui.painter();
    let label = p.layout_no_wrap(name.to_owned(), regular(12.5), theme::muted());
    let value = p.layout_no_wrap(text.clone(), semibold(12.5), color);
    let width = label.size().x + value.size().x.max(14.0) + 32.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 14.0, theme::surface());
    let y = rect.center().y;
    let at = pos2(rect.left() + 12.0, y - label.size().y / 2.0);
    let x = at.x + label.size().x + 8.0;
    p.galley(at, label, theme::muted());
    if state == State::Asking {
        super::widgets::spin(p, pos2(x + 6.0, y), 5.0, theme::muted());
    } else {
        super::motion::odometer(p, r.id, pos2(x, y), &text, semibold(12.5), color, false);
    }
    let known = if state == State::Asking {
        tr("searching…")
    } else {
        &text
    };
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {known}")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_result_is_what_was_typed() {
        let mut groups: [Vec<Item>; GROUPS.len()] = Default::default();
        let named = |name: &str| Item {
            name: name.into(),
            ..Default::default()
        };
        groups[0] = ["The Matrix", "Matrixfan", "Matrix Reloaded"]
            .map(named)
            .into();
        groups[1] = vec![named("Matrix")];
        // A song of that name isn't what stands out.
        groups[7] = vec![named("mat")];
        let top = |typed: &str| best(typed, &groups).map(|i| i.name.as_str());
        assert_eq!(top(" MATRIX "), Some("Matrix"));
        groups[1].clear();
        let top = |typed: &str| best(typed, &groups).map(|i| i.name.as_str());
        // A whole word before a part of one, then the order of the server.
        assert_eq!(top("matrix"), Some("Matrix Reloaded"));
        assert_eq!(top("mat"), Some("Matrixfan"));
        // Somewhere in the middle, or too little to tell.
        for typed in ["reloaded", "m", "", "é"] {
            assert_eq!(top(typed), None);
        }
    }
}
