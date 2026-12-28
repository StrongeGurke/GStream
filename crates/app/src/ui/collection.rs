//! Editing a collection: name, description, order and picture, and adding titles to it.

use std::collections::HashSet;

use eframe::egui::{Align, Key, Layout, ScrollArea, Sense, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;
use gstream_api::models::Item;
use gstream_api::{CollectionInfo, CollectionOrder, ItemQuery};

use super::motion;
use super::widgets::{self as w, Row, input, pill, round, spin};
use crate::cx::{Action, Cx};
use crate::i18n::{mark, tr, tr_with};
use crate::task::Load;
use crate::theme::{self, regular, semibold};

/// The server takes more, but no card shows it.
const NAME: usize = 120;

const ORDERS: [(CollectionOrder, &str); 3] = [
    (CollectionOrder::Release, mark("Release date")),
    (CollectionOrder::Name, mark("Name")),
    (CollectionOrder::Added, mark("As added")),
];

#[derive(Default)]
pub struct Editor {
    info: Load<CollectionInfo>,
    /// As it is on the server.
    saved: Option<CollectionInfo>,
    /// Whether a picture was set.
    picture: Load<Option<()>>,
    has_picture: Option<bool>,
}

impl Editor {
    /// Returns a job that saves the changes once the user wants that.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) -> Option<Load<String>> {
        if self.info.is_idle() {
            let (c, id) = (cx.client.clone(), item.id.clone());
            self.info = cx.rt.load(async move { c.collection(&id).await });
        }
        if self.info.poll() {
            self.saved = self.info.ready().cloned();
        }
        let width = ui.available_width();
        let Load::Ready(info) = &mut self.info else {
            if let Load::Failed(e) = &self.info {
                w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red());
                if pill(ui, icon::ARROW_CLOCKWISE, tr("Try again"), false).clicked() {
                    self.info = Load::Idle;
                }
            } else {
                w::spinner(ui);
            }
            return None;
        };
        input(
            ui,
            "collection-name",
            &mut info.name,
            tr("Name"),
            false,
            width,
        );
        if info.name.chars().count() > NAME {
            info.name = info.name.chars().take(NAME).collect();
        }
        let hint = tr("Description");
        let text = TextEdit::multiline(&mut info.overview)
            .hint_text(eframe::egui::RichText::new(hint).color(theme::faint()))
            .font(regular(14.0))
            .margin(vec2(16.0, 12.0))
            .desired_rows(4)
            .desired_width(width);
        ScrollArea::vertical()
            .id_salt("collection-text")
            .max_height(150.0)
            .show(ui, |ui| ui.add(text));
        ui.add_space(2.0);
        w::wrapped(ui, tr("Order"), semibold(13.0), theme::muted());
        let orders = ORDERS.map(|(o, name)| (o, tr(name)));
        motion::tabs(ui, "collection-order", &mut info.order, &orders);
        ui.add_space(2.0);
        self.poster(ui, cx, item);
        ui.add_space(4.0);
        let info = self.info.ready()?;
        let named = !info.name.trim().is_empty();
        if !named {
            w::wrapped(
                ui,
                tr("A collection needs a name."),
                regular(13.0),
                theme::red(),
            );
        }
        let changed = self.saved.as_ref() != Some(info);
        let save = ui.add_enabled_ui(named && changed, |ui| {
            pill(ui, icon::CHECK, tr("Save"), true).clicked()
        });
        if !save.inner {
            return None;
        }
        let (c, id, info) = (cx.client.clone(), item.id.clone(), info.clone());
        Some(cx.rt.load(async move {
            c.update_collection(&id, &info).await?;
            Ok(tr("Collection saved").into())
        }))
    }

    fn poster(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        match self.picture.take() {
            Some(Ok(Some(()))) => {
                cx.act(Action::Changed(None));
                cx.act(Action::Toast(tr("Picture changed").into()));
            }
            Some(Ok(None)) => {}
            Some(Err(e)) => {
                self.has_picture = None;
                cx.act(Action::Toast(crate::i18n::error(&e)));
            }
            None => {}
        }
        let has = self.has_picture.unwrap_or(item.poster().is_some());
        ui.horizontal(|ui| {
            if self.picture.is_pending() {
                let (r, _) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
                spin(ui.painter(), r.center(), 9.0, theme::text());
                return;
            }
            if pill(ui, icon::IMAGE, tr("Choose picture…"), false).clicked() {
                let (c, id) = (cx.client.clone(), item.id.clone());
                self.has_picture = Some(true);
                self.picture = cx.rt.load(async move {
                    let picked = tokio::task::spawn_blocking(|| {
                        crate::system::pick_picture().map(|p| super::profile::poster(&p))
                    });
                    let Some(jpeg) = picked.await.ok().flatten() else {
                        return Ok(None);
                    };
                    c.set_item_picture(&id, &jpeg?, "image/jpeg").await?;
                    Ok(Some(()))
                });
            }
            if has && pill(ui, icon::TRASH, tr("Remove picture"), false).clicked() {
                let (c, id) = (cx.client.clone(), item.id.clone());
                self.has_picture = Some(false);
                self.picture = cx
                    .rt
                    .load(async move { c.remove_item_picture(&id).await.map(Some) });
            }
        });
    }
}

