use std::time::Duration;

use eframe::egui::{self, Color32, Key, RichText, ScrollArea, Ui};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, RemoteSubtitle, Session, SyncGroup};
use gstream_api::{Error, ItemQuery};

use super::privacy;
use super::widgets::{self as w, chip, entry, input, labels, pill, round};
use crate::cx::{Action, Cx, Dialog};
use crate::playback::Playback;
use crate::sync::Sync;
use crate::task::Load;
use crate::theme::{self, MUTED, RED, TEXT, display, regular, semibold};

pub struct DialogState {
    kind: Dialog,
    text: String,
    lists: Load<Vec<Item>>,
    sessions: Load<Vec<Session>>,
    groups: Load<Vec<SyncGroup>>,
    subtitles: Load<Vec<RemoteSubtitle>>,
    /// Runs the chosen action; its message becomes a toast.
    action: Load<String>,
    close_when_done: bool,
    error: Option<String>,
    fresh: bool,
    /// The checkbox before deleting something.
    sure: bool,
}

pub enum Step {
    Open,
    Close,
    /// Show the message; close if asked to.
    Done {
        message: String,
        close: bool,
    },
}

impl DialogState {
    pub fn new(kind: Dialog) -> Self {
        Self {
            kind,
            text: String::new(),
            lists: Load::Idle,
            sessions: Load::Idle,
            groups: Load::Idle,
            subtitles: Load::Idle,
            action: Load::Idle,
            close_when_done: true,
            error: None,
            fresh: true,
            sure: false,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        cx: &mut Cx,
        pb: &mut Playback,
        sync: &Sync,
    ) -> Step {
        let frame = egui::Frame::NONE
            .fill(theme::SURFACE)
            .corner_radius(28.0)
            .stroke(egui::Stroke::new(1.0, theme::LINE))
            .inner_margin(egui::Margin::same(26));
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("dialog"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ctx, |ui| {
                let wide = matches!(
                    self.kind,
                    Dialog::Overview(..) | Dialog::Shortcuts | Dialog::Report(_)
                );
                ui.set_width(
                    if wide { 600.0_f32 } else { 430.0 }.min(ctx.content_rect().width() - 90.0),
                );
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.title()).font(display(21.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = round(ui, icon::X, "Close (Esc)", 34.0, false).clicked();
                    });
                });
                ui.add_space(6.0);
                self.content(ui, cx, pb, sync)
            });
        if matches!(modal.inner, Step::Open) && (close || modal.should_close()) {
            return Step::Close;
        }
        modal.inner
    }

    /// Everything below the title.
    pub fn content(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync) -> Step {
        self.body(ui, cx, pb, sync);
        if let Some(e) = &self.error {
            w::wrapped(ui, e, regular(13.0), RED);
        }
        self.fresh = false;
        match self.action.take() {
            Some(Ok(message)) => {
                return Step::Done {
                    message,
                    close: self.close_when_done,
                };
            }
            Some(Err(e)) => self.error = Some(e.to_string()),
            None => {}
        }
        Step::Open
    }

    pub fn title(&self) -> &str {
        match &self.kind {
            Dialog::AddToPlaylist(_) => "Add to playlist",
            Dialog::AddToCollection(_) => "Add to collection",
            Dialog::Devices(Some(_)) => "Play on…",
            Dialog::Devices(None) => "Devices",
            Dialog::SyncPlay => "Watch together",
            Dialog::QuickConnect => "Quick Connect",
            Dialog::Subtitles(_) => "Find subtitles",
            Dialog::Overview(title, _) => title,
            Dialog::Shortcuts => "Keyboard shortcuts",
            Dialog::Erase(kind) => privacy::title(*kind),
            Dialog::Report(_) => "Diagnostic report",
        }
    }

    fn body(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync) {
        match self.kind.clone() {
            Dialog::AddToPlaylist(items) => {
                let ids: Vec<String> = items.into_iter().map(|i| i.id).collect();
                self.add_to(ui, cx, "Playlist", ids);
            }
            Dialog::AddToCollection(item) => self.add_to(ui, cx, "BoxSet", vec![item.id]),
            Dialog::Devices(item) => self.devices(ui, cx, item.as_ref()),
            Dialog::SyncPlay => self.sync_play(ui, cx, pb, sync),
            Dialog::QuickConnect => {
                w::wrapped(
                    ui,
                    "Enter the code shown on the device you want to sign in.",
                    regular(14.0),
                    MUTED,
                );
                let e = input(
                    ui,
                    "qc-code",
                    &mut self.text,
                    "6-digit code",
                    false,
                    ui.available_width(),
                );
                if self.fresh {
                    e.request_focus();
                }
                let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (pill(ui, icon::CHECK, "Approve", true).clicked() || enter)
                    && !self.text.trim().is_empty()
                {
                    let (c, code) = (cx.client.clone(), self.text.trim().to_owned());
                    self.error = None;
                    self.action = cx.rt.load(async move {
                        match c.quick_connect_authorize(&code).await {
                            Ok(()) => Ok("Device signed in".into()),
                            Err(Error::NotFound) => Err(Error::Playback(
                                "This code is unknown or has expired.".into(),
                            )),
                            Err(e) => Err(e),
                        }
                    });
                }
            }
            Dialog::Subtitles(item) => self.find_subtitles(ui, cx, &item),
            Dialog::Overview(_, text) => {
                ScrollArea::vertical()
                    .max_height(420.0)
                    .min_scrolled_height(420.0)
                    .show(ui, |ui| w::wrapped(ui, &text, regular(15.0), TEXT));
            }
            Dialog::Shortcuts => shortcuts(ui),
            Dialog::Report(text) => privacy::report(ui, cx, &text),
            Dialog::Erase(kind) => {
                if privacy::confirm(ui, cx, kind, &mut self.sure) {
                    cx.act(Action::Erase(kind));
                }
            }
        }
    }

    fn add_to(&mut self, ui: &mut Ui, cx: &mut Cx, kinds: &'static str, ids: Vec<String>) {
        let playlist = kinds == "Playlist";
        if self.lists.is_idle() {
            let c = cx.client.clone();
            self.lists = cx.rt.load(async move {
                Ok(c.items(&ItemQuery {
                    kinds,
                    limit: 300,
                    ..Default::default()
                })
                .await?
                .items)
            });
        }
        self.lists.poll();
        let width = ui.available_width();
        let mut target: Option<Item> = None;
        match &self.lists {
            Load::Ready(l) => {
                ScrollArea::vertical()
                    .max_height(280.0)
                    .min_scrolled_height(280.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for p in l {
                            if entry(
                                ui,
                                if playlist {
                                    icon::PLAYLIST
                                } else {
                                    icon::STACK
                                },
                                &p.name,
                            ) {
                                target = Some(p.clone());
                            }
                        }
                    });
            }
            Load::Failed(e) => w::wrapped(ui, &e.to_string(), regular(13.0), RED),
            _ => {
                ui.spinner();
            }
        }
        ui.add_space(6.0);
        input(
            ui,
            "new-list",
            &mut self.text,
            if playlist {
                "New playlist"
            } else {
                "New collection"
            },
            false,
            width,
        );
        let create = pill(ui, icon::PLUS, "Create", true).clicked() && !self.text.trim().is_empty();
        if target.is_none() && !create {
            return;
        }
        let (c, name) = (cx.client.clone(), self.text.trim().to_owned());
        self.action = cx.rt.load(async move {
            let shown = match (&target, playlist) {
                (Some(t), true) => c
                    .add_to_playlist(&t.id, &ids)
                    .await
                    .map(|()| t.name.clone()),
                (Some(t), false) => c
                    .add_to_collection(&t.id, &ids)
                    .await
                    .map(|()| t.name.clone()),
                (None, true) => c.create_playlist(&name, &ids).await.map(|()| name),
                (None, false) => c.create_collection(&name, &ids).await.map(|()| name),
            }?;
            Ok(format!("Added to {shown}"))
        });
    }

    fn devices(&mut self, ui: &mut Ui, cx: &mut Cx, item: Option<&Item>) {
        if self.sessions.is_idle() {
            let c = cx.client.clone();
            self.sessions = cx.rt.load(async move { c.remote_targets().await });
        }
        self.sessions.poll();
        let mut again = false;
        let mut command = None;
        match &self.sessions {
            Load::Ready(list) if list.is_empty() => {
                w::wrapped(
                    ui,
                    "No other devices right now. Open Jellyfin on your TV, phone or browser and try again.",
                    regular(14.0),
                    MUTED,
                );
                again = pill(ui, icon::ARROW_CLOCKWISE, "Look again", false).clicked();
            }
            Load::Ready(list) => {
                let height = (ui.ctx().content_rect().height() - 260.0).clamp(120.0, 420.0);
                ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        for s in list {
                            ui.push_id(&s.id, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(icon::MONITOR).size(24.0).color(MUTED));
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(
                                            RichText::new(&s.device_name).font(semibold(14.5)),
                                        );
                                        let now = s
                                            .now_playing_item
                                            .as_ref()
                                            .map(|i| labels(i).0)
                                            .unwrap_or_else(|| s.client.clone());
                                        ui.label(RichText::new(now).size(12.5).color(MUTED));
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if let Some(i) = item {
                                                if pill(ui, icon::PLAY, "Play", true).clicked() {
                                                    command =
                                                        Some((s.id.clone(), "", Some(i.clone())));
                                                }
                                            } else if s.now_playing_item.is_some() {
                                                for (g, tip, cmd) in [
                                                    (icon::STOP, "Stop", "Stop"),
                                                    (icon::SKIP_FORWARD, "Next", "NextTrack"),
                                                    (
                                                        icon::PLAY_PAUSE,
                                                        "Play or pause",
                                                        "PlayPause",
                                                    ),
                                                    (icon::SKIP_BACK, "Previous", "PreviousTrack"),
                                                ] {
                                                    if round(ui, g, tip, 36.0, true).clicked() {
                                                        command = Some((s.id.clone(), cmd, None));
                                                    }
                                                }
                                            }
                                        },
                                    );
                                });
                            });
                        }
                    });
                again = pill(ui, icon::ARROW_CLOCKWISE, "Refresh", false).clicked();
            }
            Load::Failed(e) => w::wrapped(ui, &e.to_string(), regular(13.0), RED),
            _ => {
                ui.spinner();
            }
        }
        if again {
            self.sessions = Load::Idle;
        }
        if let Some((session, cmd, item)) = command {
            let c = cx.client.clone();
            self.close_when_done = item.is_some();
            self.action = cx.rt.load(async move {
                if let Some(item) = item {
                    let q = crate::resolve::queue(c.clone(), item, false).await?;
                    let ids: Vec<String> = q
                        .items
                        .iter()
                        .skip(q.index)
                        .take(100)
                        .map(|i| i.id.clone())
                        .collect();
                    c.remote_play(&session, &ids, 0, q.start).await?;
                    Ok("Playing on the other device".into())
                } else {
                    c.remote_command(&session, cmd).await?;
                    // Give the device a moment, so that a refresh shows the new state.
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    Ok(String::new())
                }
            });
        }
    }

    fn sync_play(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync) {
        self.close_when_done = false;
        let c = cx.client.clone();
        if let Some(g) = &sync.group {
            ui.label(RichText::new(&g.group_name).font(semibold(17.0)));
            let state = if sync.state.is_empty() {
                &g.state
            } else {
                &sync.state
            };
            ui.label(
                RichText::new(format!("{state}  ·  {}", g.participants.join(", "))).color(MUTED),
            );
            w::wrapped(
                ui,
                "Anything you play now plays for everyone. Pausing and seeking stay in sync.",
                regular(13.5),
                MUTED,
            );
            ui.horizontal(|ui| {
                if pb.is_video()
                    && pb.playlist_item.is_none()
                    && pill(ui, icon::PLAY, "Share what I'm watching", true).clicked()
                {
                    let ids: Vec<String> = pb.queue.iter().map(|i| i.id.clone()).collect();
                    let (index, at, c) = (pb.index, pb.state.position, c.clone());
                    self.action = cx.rt.load(async move {
                        c.sync_queue(&ids, index, at).await.map(|()| String::new())
                    });
                }
                if pill(ui, icon::SIGN_OUT, "Leave group", false).clicked() {
                    self.groups = Load::Idle;
                    self.action = cx
                        .rt
                        .load(async move { c.sync_command("Leave").await.map(|()| String::new()) });
                }
            });
            return;
        }
        if cx.me.policy.sync_play_access == "None" {
            w::wrapped(
                ui,
                "Your account isn't allowed to use SyncPlay on this server.",
                regular(14.0),
                MUTED,
            );
            return;
        }
        if self.groups.is_idle() {
            let c = c.clone();
            self.groups = cx.rt.load(async move { c.sync_groups().await });
        }
        self.groups.poll();
        let mut join = None;
        match &self.groups {
            Load::Ready(g) if g.is_empty() => w::wrapped(
                ui,
                "No groups yet. Create one and invite your friends.",
                regular(14.0),
                MUTED,
            ),
            Load::Ready(list) => {
                for g in list {
                    if entry(
                        ui,
                        icon::USERS_THREE,
                        &format!("{}  ·  {}", g.group_name, g.participants.join(", ")),
                    ) {
                        join = Some(g.group_id.clone());
                    }
                }
            }
            Load::Failed(e) => w::wrapped(ui, &e.to_string(), regular(13.0), RED),
            _ => {
                ui.spinner();
            }
        }
        if let Some(id) = join {
            let c = c.clone();
            self.action = cx
                .rt
                .load(async move { c.sync_join(&id).await.map(|()| String::new()) });
        }
        if cx.me.policy.sync_play_access != "JoinGroups" {
            ui.horizontal(|ui| {
                if pill(ui, icon::PLUS, "New group", true).clicked() {
                    let name = format!("{}'s group", cx.me.name);
                    self.action = cx
                        .rt
                        .load(async move { c.sync_create(&name).await.map(|()| String::new()) });
                }
                if pill(ui, icon::ARROW_CLOCKWISE, "Refresh", false).clicked() {
                    self.groups = Load::Idle;
                }
            });
        }
    }

    fn find_subtitles(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        if self.text.is_empty() {
            self.text = "eng".into();
        }
        let before = self.text.clone();
        ui.horizontal_wrapped(|ui| {
            for (name, code) in [
                ("English", "eng"),
                ("German", "ger"),
                ("French", "fre"),
                ("Spanish", "spa"),
                ("Italian", "ita"),
                ("Portuguese", "por"),
                ("Dutch", "dut"),
                ("Polish", "pol"),
                ("Turkish", "tur"),
                ("Japanese", "jpn"),
            ] {
                if chip(ui, name, self.text == code).clicked() {
                    self.text = code.into();
                }
            }
        });
        if self.subtitles.is_idle() || self.text != before {
            let (c, id, lang) = (cx.client.clone(), item.id.clone(), self.text.clone());
            self.subtitles = cx
                .rt
                .load(async move { c.search_subtitles(&id, &lang).await });
        }
        self.subtitles.poll();
        let mut pick = None;
        match &self.subtitles {
            Load::Ready(l) if l.is_empty() => {
                w::wrapped(
                    ui,
                    "Nothing found. The server needs a subtitle provider plugin for this.",
                    regular(14.0),
                    MUTED,
                );
            }
            Load::Ready(l) => {
                ScrollArea::vertical()
                    .max_height(320.0)
                    .min_scrolled_height(320.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        for s in l {
                            let glyph = if s.is_hash_match {
                                icon::SEAL_CHECK
                            } else {
                                icon::SUBTITLES
                            };
                            if entry(ui, glyph, &format!("{} · {}", s.name, s.provider_name)) {
                                pick = Some(s.id.clone());
                            }
                        }
                    });
            }
            Load::Failed(e) => w::wrapped(ui, &e.to_string(), regular(13.0), RED),
            _ => {
                ui.spinner();
            }
        }
        if let Some(sub) = pick {
            let (c, id) = (cx.client.clone(), item.id.clone());
            self.action = cx.rt.load(async move {
                c.download_subtitle(&id, &sub)
                    .await
                    .map(|()| "Subtitle added. Reopen the video to select it.".into())
            });
        }
    }
}

