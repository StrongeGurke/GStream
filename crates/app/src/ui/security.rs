//! The security settings and the screen of a locked app.

use eframe::egui::{self, Key, RichText, Ui, vec2};
use egui_phosphor::regular as icon;

use super::settings::{row, select, switch};
use super::symbol;
use super::widgets::{self as w, busy_pill, pill};
use crate::cx::{Action, Cx};
use crate::i18n::{tr, tr_with};
use crate::lock::{self, Attempt, Security};
use crate::task::{Load, Rt};
use crate::theme::{self, regular, semibold};

/// Runs what derives a key off the UI thread.
fn work<T: Send + 'static>(rt: &Rt, f: impl FnOnce() -> T + Send + 'static) -> Load<T> {
    rt.load(async move {
        tokio::task::spawn_blocking(f)
            .await
            .map_err(|_| gstream_api::Error::Playback(tr("That didn't work.").into()))
    })
}

#[derive(Default)]
pub struct Page {
    pin: String,
    repeat: String,
    saving: Load<bool>,
    removing: Load<Attempt>,
}

impl Page {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        heading(ui, tr("App lock"));
        if let Some(done) = self.saving.take() {
            let text = if matches!(done, Ok(true)) {
                (self.pin, self.repeat) = Default::default();
                tr("GStream is now protected by your PIN")
            } else {
                tr("That didn't work.")
            };
            cx.act(Action::Toast(text.into()));
        }
        if let Some(done) = self.removing.take() {
            let text = match done {
                Ok(Attempt::Right) => {
                    lock::remove();
                    self.pin.clear();
                    tr("The PIN was removed").into()
                }
                Ok(Attempt::Wait(s)) => wait_text(s),
                _ => tr("Wrong PIN").into(),
            };
            cx.act(Action::Toast(text));
        }
        if lock::has_pin() {
            row(
                ui,
                tr("Change or remove"),
                tr("Enter the current PIN to remove the lock. Ctrl+L locks at once."),
                |ui| {
                    let busy = self.removing.is_pending();
                    if busy_pill(ui, icon::TRASH, tr("Remove"), false, busy).clicked() && !busy {
                        let pin = self.pin.clone();
                        self.removing = work(cx.rt, move || lock::check(&pin));
                    }
                    if pill(ui, icon::LOCK_SIMPLE, tr("Lock now"), true).clicked() {
                        cx.act(Action::Lock);
                    }
                    w::input(ui, "pin-old", &mut self.pin, tr("PIN"), true, 150.0);
                },
            );
            let s = &mut cx.cfg.security;
            select(
                ui,
                tr("Lock when idle"),
                tr("Not while something is playing."),
                &mut s.idle_minutes,
                &[
                    (tr("Never"), 0),
                    (tr("1 minute"), 1),
                    (tr("5 minutes"), 5),
                    (tr("15 minutes"), 15),
                    (tr("1 hour"), 60),
                ],
            );
            switch(ui, tr("Lock when minimized"), "", &mut s.lock_hidden);
        } else {
            row(
                ui,
                tr("Protect GStream with a PIN"),
                tr(
                    "Asked at every start. At least 4 characters. It keeps others at this PC out of the app, not an administrator of the PC.",
                ),
                |ui| {
                    let ready = lock::PIN_LENGTH.contains(&self.pin.chars().count())
                        && self.pin == self.repeat
                        && !self.saving.is_pending();
                    ui.add_enabled_ui(ready, |ui| {
                        let busy = self.saving.is_pending();
                        if busy_pill(ui, icon::CHECK, tr("Save"), true, busy).clicked() {
                            let pin = self.pin.clone();
                            self.saving = work(cx.rt, move || lock::set_pin(&pin));
                        }
                    });
                    w::input(
                        ui,
                        "pin-repeat",
                        &mut self.repeat,
                        tr("Repeat PIN"),
                        true,
                        150.0,
                    );
                    w::input(ui, "pin-new", &mut self.pin, tr("PIN"), true, 150.0);
                },
            );
        }
        let s: &mut Security = &mut cx.cfg.security;

