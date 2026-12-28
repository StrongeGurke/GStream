use crate::i18n::{tr, tr_with};
use eframe::egui::{
    Color32, CursorIcon, Direction, Rect, ScrollArea, Sense, Shape, Ui, UiBuilder, pos2, vec2,
};
use egui_phosphor::regular as icon;
use gstream_api::Error;
use gstream_api::models::{Item, Kind, Recommendation, SyncGroup};

use super::motion;
use super::widgets::{Art, carousel, failed, layout, pill, runtime, shadowed, spinner};
use crate::cx::{Action, Cx, Dialog, Route};
use crate::task::Load;
use crate::theme::{self, MARGIN, alpha, display, regular, semibold};

const ROTATE: f64 = 10.0;

#[derive(Default)]
pub struct Home {
    spotlight: Load<Vec<Item>>,
    resume: Load<Vec<Item>>,
    next_up: Load<Vec<Item>>,
    reading: Load<Vec<Item>>,
    /// SyncPlay groups that could be joined.
    groups: Load<Vec<SyncGroup>>,
    latest: Vec<(Item, Load<Vec<Item>>)>,
    recommended: Load<Vec<Recommendation>>,
    // Shown until the refreshed lists arrive, so rows don't flicker.
    shown: (Vec<Item>, Vec<Item>, Vec<Item>),
    epoch: Option<u64>,
    hero: usize,
    hero_since: f64,
    previous: usize,
}

impl Home {
    fn refresh(&mut self, cx: &Cx) {
        let c = cx.client.clone();
        self.resume = cx.rt.fetch(async move { c.resume(24).await });
        if cx.me.policy.sync_play_access != "None" {
            let c = cx.client.clone();
            self.groups = cx.rt.fetch(async move { c.sync_groups().await });
        }
        let c = cx.client.clone();
        self.next_up = cx.rt.fetch(async move { c.next_up(None, 24).await });
        if cx.views.iter().any(|v| v.collection_type == "books") {
            let c = cx.client.clone();
            self.reading = cx.rt.fetch(async move { c.resume_reading(24).await });
        }
    }