fn shortcuts(ui: &mut Ui) {
    let left = [
        ("Ctrl F  or  /", "Search"),
        ("Alt ←  or  Backspace", "Back"),
        ("Ctrl H", "Home"),
        ("Ctrl ,", "Settings"),
        ("Tab, arrows, Enter", "Move and open"),
        ("F11", "Full screen"),
        ("Media keys", "Always work"),
    ];
    let right = [
        ("Space  K", "Play or pause"),
        ("← →  J L", "Skip back or forward"),
        ("↑ ↓  or  wheel", "Volume"),
        ("M", "Mute"),
        ("F", "Full screen"),
        ("P", "Picture in picture"),
        ("N  B", "Next, previous"),
        ("C  A", "Subtitles, audio track"),
        ("G  H", "Subtitle delay"),
        ("[  ]", "Speed"),
        ("S", "Skip intro or credits"),
        ("0 – 9", "Jump to 0 – 90%"),
        ("I", "Playback info"),
    ];
    ui.columns(2, |c| {
        for (ui, (title, keys)) in c
            .iter_mut()
            .zip([("Everywhere", &left[..]), ("Player", &right[..])])
        {
            ui.label(RichText::new(title).font(semibold(14.0)));
            for (k, what) in keys {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*k).font(semibold(12.5)));
                    ui.label(RichText::new(*what).size(12.5).color(MUTED));
                });
            }
        }
    });
}
