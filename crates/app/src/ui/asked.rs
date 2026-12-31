//! Who asked for a film or series and who approved it, on its page. Only what Seerr records is
//! shown, to everybody who connected it; Gelato names nobody, and the page says that.

use std::time::{Duration, Instant};

use eframe::egui::{Frame, Margin, RichText, Sense, Ui, Vec2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::discover::{Approval, Asking, Progress, Release, Requester, Requests, Title};
use gstream_api::models::{Item, Kind};

use super::widgets as w;
use super::{motion, symbol};
use crate::cx::Cx;
use crate::i18n::{tr, tr_with};
use crate::task::Load;
use crate::theme::{self, regular, semibold};

/// How long a failed answer of Seerr stands before it is asked again.
const RETRY: Duration = Duration::from_secs(30);
/// How many requests of one title are listed.
const MOST: usize = 3;
const FACE: f32 = 36.0;

/// What the card is about.
struct About {
    /// Another title comes in anew.
    key: String,
    title: Option<Title>,
    streamed: bool,
    /// Not released yet.
    coming: bool,
}

#[derive(Default)]
pub struct Who {
    /// `None` if Seerr couldn't tell which title this is, so nothing is known about requests.
    list: Load<Option<Requests>>,
    /// What this session had asked for the title when the list was loaded: asking from the page
    /// loads it again.
    stage: Option<Option<crate::asking::Stage>>,
    /// When loading it failed.
    failed: Option<Instant>,
}

impl Who {
    /// On the page of a film or series of the library.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        if !matches!(item.kind, Kind::Movie | Kind::Series) {
            return;
        }
        let title = crate::discover::title_of(item);
        let streamed = gstream_api::is_streamed(item);
        let coming = crate::discover::not_yet(item).is_some();
        let about = About {
            key: item.id.clone(),
            title,
            streamed,
            coming,
        };
        self.draw(ui, cx, about, |ui, add| {
            super::detail::margin(ui, add);
        });
    }

    /// On the page of a title without anything to play, such as one that isn't out yet.
    pub fn of_title(&mut self, ui: &mut Ui, cx: &mut Cx, title: &Title) {
        let release = title.release(crate::discover::today());
        let about = About {
            key: title.name.clone(),
            title: Some(title.clone()),
            streamed: false,
            coming: matches!(release, Release::Coming(_)),
        };
        self.draw(ui, cx, about, |ui, add| add(ui));
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        about: About,
        place: impl FnOnce(&mut Ui, Box<dyn FnOnce(&mut Ui) + '_>),
    ) {
        let About {
            key,
            title,
            streamed,
            coming,
        } = about;
        let session = title.is_some_and(|t| self.load(cx, t));
        self.list.poll();
        let list = session.then(|| self.list.ready()).flatten();
        // Only a complete list can say that nobody asked.
        let known = list.and_then(Option::as_ref).is_some_and(|r| r.complete);
        let shown = list
            .and_then(Option::as_ref)
            .map(|r| r.list.as_slice())
            .unwrap_or_default();
        if shown.is_empty() && !streamed {
            return;
        }
        // Without an answer nothing is said about who it was.
        if session && list.is_none() {
            return;
        }
        let shown = shown.to_vec();
        motion::fresh(ui, "asked", (key, shown.len()), vec2(0.0, 8.0), |ui| {
            let add = move |ui: &mut Ui| {
                for a in shown.iter().take(MOST) {
                    card(ui, |ui| request(ui, cx, a, streamed, coming));
                }
                if shown.len() > MOST {
                    let more = tr_with("and {n} more", &[("n", &(shown.len() - MOST))]);
                    ui.label(RichText::new(more).color(theme::muted()));
                }
                if shown.is_empty() {
                    card(ui, |ui| {
                        note(ui, icon::LIGHTNING, tr("Added through Gelato"));
                        if known {
                            let text = tr("Not assigned to anyone");
                            ui.label(
                                RichText::new(text)
                                    .font(regular(13.0))
                                    .color(theme::muted()),
                            );
                        }
                    });
                }
                ui.add_space(8.0);
            };
            place(ui, Box::new(add));
        });
    }

    /// Starts loading once there is a session of Seerr and something to tell the title by.
    /// Returns whether there is a session.
    fn load(&mut self, cx: &Cx, title: Title) -> bool {
        let signed_in = cx
            .services
            .status()
            .is_some_and(|s| s.seerr == crate::services::SeerrState::SignedIn);
        if !signed_in {
            return false;
        }
        let Some(seerr) = cx.cfg.requests.session(&cx.me.id) else {
            return false;
        };
        if title.tmdb.is_none() && title.imdb.is_none() {
            return false;
        }
        if matches!(self.list, Load::Failed(_)) && self.failed.is_none() {
            self.failed = Some(Instant::now());
        }
        // Asked again when somebody is still on the page a while later, without a clock of its
        // own: an idle app stays idle.
        let again = self.failed.is_some_and(|t| t.elapsed() > RETRY);
        let stage = cx.asked.about(&title).cloned();
        if again || self.stage.as_ref() != Some(&stage) {
            self.failed = None;
            self.stage = Some(stage);
            self.list = cx.rt.fetch(async move {
                // Entries of Gelato often only have the number of IMDb.
                let tmdb = match title.tmdb {
                    Some(n) => Some(n),
                    None => seerr.lookup(&title).await?.and_then(|t| t.tmdb),
                };
                match tmdb {
                    Some(n) => seerr.asked_by(n, title.series).await.map(Some),
                    None => Ok(None),
                }
            });
        }
        true
    }
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(theme::raised())
        .corner_radius(16)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(24.0, 10.0);
                add(ui);
            });
        });
    ui.add_space(6.0);
}

