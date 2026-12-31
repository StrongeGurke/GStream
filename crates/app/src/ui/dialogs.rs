use std::time::{Duration, Instant};

use eframe::egui::{self, Key, RichText, ScrollArea, Ui};
use egui_phosphor::regular as icon;
use gstream_api::models::{Item, Kind, RemoteSubtitle, Session};
use gstream_api::{Error, ItemQuery};

use super::collection;
use super::equalizer;
use super::motion::Sheet;
use super::privacy;
use super::symbol;
use super::widgets::{self as w, chip, entry, input, labels, pill, round};
use crate::cx::{Action, Cx, Dialog};
use crate::i18n::{tr, tr_with};
use crate::playback::Playback;
use crate::sync::{self, GroupCard, Sync};
use crate::task::Load;
use crate::theme::{self, display, regular, semibold};

pub struct DialogState {
    kind: Dialog,
    sheet: Sheet,
    text: String,
    lists: Load<Vec<Item>>,
    sessions: Load<Vec<Session>>,
    groups: Load<Vec<GroupCard>>,
    /// The next look at the list, while the old one stays on screen.
    groups_next: Load<Vec<GroupCard>>,
    groups_at: Option<Instant>,
    /// Close once what the group plays opens.
    joining: bool,
    subtitles: Load<Vec<RemoteSubtitle>>,
    /// Runs the chosen action; its message becomes a toast.
    action: Load<String>,
    close_when_done: bool,
    error: Option<String>,
    fresh: bool,
    /// The checkbox before deleting something.
    sure: bool,
    public: Load<bool>,
    /// Deleted, so its page has to go.
    left: Option<String>,
    /// Current password, new one, and again.
    secret: [String; 3],
    equalizer: equalizer::Panel,
    problem: super::report::Form,
    /// New name of the group while it is typed.
    new_name: Option<String>,
    collection: collection::Editor,
    adder: collection::Adder,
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
            sheet: Sheet::default(),
            text: String::new(),
            lists: Load::Idle,
            sessions: Load::Idle,
            groups: Load::Idle,
            groups_next: Load::Idle,
            groups_at: None,
            joining: false,
            subtitles: Load::Idle,
            action: Load::Idle,
            close_when_done: true,
            error: None,
            fresh: true,
            sure: false,
            public: Load::Idle,
            left: None,
            secret: Default::default(),
            equalizer: Default::default(),
            problem: Default::default(),
            new_name: None,
            collection: Default::default(),
            adder: Default::default(),
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        cx: &mut Cx,
        pb: &mut Playback,
        sync: &Sync,
    ) -> Step {
        let mut close = false;
        let mut sheet = std::mem::take(&mut self.sheet);
        let shown = sheet.show(ctx, "dialog", |ui| {
            let wide = matches!(
                self.kind,
                Dialog::Overview(..)
                    | Dialog::Shortcuts
                    | Dialog::Report(_)
                    | Dialog::ReportProblem
                    | Dialog::Stupid
                    | Dialog::Equalizer
                    | Dialog::FillCollection(_)
            );
            ui.set_width(
                if wide { 600.0_f32 } else { 430.0 }.min(ctx.content_rect().width() - 90.0),
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.title()).font(display(21.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = round(ui, icon::X, tr("Close (Esc)"), 34.0, false).clicked();
                });
            });
            ui.add_space(6.0);
            self.content(ui, cx, pb, sync)
        });
        self.sheet = sheet;
        if shown.gone {
            return Step::Close;
        }
        if close || shown.dismissed {
            self.close();
        }
        shown.inner
    }

    /// Shrinks away; `show` reports the end.
    pub fn close(&mut self) {
        self.sheet.closing = true;
    }

    pub fn is_closing(&self) -> bool {
        self.sheet.closing
    }

    /// Everything below the title.
    pub fn content(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync) -> Step {
        self.body(ui, cx, pb, sync);
        if self.action.is_pending() {
            w::spinner_small(ui);
        }
        if let Some(e) = &self.error {
            w::wrapped(ui, e, regular(13.0), theme::red());
        }
        self.fresh = false;
        if self.joining && pb.playlist_item.is_some() {
            self.joining = false;
            return Step::Done {
                message: String::new(),
                close: true,
            };
        }
        match self.action.take() {
            Some(Ok(message)) => {
                cx.act(Action::Changed(self.left.take()));
                return Step::Done {
                    message,
                    close: self.close_when_done,
                };
            }
            Some(Err(e)) => self.error = Some(crate::i18n::error(&e)),
            None => {}
        }
        Step::Open
    }

    pub fn title(&self) -> &str {
        match &self.kind {
            Dialog::AddToPlaylist(_) => tr("Add to playlist"),
            Dialog::AddToCollection(_) => tr("Add to collection"),
            Dialog::Password => tr("Change password"),
            Dialog::EditPlaylist(_) => tr("Edit playlist"),
            Dialog::EditCollection(_) => tr("Edit collection"),
            Dialog::FillCollection(_) => tr("Add titles"),
            Dialog::Devices(Some(_)) => tr("Play on…"),
            Dialog::Devices(None) => tr("Devices"),
            Dialog::SyncPlay => tr("Watch together"),
            Dialog::Stupid => tr("Stupid Mode examples"),
            Dialog::Equalizer => tr("Equalizer"),
            Dialog::QuickConnect => tr("Quick Connect"),
            Dialog::Subtitles(_) => tr("Find subtitles"),
            Dialog::TraktRating(_) => tr("Rate on Trakt"),
            Dialog::Overview(title, _) => title,
            Dialog::Shortcuts => tr("Keyboard shortcuts"),
            Dialog::ReportProblem => tr("Report a problem"),
            Dialog::Tor => tr("Tor mode"),
            Dialog::Discord => "Discord",
            Dialog::Erase(kind) => privacy::title(*kind),
            Dialog::Report(_) => tr("Diagnostic report"),
        }
    }

    fn body(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync) {
        match self.kind.clone() {
            Dialog::AddToPlaylist(items) => {
                let ids: Vec<String> = items.into_iter().map(|i| i.id).collect();
                self.add_to(ui, cx, "Playlist", ids);
            }
            Dialog::AddToCollection(item) => self.add_to(ui, cx, "BoxSet", vec![item.id]),
            Dialog::Password => self.password(ui, cx),
            Dialog::Tor => super::tor::panel(ui, cx),
            Dialog::TraktRating(item) => {
                if let Some(job) = super::trakt::rating(ui, cx, &item, self.action.is_pending()) {
                    self.error = None;
                    self.action = job;
                }
            }
            Dialog::Discord => super::discord::panel(ui, cx),
            Dialog::EditPlaylist(item) => self.edit_playlist(ui, cx, &item),
            Dialog::EditCollection(item) => {
                let admin = cx.me.policy.is_administrator;
                if admin
                    && !self.action.is_pending()
                    && let Some(job) = self.collection.show(ui, cx, &item)
                {
                    self.error = None;
                    self.action = job;
                }
                if item.can_delete {
                    if admin {
                        ui.separator();
                    } else {
                        let text =
                            tr("Only administrators can change name, description and picture.");
                        w::wrapped(ui, text, regular(13.0), theme::muted());
                    }
                    let text = tr("The movies and shows in it stay in your library.");
                    w::wrapped(ui, text, regular(13.0), theme::muted());
                    self.delete_list(ui, cx, &item);
                }
            }
            Dialog::FillCollection(item) => self.adder.show(ui, cx, &item),
            Dialog::Devices(item) => self.devices(ui, cx, item.as_ref()),
            Dialog::SyncPlay => self.sync_play(ui, cx, pb, sync),
            Dialog::Stupid => stupid_examples(ui),
            Dialog::Equalizer => self.equalizer.show(ui, cx),
            Dialog::QuickConnect => {
                w::wrapped(
                    ui,
                    tr("Enter the code shown on the device you want to sign in."),
                    regular(14.0),
                    theme::muted(),
                );
                let e = input(
                    ui,
                    "qc-code",
                    &mut self.text,
                    tr("6-digit code"),
                    false,
                    ui.available_width(),
                );
                if self.fresh {
                    e.request_focus();
                }
                let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (pill(ui, icon::CHECK, tr("Approve"), true).clicked() || enter)
                    && !self.text.trim().is_empty()
                {
                    let (c, code) = (cx.client.clone(), self.text.trim().to_owned());
                    self.error = None;
                    self.action = cx.rt.load(async move {
                        match c.quick_connect_authorize(&code).await {
                            Ok(()) => Ok(tr("Device signed in").into()),
                            Err(Error::NotFound) => Err(Error::Playback(
                                tr("This code is unknown or has expired.").into(),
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
                    .show(ui, |ui| w::wrapped(ui, &text, regular(15.0), theme::text()));
            }
            Dialog::Shortcuts => {
                let height = (ui.ctx().content_rect().height() - 190.0).max(120.0);
                ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, shortcuts);
            }
            Dialog::Report(text) => privacy::report(ui, cx, &text),
            Dialog::ReportProblem => self.problem.show(ui, cx),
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
            Load::Failed(e) => w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red()),
            _ => {
                w::spinner_small(ui);
            }
        }
        ui.add_space(6.0);
        input(
            ui,
            "new-list",
            &mut self.text,
            if playlist {
                tr("New playlist")
            } else {
                tr("New collection")
            },
            false,
            width,
        );
        let create =
            pill(ui, icon::PLUS, tr("Create"), true).clicked() && !self.text.trim().is_empty();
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
            Ok(tr_with("Added to {shown}", &[("shown", &shown)]))
        });
    }

    fn password(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let width = ui.available_width();
        let hints = [
            tr("Current password"),
            tr("New password"),
            tr("New password again"),
        ];
        for (i, hint) in hints.into_iter().enumerate() {
            let e = input(
                ui,
                ["pw-old", "pw-new", "pw-again"][i],
                &mut self.secret[i],
                hint,
                true,
                width,
            );
            if self.fresh && i == 0 {
                e.request_focus();
            }
        }
        let [old, new, again] = &self.secret;
        let same = new == again;
        if !again.is_empty() && !same {
            w::wrapped(
                ui,
                tr("The new passwords differ."),
                regular(13.0),
                theme::muted(),
            );
        }
        if pill(ui, icon::CHECK, tr("Change password"), true).clicked()
            && same
            && !new.is_empty()
            && !self.action.is_pending()
        {
            let (c, old, new) = (cx.client.clone(), old.clone(), new.clone());
            self.error = None;
            self.action = cx.rt.load(async move {
                match c.set_password(&old, &new).await {
                    Ok(()) => Ok(tr("Password changed").into()),
                    Err(Error::Forbidden | Error::Unauthorized) => Err(Error::Playback(
                        tr("The current password is wrong, or you can't change it.").into(),
                    )),
                    Err(e) => Err(e),
                }
            });
        }
    }

    fn edit_playlist(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        if self.fresh {
            self.text.clone_from(&item.name);
            let (c, id) = (cx.client.clone(), item.id.clone());
            self.public = cx.rt.fetch(async move { c.playlist_public(&id).await });
        }
        self.public.poll();
        input(
            ui,
            "list-name",
            &mut self.text,
            tr("Name"),
            false,
            ui.available_width(),
        );
        match &mut self.public {
            Load::Ready(public) => {
                ui.horizontal(|ui| {
                    w::toggle(ui, public, tr("Public"));
                    ui.label(tr("Everybody on this server can see it"));
                });
                let public = *public;
                ui.add_space(4.0);
                if pill(ui, icon::CHECK, tr("Save"), true).clicked() && !self.text.trim().is_empty()
                {
                    let (c, id) = (cx.client.clone(), item.id.clone());
                    let name = self.text.trim().to_owned();
                    self.error = None;
                    self.action = cx.rt.load(async move {
                        c.update_playlist(&id, &name, public).await?;
                        Ok(tr("Playlist saved").into())
                    });
                }
            }
            Load::Failed(Error::Forbidden | Error::NotFound) => {
                let text = tr("Only the owner can change this playlist.");
                w::wrapped(ui, text, regular(14.0), theme::muted());
            }
            Load::Failed(e) => w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red()),
            _ => {
                w::spinner_small(ui);
            }
        }
        if item.can_delete {
            ui.separator();
            self.delete_list(ui, cx, item);
        }
    }

    fn delete_list(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        ui.horizontal(|ui| {
            w::toggle(ui, &mut self.sure, tr("Delete"));
            ui.label(tr_with("Delete “{name}” for good", &[("name", &item.name)]));
        });
        if self.sure && w::danger(ui, icon::TRASH, tr("Delete")).clicked() {
            let (c, item) = (cx.client.clone(), item.clone());
            self.left = Some(item.id.clone());
            self.error = None;
            self.action = cx.rt.load(async move {
                c.delete_list(&item).await?;
                Ok(tr_with("Deleted {name}", &[("name", &item.name)]))
            });
        }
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
                    tr(
                        "No other devices right now. Open Jellyfin on your TV, phone or browser and try again.",
                    ),
                    regular(14.0),
                    theme::muted(),
                );
                again = pill(ui, icon::ARROW_CLOCKWISE, tr("Look again"), false).clicked();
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
                                    symbol::alone(ui, icon::MONITOR, regular(24.0), theme::muted());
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
                                        ui.label(
                                            RichText::new(now).size(12.5).color(theme::muted()),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if let Some(i) = item {
                                                if pill(ui, icon::PLAY, tr("Play"), true).clicked()
                                                {
                                                    command =
                                                        Some((s.id.clone(), "", Some(i.clone())));
                                                }
                                            } else if s.now_playing_item.is_some() {
                                                for (g, tip, cmd) in [
                                                    (icon::STOP, tr("Stop"), "Stop"),
                                                    (icon::SKIP_FORWARD, tr("Next"), "NextTrack"),
                                                    (
                                                        icon::PLAY_PAUSE,
                                                        tr("Play or pause"),
                                                        "PlayPause",
                                                    ),
                                                    (
                                                        icon::SKIP_BACK,
                                                        tr("Previous"),
                                                        "PreviousTrack",
                                                    ),
                                                    (icon::SPEAKER_HIGH, tr("Louder"), "+"),
                                                    (icon::SPEAKER_LOW, tr("Quieter"), "-"),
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
                again = pill(ui, icon::ARROW_CLOCKWISE, tr("Refresh"), false).clicked();
                if item.is_none() {
                    let width = ui.available_width();
                    input(
                        ui,
                        "message",
                        &mut self.text,
                        tr("Show a message on…"),
                        false,
                        width,
                    );
                    if !self.text.trim().is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for s in list {
                                if chip(ui, &s.device_name, false).clicked() {
                                    command = Some((s.id.clone(), "message", None));
                                }
                            }
                        });
                    }
                }
            }
            Load::Failed(e) => w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red()),
            _ => {
                w::spinner_small(ui);
            }
        }
        if again {
            self.sessions = Load::Idle;
        }
        if let Some((session, cmd, item)) = command {
            let c = cx.client.clone();
            self.close_when_done = item.is_some();
            let text = self.text.trim().to_owned();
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
                    Ok(tr("Playing on the other device").into())
                } else {
                    match cmd {
                        "+" => c.general_command(&session, "VolumeUp", None).await?,
                        "-" => c.general_command(&session, "VolumeDown", None).await?,
                        "message" => {
                            c.send_message(&session, &text).await?;
                            return Ok(tr("Message sent").into());
                        }
                        _ => c.remote_command(&session, cmd).await?,
                    }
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
            if !self.rename_group(ui, cx, pb, sync) {
                return;
            }
            let state = if sync.state.is_empty() {
                &g.state
            } else {
                &sync.state
            };
            let state = group_state(state);
            ui.label(RichText::new(state).color(theme::muted()));
            w::members(ui, cx, &g.participants);
            w::wrapped(
                ui,
                tr("Anything you play now plays for everyone. Pausing and seeking stay in sync."),
                regular(13.5),
                theme::muted(),
            );
            if let Some(why) = &sync.problem {
                w::wrapped(ui, why, regular(13.5), theme::red());
            } else if state == tr("Nothing playing") && pb.playlist_item.is_none() {
                let text = tr("Waiting for someone to start something. It opens here by itself.");
                w::wrapped(ui, text, semibold(14.0), theme::text());
            }
            ui.horizontal_wrapped(|ui| {
                if sync.can_catch_up() {
                    let text = if sync.problem.is_some() {
                        tr("Try again")
                    } else {
                        tr("Watch along")
                    };
                    if pill(ui, icon::PLAY, text, true).clicked() {
                        let (c, id) = (c.clone(), g.group_id.clone());
                        self.joining = true;
                        self.action = cx
                            .rt
                            .load(async move { c.sync_join(&id).await.map(|()| String::new()) });
                    }
                }
                if pb.is_video()
                    && pb.playlist_item.is_none()
                    && pill(ui, icon::PLAY, tr("Share what I'm watching"), true).clicked()
                {
                    let ids: Vec<String> = pb.queue.iter().map(|i| i.id.clone()).collect();
                    let (index, at, c) = (pb.index, pb.state.position, c.clone());
                    self.action = cx.rt.load(async move {
                        c.sync_queue(&ids, index, at).await.map(|()| String::new())
                    });
                }
                if pill(ui, icon::SIGN_OUT, tr("Leave group"), false).clicked() {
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
                tr("Your account isn't allowed to use SyncPlay on this server."),
                regular(14.0),
                theme::muted(),
            );
            return;
        }
        let join = self.group_list(ui, cx);
        if let Some(id) = join {
            self.error = None;
            self.joining = true;
            let c = c.clone();
            self.action = cx
                .rt
                .load(async move { c.sync_join(&id).await.map(|()| String::new()) });
        }
        if cx.me.policy.sync_play_access != "JoinGroups" {
            let own = tr_with("Group of {name}", &[("name", &cx.me.name)]);
            w::wrapped(
                ui,
                tr("Name of a new group"),
                semibold(13.0),
                theme::muted(),
            );
            let field = input(
                ui,
                "group",
                &mut self.text,
                &own,
                false,
                ui.available_width(),
            );
            shorten(&mut self.text);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                let busy = self.action.is_pending();
                if (pill(ui, icon::PLUS, tr("Create group"), true).clicked() || enter) && !busy {
                    self.error = None;
                    let typed = self.text.trim();
                    let name = if typed.is_empty() {
                        own
                    } else {
                        typed.to_owned()
                    };
                    self.text.clear();
                    self.action = cx
                        .rt
                        .load(async move { c.sync_create(&name).await.map(|()| String::new()) });
                }
            });
        }
    }

    /// The groups that can be joined, looked up again every few seconds while they are shown.
    fn group_list(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<String> {
        const LOOK: Duration = Duration::from_secs(5);
        let c = cx.client.clone();
        if self.groups.is_idle() {
            self.groups = cx.rt.load(sync::groups(c));
            self.groups_at = Some(Instant::now());
        } else if self.groups_next.is_idle() && self.groups_at.is_some_and(|t| t.elapsed() >= LOOK)
        {
            self.groups_next = cx.rt.load(sync::groups(c));
            self.groups_at = Some(Instant::now());
        }
        self.groups.poll();
        self.groups_next.poll();
        if self.groups_next.ready().is_some() {
            self.groups = std::mem::replace(&mut self.groups_next, Load::Idle);
        } else if matches!(self.groups_next, Load::Failed(_)) {
            self.groups_next = Load::Idle;
        }
        ui.ctx().request_repaint_after(LOOK);
        let mut join = None;
        match &self.groups {
            Load::Ready(g) if g.is_empty() => w::wrapped(
                ui,
                tr("No groups yet. Create one and invite your friends."),
                regular(14.0),
                theme::muted(),
            ),
            Load::Ready(list) => {
                ScrollArea::vertical()
                    .max_height(360.0)
                    .min_scrolled_height(360.0)
                    .show(ui, |ui| {
                        for g in list {
                            if group_card(ui, cx, g) {
                                join = Some(g.group.group_id.clone());
                            }
                        }
                    });
            }
            Load::Failed(e) => w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red()),
            _ => {
                w::spinner_small(ui);
            }
        }
        join
    }

    /// Name of the group, or the field to change it. Returns whether the rest should be shown.
    fn rename_group(&mut self, ui: &mut Ui, cx: &mut Cx, pb: &mut Playback, sync: &Sync) -> bool {
        let Some(g) = &sync.group else { return true };
        let Some(name) = &mut self.new_name else {
            let mut start = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(&g.group_name).font(semibold(17.0)));
                start = round(ui, icon::PENCIL_SIMPLE, tr("Rename group"), 32.0, false).clicked();
            });
            if start {
                self.error = None;
                self.new_name = Some(g.group_name.clone());
            }
            return true;
        };
        // Jellyfin can't rename a group. Starting a new one is the same only while nobody else
        // would be left behind.
        if g.participants.len() > 1 {
            let text = tr(
                "Jellyfin can't rename a group while others are in it. Once you're alone in the group, you can change its name.",
            );
            w::wrapped(ui, text, regular(14.0), theme::muted());
            if pill(ui, icon::ARROW_LEFT, tr("Back"), false).clicked() {
                self.new_name = None;
            }
            return false;
        }
        let field = input(
            ui,
            "group-name",
            name,
            tr("Name of the group"),
            false,
            ui.available_width(),
        );
        shorten(name);
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let wanted = name.trim().to_owned();
        let old = g.group_name.clone();
        let mut done = false;
        ui.horizontal(|ui| {
            if self.action.is_pending() {
                w::spinner(ui);
                return;
            }
            let save = pill(ui, icon::CHECK, tr("Rename"), true).clicked() || enter;
            if save && !wanted.is_empty() {
                done = true;
                if wanted != old {
                    let c = cx.client.clone();
                    let queue: Vec<String> = pb.queue.iter().map(|i| i.id.clone()).collect();
                    let shared = pb.playlist_item.is_some();
                    let (index, at) = (pb.index, pb.state.position);
                    self.error = None;
                    self.action = cx.rt.load(async move {
                        c.sync_command("Leave").await?;
                        if let Err(e) = c.sync_create(&wanted).await {
                            // Better the old name than no group.
                            c.sync_create(&old).await?;
                            return Err(e);
                        }
                        if shared {
                            c.sync_queue(&queue, index, at).await?;
                        }
                        Ok(tr("Group renamed").into())
                    });
                }
            }
            done |= pill(ui, icon::X, tr("Cancel"), false).clicked();
        });
        if done {
            self.new_name = None;
        }
        false
    }

    fn find_subtitles(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        if self.text.is_empty() {
            self.text = "eng".into();
        }
        let before = self.text.clone();
        ui.horizontal_wrapped(|ui| {
            for (name, code) in [
                (tr("English"), "eng"),
                (tr("German"), "ger"),
                (tr("French"), "fre"),
                (tr("Spanish"), "spa"),
                (tr("Italian"), "ita"),
                (tr("Portuguese"), "por"),
                (tr("Dutch"), "dut"),
                (tr("Polish"), "pol"),
                (tr("Turkish"), "tur"),
                (tr("Japanese"), "jpn"),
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
                    tr("Nothing found. The server needs a subtitle provider plugin for this."),
                    regular(14.0),
                    theme::muted(),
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
            Load::Failed(e) => w::wrapped(ui, &crate::i18n::error(e), regular(13.0), theme::red()),
            _ => {
                w::spinner_small(ui);
            }
        }
        if let Some(sub) = pick {
            let (c, id) = (cx.client.clone(), item.id.clone());
            self.action = cx.rt.load(async move {
                c.download_subtitle(&id, &sub)
                    .await
                    .map(|()| tr("Subtitle added. Reopen the video to select it.").into())
            });
        }
    }
}

fn shortcuts(ui: &mut Ui) {
    let left = [
        (tr("Ctrl F  or  /"), tr("Search")),
        (tr("Alt ←  or  Backspace"), tr("Back")),
        (tr("Ctrl H"), tr("Home")),
        (tr("Ctrl ,"), tr("Settings")),
        (tr("Tab, arrows, Enter"), tr("Move and open")),
        ("F11", tr("Full screen")),
        ("Ctrl P", tr("Pet menu")),
        ("Ctrl L", tr("Lock GStream")),
        (tr("Media keys"), tr("Always work")),
    ];
    let right = [
        (tr("Space  K"), tr("Play or pause")),
        ("← →  J L", tr("Skip back or forward")),
        (tr("↑ ↓  or  wheel"), tr("Volume")),
        ("M", tr("Mute")),
        ("F", tr("Full screen")),
        ("P", tr("Picture in picture")),
        ("N  B", tr("Next, previous")),
        ("C  A", tr("Subtitles, audio track")),
        ("G  H", tr("Subtitle delay")),
        ("[  ]", tr("Speed")),
        ("S", tr("Skip intro or credits")),
        ("0 – 9", tr("Jump to 0 – 90%")),
        ("I", tr("Playback info")),
        ("R", tr("Repeat a section")),
        ("T", tr("Save the picture")),
    ];
    ui.columns(2, |c| {
        for (ui, (title, keys)) in c
            .iter_mut()
            .zip([(tr("Everywhere"), &left[..]), (tr("Player"), &right[..])])
        {
            ui.label(RichText::new(title).font(semibold(14.0)));
            for (k, what) in keys {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*k).font(semibold(12.5)));
                    ui.label(RichText::new(*what).size(12.5).color(theme::muted()));
                });
            }
        }
    });
}