        heading(ui, tr("Connections"));
        switch(
            ui,
            tr("Only encrypted connections"),
            tr(
                "Refuses servers without HTTPS outside your home network, so nobody on the way reads your password.",
            ),
            &mut s.https_only,
        );

        heading(ui, tr("On this PC"));
        switch(
            ui,
            tr("Hide from screen capture"),
            tr("Screenshots, recordings and screen sharing show nothing of this window."),
            &mut s.hide_from_capture,
        );
        switch(
            ui,
            tr("Sign out when closing"),
            tr(
                "Ends the sessions on the server, so the next start asks for the password. Also when GStream restarts for an update.",
            ),
            &mut s.sign_out_on_exit,
        );
        switch(
            ui,
            tr("Clear artwork and log when closing"),
            tr("Nothing about what you looked at stays on this PC."),
            &mut s.clear_on_exit,
        );
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(semibold(16.0)));
}

fn wait_text(seconds: u64) -> String {
    tr_with(
        "Too many tries. Wait {seconds} seconds.",
        &[("seconds", &seconds.to_string())],
    )
}

/// What happens on the lock screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Locked,
    Unlocked,
    /// The PIN is forgotten: sign out of everything and remove the lock.
    Forget,
}

#[derive(Default)]
pub struct Screen {
    pin: String,
    checking: Load<Attempt>,
    problem: String,
    /// The button to forget the PIN was pressed once.
    sure: bool,
}

impl Screen {
    pub fn show(&mut self, ui: &mut Ui, rt: &Rt) -> Outcome {
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::bg());
        if super::cute::on() {
            super::cute::backdrop(ui.painter(), ui.max_rect());
        }
        if let Some(done) = self.checking.take() {
            self.pin.clear();
            match done {
                Ok(Attempt::Right) => return Outcome::Unlocked,
                Ok(Attempt::Wait(s)) => self.problem = wait_text(s),
                _ => self.problem = tr("Wrong PIN").into(),
            }
        }
        let mut outcome = Outcome::Locked;
        let top = ((ui.available_height() - 330.0) / 2.0).max(16.0);
        ui.vertical_centered(|ui| {
            ui.add_space(top);
            if super::cute::on() {
                let (rect, _) = ui.allocate_exact_size(vec2(120.0, 90.0), egui::Sense::hover());
                super::cute::face(ui.painter(), rect.center(), 84.0, theme::accent());
            } else {
                symbol::alone(ui, icon::LOCK_SIMPLE, regular(52.0), theme::text());
            }
            ui.add_space(6.0);
            ui.label(RichText::new(tr("GStream is locked")).font(semibold(24.0)));
            ui.add_space(12.0);
            let r = w::input(ui, "lock-pin", &mut self.pin, tr("PIN"), true, 260.0);
            let busy = self.checking.is_pending();
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            // Ready to type, but Tab still reaches the buttons.
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
                ui.ctx().request_repaint();
            }
            ui.add_space(6.0);
            let unlock = tr("Unlock");
            let clicked = busy_pill(ui, icon::LOCK_SIMPLE_OPEN, unlock, true, busy).clicked();
            if (clicked || entered) && !busy && !self.pin.is_empty() {
                let pin = self.pin.clone();
                self.problem.clear();
                self.checking = work(rt, move || lock::check(&pin));
            }
            ui.add_space(4.0);
            w::wrapped_plain(ui, &self.problem, regular(13.5), theme::amber());
            ui.add_space(18.0);
            let text = if self.sure {
                tr("Yes, sign out of every account on this PC")
            } else {
                tr("Forgot the PIN?")
            };
            if pill(ui, icon::SIGN_OUT, text, false).clicked() {
                if self.sure {
                    outcome = Outcome::Forget;
                }
                self.sure = !self.sure;
            }
        });
        outcome
    }
}
