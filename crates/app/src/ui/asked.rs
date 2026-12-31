//! Who asked for a film or series and who approved it, on its page. Only what Seerr records is
//! shown, to everybody who connected it; Gelato names nobody, and the page says that.

use eframe::egui::{Frame, Margin, RichText, Sense, Ui, Vec2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::discover::{Approval, Asking, Progress, Requester};
use gstream_api::models::{Item, Kind};

use super::widgets as w;
use super::{motion, symbol};
use crate::cx::Cx;
use crate::i18n::{tr, tr_with};
use crate::task::Load;
use crate::theme::{self, regular, semibold};

/// How many requests of one title are listed.
const MOST: usize = 3;
const FACE: f32 = 36.0;

#[derive(Default)]
pub struct Who {
    list: Load<Vec<Asking>>,
    /// What this session had asked for the title when the list was loaded: asking from the page
    /// loads it again.
    stage: Option<Option<crate::asking::Stage>>,
}

impl Who {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        if !matches!(item.kind, Kind::Movie | Kind::Series) {
            return;
        }
        let session = self.load(cx, item);
        self.list.poll();
        let streamed = gstream_api::is_streamed(item);
        let list = session.then(|| self.list.ready()).flatten();
        let shown = list.map(Vec::as_slice).unwrap_or_default();
        if shown.is_empty() && !streamed {
            return;
        }
        // Without an answer nothing is said about who it was.
        if session && list.is_none() {
            return;
        }
        let shown = shown.to_vec();
        let key = (item.id.clone(), shown.len());
        motion::fresh(ui, "asked", key, vec2(0.0, 8.0), |ui| {
            super::detail::margin(ui, |ui| {
                for a in shown.iter().take(MOST) {
                    card(ui, |ui| request(ui, cx, a, streamed));
                }
                if shown.len() > MOST {
                    let more = tr_with("and {n} more", &[("n", &(shown.len() - MOST))]);
                    ui.label(RichText::new(more).color(theme::muted()));
                }
                if shown.is_empty() {
                    card(ui, |ui| {
                        note(ui, icon::LIGHTNING, tr("Added through Gelato"));
                        if session {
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
            });
        });
    }

    /// Starts loading once there is a session of Seerr and a number to ask about. Returns whether
    /// there is a session.
    fn load(&mut self, cx: &Cx, item: &Item) -> bool {
        // Nothing to ask about without an entry that carries the number of the film database.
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
        let Some(tmdb) = gstream_api::taste::provider(item, "Tmdb").and_then(|id| id.parse().ok())
        else {
            return false;
        };
        let stage = crate::discover::title_of(item).and_then(|t| cx.asked.about(&t).cloned());
        if self.stage.as_ref() != Some(&stage) {
            self.stage = Some(stage.clone());
            let series = item.kind == Kind::Series;
            self.list = cx
                .rt
                .fetch(async move { seerr.asked_by(tmdb, series).await });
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

fn request(ui: &mut Ui, cx: &mut Cx, a: &Asking, streamed: bool) {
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
        Progress::Waiting | Progress::Declined => None,
        Progress::Approved => Some((icon::DOWNLOAD_SIMPLE, tr("Approved"))),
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