/// Jellyfin takes 200 characters, headings hold far fewer.
fn shorten(name: &mut String) {
    const MOST: usize = 60;
    if name.chars().count() > MOST {
        *name = name.chars().take(MOST).collect();
    }
}

/// One group with what it watches. Returns whether to join it.
fn group_card(ui: &mut Ui, cx: &mut Cx, card: &GroupCard) -> bool {
    let mut join = false;
    egui::Frame::NONE
        .fill(theme::raised())
        .corner_radius(16.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let size = egui::vec2(58.0, 87.0);
                let art = card.watching.as_ref().and_then(|w| w.item.poster());
                let art = art.and_then(|a| cx.images.get(cx.client, a.path(160)));
                if let Some((tex, _)) = art {
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    let uv = crate::images::cover(tex.resolution(), rect);
                    let radius = egui::CornerRadius::same(8);
                    let opacity = ui.opacity();
                    ui.painter()
                        .add(crate::images::textured(rect, radius, &tex, uv, opacity));
                }
                ui.vertical(|ui| {
                    w::wrapped(ui, &card.group.group_name, semibold(16.0), theme::text());
                    let state = group_state(&card.group.state);
                    ui.horizontal_wrapped(|ui| {
                        w::faces(ui, cx, &card.group.participants);
                        let who = card.group.participants.join(", ");
                        w::wrapped(
                            ui,
                            &format!("{state}  ·  {who}"),
                            regular(13.0),
                            theme::muted(),
                        );
                    });
                    if let Some(watching) = &card.watching {
                        w::wrapped(
                            ui,
                            &full_title(&watching.item),
                            regular(14.0),
                            theme::text(),
                        );
                        let total = gstream_api::from_ticks(watching.item.run_time_ticks);
                        let mut at = w::clock(watching.position);
                        if total > 0.0 {
                            at = format!("{at} / {}", w::clock(total));
                        }
                        if watching.paused {
                            at = format!("{at}  ·  {}", tr("Paused"));
                        }
                        w::wrapped(ui, &at, regular(12.5), theme::muted());
                    } else if card.group.state == "Idle" {
                        let text =
                            tr("Join now, it starts by itself once somebody plays something.");
                        w::wrapped(ui, text, regular(12.5), theme::muted());
                    } else {
                        let text = tr("Your account only learns what is playing after joining.");
                        w::wrapped(ui, text, regular(12.5), theme::muted());
                    }
                    ui.add_space(4.0);
                    join = pill(ui, icon::PLAY, tr("Join and synchronize"), true).clicked();
                });
            });
        });
    ui.add_space(8.0);
    join
}