fn request(ui: &mut Ui, cx: &mut Cx, a: &Asking, streamed: bool, coming: bool) {
    person(ui, cx, tr("Requested by"), &a.by);
    match &a.approval {
        Approval::By(who) => person(ui, cx, tr("Approved by"), who),
        Approval::Declined(Some(who)) => person(ui, cx, tr("Declined by"), who),
        Approval::Automatic => note(ui, icon::CHECK_CIRCLE, tr("Approved automatically")),
        Approval::Waiting => note(ui, icon::HOURGLASS, tr("Waiting for approval")),
        Approval::Declined(None) => note(ui, icon::PROHIBIT, tr("Declined")),
        Approval::Unknown => {}
    }
    let state = match a.progress {
        // Seerr takes Gelato's entries for files; what isn't out yet can't be there.
        Progress::Approved | Progress::Available if coming => None,
        Progress::Waiting | Progress::Declined => None,
        Progress::Approved => Some((icon::DOWNLOAD_SIMPLE, tr("On its way"))),
        Progress::Failed => Some((icon::WARNING_CIRCLE, tr("Failed"))),
        Progress::Available => Some((icon::CHECK, tr("Available"))),
    };
    if let Some((glyph, text)) = state {
        note(ui, glyph, text);
    }
    let mut source = if streamed { "Seerr · Gelato" } else { "Seerr" }.to_owned();
    if !a.seasons.is_empty() {
        let list = a
            .seasons
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        source = format!(
            "{}  ·  {source}",
            tr_with("Seasons {list}", &[("list", &list)])
        );
    }
    ui.label(
        RichText::new(source)
            .font(regular(12.5))
            .color(theme::faint()),
    );
}

/// A picture, what the person did and their name.
fn person(ui: &mut Ui, cx: &mut Cx, did: &str, who: &Requester) {
    let name = if who.name.is_empty() {
        tr("Someone")
    } else {
        &who.name
    };
    let account = (cx.people.with_id(&who.jellyfin_id))
        .map(|a| (a.id.clone(), a.primary_image_tag.clone()))
        .or_else(|| (!who.jellyfin_id.is_empty()).then(|| (who.jellyfin_id.clone(), None)));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(FACE), Sense::hover());
        let account = account
            .as_ref()
            .map(|(id, tag)| (id.as_str(), tag.as_deref()));
        w::avatar(ui.painter(), cx, rect, account, name);
        r.widget_info(|| {
            eframe::egui::WidgetInfo::labeled(
                eframe::egui::Role::Label,
                true,
                format!("{did} {name}"),
            )
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(did).font(regular(12.0)).color(theme::muted()));
            ui.label(RichText::new(name).font(semibold(14.0)));
        });
    });
}

/// A symbol and a word, as tall as a person so that lines stay even.
fn note(ui: &mut Ui, glyph: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(FACE);
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        symbol::paint(
            ui.painter(),
            rect.center(),
            glyph,
            regular(17.0),
            theme::muted(),
        );
        ui.label(RichText::new(text).font(semibold(13.5)));
    });
}