    fn load(&mut self, cx: &Cx) {
        let c = cx.client.clone();
        self.spotlight = cx.rt.fetch(async move { c.spotlight().await });
        if cx.views.iter().any(|v| v.collection_type == "movies") {
            let c = cx.client.clone();
            self.recommended = cx
                .rt
                .fetch(async move { c.recommendations().await.map(worthwhile) });
        }
        self.latest = cx
            .views
            .iter()
            .filter(|v| {
                !matches!(
                    v.collection_type.as_str(),
                    "livetv" | "playlists" | "boxsets" | "folders"
                )
            })
            .map(|v| {
                let (c, id) = (cx.client.clone(), v.id.clone());
                (
                    v.clone(),
                    cx.rt.fetch(async move { c.latest(&id, 20).await }),
                )
            })
            .collect();
        self.refresh(cx);
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.epoch.is_none() {
            self.load(cx);
        } else if self.epoch != Some(cx.epoch) {
            self.refresh(cx);
        }
        self.epoch = Some(cx.epoch);
        self.spotlight.poll();
        if let Some(Ok(v)) = self.resume.take() {
            self.shown.0 = v;
        }
        if let Some(Ok(v)) = self.next_up.take() {
            self.shown.1 = v;
        }
        if let Some(Ok(v)) = self.reading.take() {
            self.shown.2 = v;
        }
        self.recommended.poll();
        self.groups.poll();
        for (_, l) in &mut self.latest {
            l.poll();
        }
        let error = match &self.spotlight {
            Load::Failed(e @ (Error::Unreachable | Error::Timeout)) => Some(e.clone()),
            _ => None,
        };
        if let Some(e) = error {
            if failed(ui, &e) {
                self.epoch = None;
            }
            return;
        }
        // What arrives after waiting floats in like a new page.
        let waiting = self.spotlight.is_pending();
        motion::fresh(ui, "home", waiting, vec2(0.0, 16.0), |ui| {
            if waiting {
                spinner(ui);
                return;
            }
            ScrollArea::vertical()
                .id_salt("home")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let rows = cx.cfg.home.clone();
                    let hero =
                        rows.spotlight && self.spotlight.ready().is_some_and(|s| !s.is_empty());
                    if hero {
                        self.hero(ui, cx);
                    } else {
                        ui.add_space(theme::TOP);
                    }
                    self.together(ui, cx);
                    carousel(ui, cx, tr("Continue watching"), &self.shown.0, Art::Wide);
                    if rows.reading {
                        let title = tr("Continue reading and listening");
                        carousel(ui, cx, title, &self.shown.2, Art::Poster);
                    }
                    if rows.next_up {
                        carousel(ui, cx, tr("Next up"), &self.shown.1, Art::Wide);
                    }
                    if rows.libraries && !cx.views.is_empty() {
                        carousel(ui, cx, tr("Libraries"), cx.views, Art::Wide);
                    }
                    for (view, items) in self.latest.iter().filter(|_| rows.latest) {
                        if let Some(items) = items.ready() {
                            let art = items.first().map_or(Art::Poster, |i| {
                                if i.kind == Kind::Episode {
                                    Art::Poster
                                } else {
                                    Art::of(i.kind)
                                }
                            });
                            carousel(
                                ui,
                                cx,
                                &tr_with("Latest in {name}", &[("name", &view.name)]),
                                items,
                                art,
                            );
                        }
                    }
                    let recommended = self.recommended.ready().filter(|_| rows.recommendations);
                    for r in recommended.into_iter().flatten() {
                        if let Some(title) = reason(r) {
                            carousel(ui, cx, &title, &r.items, Art::Poster);
                        }
                    }
                    super::widgets::page_end(ui);
                });
        });
    }

    /// Says that others are watching together, where nobody has to look for it.
    fn together(&self, ui: &mut Ui, cx: &mut Cx) {
        let Some(groups) = self.groups.ready().filter(|g| !g.is_empty()) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.add_space(MARGIN);
            for g in groups.iter().take(3) {
                let text = tr_with("Watch together: {name}", &[("name", &g.group_name)]);
                if pill(ui, icon::USERS_THREE, &text, false).clicked() {
                    cx.act(Action::Dialog(Dialog::SyncPlay));
                }
            }
        });
    }

    fn hero(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(items) = self.spotlight.ready() else {
            return;
        };
        let now = ui.input(|i| i.time);
        let view = ui.clip_rect();
        let height = (view.height() * 0.76).clamp(380.0, 860.0);
        let (rect, area) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if self.hero_since == 0.0 {
            self.hero_since = now;
        }
        let visible = ui.is_rect_visible(rect);
        let focused = ui.input(|i| i.focused);
        if visible && focused && items.len() > 1 && !cx.cfg.reduce_motion && cx.playing.is_none() {
            // Don't switch while the user reads or aims at a button.
            if area.contains_pointer() {
                self.hero_since = self.hero_since.max(now - ROTATE + 3.0);
            }
            if now - self.hero_since > ROTATE {
                self.previous = self.hero;
                self.hero = (self.hero + 1) % items.len();
                self.hero_since = now;
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (ROTATE - (now - self.hero_since)).max(0.05),
                ));
        }
        if !visible {
            return;
        }
        let item = &items[self.hero.min(items.len() - 1)];
        let t = ((now - self.hero_since) / 0.8).clamp(0.0, 1.0) as f32;
        let p = ui.painter_at(rect);
        // A slight parallax while scrolling.
        let shift = (view.top() - rect.top()).max(0.0) * 0.25;
        let image = rect.translate(vec2(0.0, shift));
        if t < 1.0 && self.previous != self.hero {
            if let Some(old) = items.get(self.previous) {
                cx.images
                    .paint(&p, cx.client, image, old.backdrop().as_ref(), 0.0);
            }
            ui.ctx().request_repaint();
        }
        let mut fading = p.clone();
        fading.set_opacity(p.opacity() * theme::ease_out(t));
        cx.images
            .paint(&fading, cx.client, image, item.backdrop().as_ref(), 0.0);
        scrim(&p, rect);

        let left = rect.left() + MARGIN;
        let width = (rect.width() * 0.46).clamp(320.0, 640.0);
        let mut y = rect.bottom() - 40.0;
        // Bottom-up: buttons, overview, facts, title.
        let mut buttons = ui.new_child(
            UiBuilder::new()
                .id_salt("hero")
                .max_rect(Rect::from_min_size(pos2(left, y - 44.0), vec2(width, 44.0))),
        );
        buttons.horizontal(|ui| {
            if pill(ui, icon::PLAY, tr("Play"), true).clicked() {
                cx.act(Action::Play {
                    item: item.clone(),
                    from_start: false,
                    shuffle: false,
                });
            }
            if pill(ui, icon::INFO, tr("Details"), false).clicked() {
                cx.go(Route::Detail(item.clone()));
            }
        });
        y -= 62.0;
        let overview = layout(
            &p,
            &item.overview,
            regular(15.0),
            alpha(theme::text(), 0.86),
            width,
            3,
        );
        y -= overview.size().y;
        shadowed(&p, pos2(left, y), overview, alpha(theme::text(), 0.86));
        let facts = layout(&p, &facts(item), semibold(13.5), theme::muted(), width, 1);
        y -= facts.size().y + 10.0;
        shadowed(&p, pos2(left, y), facts, Color32::from_gray(205));
        y -= 14.0;
        let logo_h = (height * 0.2).min(130.0);
        let logo = Rect::from_min_size(pos2(left, y - logo_h), vec2(width * 0.8, logo_h));
        if !item
            .logo()
            .is_some_and(|l| cx.images.paint_fit(&p, cx.client, logo, &l))
        {
            let g = layout(&p, &item.name, display(46.0), theme::text(), width, 2);
            shadowed(&p, pos2(left, y - g.size().y), g, theme::text());
        }
        // Page dots.
        if items.len() > 1 {
            let mut x = rect.right() - MARGIN - items.len() as f32 * 18.0;
            for (i, item) in items.iter().enumerate() {
                let on = ui
                    .ctx()
                    .animate_bool(ui.scope_id().with(("dot", i)), i == self.hero);
                let dot = Rect::from_center_size(
                    pos2(x, rect.bottom() - 60.0),
                    vec2(8.0 + 14.0 * on, 8.0),
                );
                p.rect_filled(dot, 4.0, Color32::from_white_alpha(80 + (175.0 * on) as u8));
                let r = ui
                    .interact(
                        dot.expand(5.0),
                        ui.scope_id().with(("dot-hit", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                super::widgets::focus_ring(&p, &r, dot, 4.0);
                let label = tr_with("Show {name}", &[("name", &item.name)]);
                r.widget_info(|| {
                    eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, &label)
                });
                if r.clicked() {
                    (self.previous, self.hero, self.hero_since) = (self.hero, i, now);
                }
                x += 18.0 + 14.0 * on;
            }
        }
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
    }
}