/// Finds titles and puts them into the collection.
#[derive(Default)]
pub struct Adder {
    found: Load<Vec<Item>>,
    /// What `found` was searched for.
    term: String,
    typed: String,
    typed_at: f64,
    inside: Load<Vec<Item>>,
    members: HashSet<String>,
    adding: Option<(Item, Load<()>)>,
    error: Option<String>,
}

impl Adder {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, collection: &Item) {
        let now = ui.input(|i| i.time);
        if self.inside.is_idle() {
            let (c, id) = (cx.client.clone(), collection.id.clone());
            self.inside = cx.rt.load(async move { c.collection_items(&id).await });
        }
        if self.inside.poll()
            && let Some(l) = self.inside.ready()
        {
            self.members.extend(l.iter().map(|i| i.id.clone()));
        }
        if let Some((item, job)) = &mut self.adding
            && job.poll()
        {
            if let Load::Failed(e) = job {
                self.error = Some(crate::i18n::error(e));
            } else {
                self.members.insert(item.id.clone());
                cx.act(Action::Changed(None));
            }
            self.adding = None;
        }
        let hint = tr("Search movies and shows");
        let width = ui.available_width();
        let field = input(ui, "collection-search", &mut self.typed, hint, false, width);
        if self.typed_at == 0.0 {
            field.request_focus();
            self.typed_at = now - 1.0;
        } else if field.changed() {
            self.typed_at = now;
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        // One request per pause in typing, not per letter.
        let quiet = now - self.typed_at > 0.25 || enter;
        if self.typed.trim() != self.term || self.found.is_idle() {
            if quiet {
                self.term = self.typed.trim().to_owned();
                let (c, search) = (cx.client.clone(), self.term.clone());
                self.found = cx.rt.load(async move {
                    let q = ItemQuery {
                        search,
                        kinds: "Movie,Series",
                        limit: 40,
                        ..Default::default()
                    };
                    Ok(c.items(&q).await?.items)
                });
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(260));
            }
        }
        self.found.poll();
        if let Some(e) = &self.error {
            w::wrapped(ui, e, regular(13.0), theme::red());
        }
        let mut add = None;
        let height = 360.0;
        ScrollArea::vertical()
            .id_salt("collection-found")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink(false)
            .show(ui, |ui| match &self.found {
                Load::Ready(l) if l.is_empty() => {
                    let text = tr_with("Nothing matches “{term}”.", &[("term", &self.term)]);
                    w::wrapped(ui, &text, regular(14.0), theme::muted());
                }
                Load::Ready(l) => {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for item in l {
                        ui.push_id(&item.id, |ui| {
                            if self.line(ui, cx, item) {
                                add = Some(item.clone());
                            }
                        });
                    }
                }
                Load::Failed(e) => {
                    w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red())
                }
                _ => w::spinner(ui),
            });
        if let Some(item) = add
            && self.adding.is_none()
        {
            self.error = None;
            let (c, id, one) = (cx.client.clone(), collection.id.clone(), [item.id.clone()]);
            let job = cx
                .rt
                .load(async move { c.add_to_collection(&id, &one).await });
            self.adding = Some((item, job));
        }
    }

    /// Returns whether the title should be added.
    fn line(&self, ui: &mut Ui, cx: &mut Cx, item: &Item) -> bool {
        let inside = self.members.contains(&item.id);
        let busy = self.adding.as_ref().is_some_and(|(i, _)| i.id == item.id);
        let mut add = false;
        ui.horizontal(|ui| {
            let width = ui.available_width() - 46.0;
            ui.allocate_ui(vec2(width, 58.0), |ui| {
                ui.set_width(width);
                let r = Row {
                    item,
                    number: String::new(),
                    sub: w::labels(item).1,
                    art: true,
                    active: false,
                };
                add = r.show(ui, cx).clicked() && !inside;
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if busy {
                    let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                    spin(ui.painter(), r.center(), 8.0, theme::text());
                } else if inside {
                    round(ui, icon::CHECK, tr("In this collection"), 36.0, true);
                } else {
                    add |= round(ui, icon::PLUS, tr("Add"), 36.0, false).clicked();
                }
            });
        });
        add
    }
}
