//! Settings → Windows: the menu of the taskbar button, controllers and notifications.

use eframe::egui::{RichText, Ui};
use egui_phosphor::regular as icon;

use super::settings::{row, switch};
use super::widgets::{self as w, pill};
use crate::cx::{Action, Cx};
use crate::i18n::tr;
use crate::services::SeerrState;
use crate::theme::{self, regular, semibold};

fn title(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(semibold(16.0)));
}

pub fn settings(ui: &mut Ui, cx: &mut Cx) {
    title(ui, tr("Taskbar"));
    switch(
        ui,
        tr("Progress on the taskbar"),
        tr("Shows how far a title has played, also while the window is minimized."),
        &mut cx.cfg.taskbar_progress,
    );
    switch(
        ui,
        tr("Titles in the menu of the taskbar button"),
        tr(
            "A right click there offers what you can go on with, what you played and your favorites. Windows keeps this list. It stays without titles while GStream has a PIN or hides titles from Windows.",
        ),
        &mut cx.cfg.desktop.jump_titles,
    );

    title(ui, tr("Controller"));
    switch(
        ui,
        tr("Use a controller"),
        tr(
            "Xbox controllers and what behaves like one, and those of the PlayStation 4 and 5. Only read while GStream is in front.",
        ),
        &mut cx.cfg.desktop.controller,
    );
    if cx.cfg.desktop.controller {
        for (keys, page, film) in [
            (tr("D-pad, left stick"), tr("Move"), tr("Seek and volume")),
            ("A · ✕", tr("Open"), tr("Play or pause")),
            ("B · ○", tr("Back"), tr("Back")),
            ("X · □", tr("Play or pause"), tr("Play or pause")),
            ("Y · △", tr("Search"), tr("Subtitles")),
            (
                "LB RB · L1 R1",
                tr("Previous and next control"),
                tr("Previous and next title"),
            ),
            ("LT RT · L2 R2", tr("Volume"), tr("Volume")),
            (tr("Right stick"), tr("Scroll"), tr("Volume")),
            (tr("Menu"), tr("Settings"), tr("Into the controls")),
            (tr("View"), tr("Home"), tr("Home")),
        ] {
            ui.horizontal(|ui| {
                let muted = |t: &str| RichText::new(t).font(regular(13.0)).color(theme::muted());
                let cell = |ui: &mut Ui, width: f32, text: RichText| {
                    let size = eframe::egui::vec2(width, 20.0);
                    let left = eframe::egui::Layout::left_to_right(eframe::egui::Align::Center);
                    ui.allocate_ui_with_layout(size, left, |ui| {
                        ui.set_min_width(width);
                        ui.label(text);
                    });
                };
                ui.add_space(20.0);
                cell(ui, 170.0, RichText::new(keys).font(semibold(13.0)));
                cell(ui, 230.0, muted(page));
                let text = if film == page {
                    String::new()
                } else {
                    format!("{}: {film}", tr("in films"))
                };
                cell(ui, 260.0, muted(&text));
            });
        }
    }

    title(ui, tr("Notifications"));
    switch(
        ui,
        tr("Notifications of Windows"),
        tr(
            "Only while GStream runs and another window is in front. There is no service in the background.",
        ),
        &mut cx.cfg.desktop.notify.on,
    );
    cx.cfg.desktop.notify.settle();
    if !cx.cfg.desktop.notify.on {
        return;
    }
    let seerr = cx.services.status().map(|s| &s.seerr);
    let requests = if seerr == Some(&SeerrState::SignedIn) {
        tr("Asks your Seerr every 15 minutes while GStream runs.")
    } else {
        tr("Needs Seerr.")
    };
    let n = &mut cx.cfg.desktop.notify;
    switch(ui, tr("A new version of GStream"), "", &mut n.updates);
    switch(
        ui,
        tr("Something you requested is there"),
        requests,
        &mut n.requests,
    );
    switch(
        ui,
        tr("New titles in the library"),
        tr("When your server says so, at most every half hour."),
        &mut n.library,
    );
    row(
        ui,
        tr("Try it"),
        tr(
            "If nothing appears, Windows blocks notifications, for example while you don't want to be disturbed.",
        ),
        |ui| {
            if pill(ui, icon::BELL, tr("Show one"), false).clicked() {
                cx.act(Action::TryNotification);
            }
        },
    );
    if !cx.cfg.show_titles {
        w::wrapped(
            ui,
            tr("Titles stay out of notifications, as you hide them from Windows."),
            regular(13.0),
            theme::muted(),
        );
    }
}