/// Darkens artwork towards the page so text stays readable and the image melts into black.
pub fn scrim(p: &eframe::egui::Painter, rect: Rect) {
    let bottom = Rect::from_min_max(
        pos2(rect.left(), rect.top() + rect.height() * 0.42),
        rect.right_bottom() + vec2(0.0, 1.0),
    );
    p.add(Shape::gradient_rect(
        bottom,
        Direction::TopDown,
        [Color32::TRANSPARENT, theme::bg()],
    ));
    let left = Rect::from_min_max(
        rect.min,
        pos2(rect.left() + rect.width() * 0.62, rect.bottom()),
    );
    p.add(Shape::gradient_rect(
        left,
        Direction::LeftToRight,
        [Color32::from_black_alpha(200), Color32::TRANSPARENT],
    ));
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), 130.0));
    p.add(Shape::gradient_rect(
        top,
        Direction::TopDown,
        [Color32::from_black_alpha(150), Color32::TRANSPARENT],
    ));
}

/// "2019 · 2h 1m · PG-13 · ★ 7.9 · Drama, Thriller"
pub fn facts(i: &Item) -> String {
    let mut out: Vec<String> = Vec::new();
    if i.kind == Kind::Episode {
        out.push(i.episode_code());
    }
    let (_, years) = super::widgets::labels(i);
    if i.kind == Kind::Series && !years.is_empty() {
        out.push(years);
    } else if let Some(y) = i.production_year {
        out.push(y.to_string());
    }
    if i.run_time_ticks > 0 && !matches!(i.kind, Kind::Series | Kind::Book) {
        out.push(runtime(i.runtime()));
    }
    if !i.official_rating.is_empty() {
        out.push(i.official_rating.clone());
    }
    if let Some(r) = i.community_rating {
        out.push(format!("★ {r:.1}"));
    }
    if let Some(r) = i.critic_rating {
        out.push(tr_with("Critics {r}%", &[("r", &format_args!("{:.0}", r))]));
    }
    if !i.genres.is_empty() {
        out.push(
            i.genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    out.retain(|s| !s.is_empty());
    out.join("  ·  ")
}

/// Heading of a recommendation row; the server decides which kinds there are.
fn reason(r: &Recommendation) -> Option<String> {
    let base = &r.baseline_item_name;
    if base.is_empty() {
        return None;
    }
    Some(match r.recommendation_type.as_str() {
        "SimilarToRecentlyPlayed" => tr_with("Because you watched {base}", &[("base", &base)]),
        "SimilarToLikedItem" => tr_with("Because you like {base}", &[("base", &base)]),
        "HasDirectorFromRecentlyPlayed" | "HasLikedDirector" => {
            tr_with("Directed by {base}", &[("base", &base)])
        }
        "HasActorFromRecentlyPlayed" | "HasLikedActor" => {
            tr_with("With {base}", &[("base", &base)])
        }
        _ => return None,
    })
}

/// Every title once, and only rows with enough to choose from.
fn worthwhile(mut rows: Vec<Recommendation>) -> Vec<Recommendation> {
    let mut seen = std::collections::HashSet::new();
    rows.retain_mut(|r| {
        r.items.retain(|i| !seen.contains(&i.id));
        let keep = r.items.len() >= 3 && reason(r).is_some();
        if keep {
            seen.extend(r.items.iter().map(|i| i.id.clone()));
        }
        keep
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommendations_do_not_repeat() {
        let row = |ids: &[&str]| Recommendation {
            items: ids
                .iter()
                .map(|id| Item {
                    id: (*id).into(),
                    ..Item::default()
                })
                .collect(),
            recommendation_type: "SimilarToRecentlyPlayed".into(),
            baseline_item_name: "X".into(),
        };
        let rows = worthwhile(vec![
            row(&["a"]),
            row(&["a", "b", "c"]),
            row(&["a", "b", "d"]),
            row(&["c", "d", "e", "f"]),
        ]);
        let ids: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.items.iter().map(|i| i.id.as_str()).collect())
            .collect();
        assert_eq!(ids, [vec!["a", "b", "c"], vec!["d", "e", "f"]]);
    }
}