fn group_state(state: &str) -> &str {
    match state {
        "Idle" => tr("Nothing playing"),
        "Waiting" => tr("Waiting for everyone"),
        "Paused" => tr("Paused"),
        "Playing" => tr("Playing"),
        other => other,
    }
}

/// With series, season and episode, as far as there are any.
fn full_title(item: &Item) -> String {
    if item.kind != Kind::Episode || item.series_name.is_empty() {
        return item.name.clone();
    }
    let number = match (item.parent_index_number, item.index_number) {
        (Some(s), Some(e)) => format!("S{s} E{e} · "),
        _ => String::new(),
    };
    format!("{} · {number}{}", item.series_name, item.name)
}

/// A few texts side by side, and the words behind them. Works whether the mode is on or not.
fn stupid_examples(ui: &mut Ui) {
    let examples = [
        tr("Your account isn't allowed to play this."),
        tr("The server took too long to respond."),
        tr(
            "Heavy work for the server. Off means GStream never asks for it, except when you pick a lower quality.",
        ),
        tr("Takes both of these through the Tor network. Your server doesn't learn your address."),
    ];
    ScrollArea::vertical()
        .max_height(420.0)
        .min_scrolled_height(420.0)
        .show(ui, |ui| {
            for text in examples {
                w::wrapped_plain(ui, tr("Normally"), semibold(12.0), theme::muted());
                w::wrapped_plain(ui, text, regular(14.0), theme::text());
                if let Some(silly) = crate::stupid::sample(text) {
                    ui.add_space(3.0);
                    w::wrapped_plain(ui, tr("In Stupid Mode"), semibold(12.0), theme::muted());
                    w::wrapped_plain(ui, &silly, regular(14.0), w::SILLY);
                }
                ui.add_space(14.0);
            }
            w::wrapped_plain(ui, tr("Words worth knowing"), semibold(16.0), theme::text());
            for word in crate::stupid::WORDS {
                let word = tr(word);
                ui.add_space(8.0);
                w::wrapped_plain(ui, word, regular(13.5), theme::text());
                if let Some(silly) = crate::stupid::sample(word) {
                    w::wrapped_plain(ui, &silly, regular(13.5), w::SILLY);
                }
            }
        });
}
