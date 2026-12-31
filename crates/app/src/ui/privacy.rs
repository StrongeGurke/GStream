//! Settings pages about privacy and local data, and the confirmation for deleting things.

use crate::i18n::{tr, tr_count, tr_with};
use eframe::egui::{self, RichText, Ui, vec2};
use egui_phosphor::regular as icon;

use super::settings::{heading, row, select, switch};
use super::symbol;
use super::widgets::{self as w, busy_pill, pill, toggle};
use crate::cx::{Action, Cx, Dialog};
use crate::local::{self, Copy, Erase, Usage, bytes};
use crate::task::Load;
use crate::theme::{self, regular, semibold};

#[derive(Default)]
pub struct Data {
    usage: Load<Usage>,
    report: Load<String>,
}

/// Runs blocking work off the UI thread.
fn off_thread<T: Send + 'static>(cx: &Cx, f: impl FnOnce() -> T + Send + 'static) -> Load<T> {
    cx.rt.load(async move {
        tokio::task::spawn_blocking(f)
            .await
            .map_err(|_| gstream_api::Error::Playback(tr("That didn't work.").into()))
    })
}

pub fn privacy(ui: &mut Ui, cx: &mut Cx) {
    row(
        ui,
        tr("No telemetry, no ads, no tracking"),
        tr("GStream has no server of its own and collects nothing."),
        |ui| {
            symbol::alone(ui, icon::SHIELD_CHECK, regular(26.0), theme::green());
        },
    );

    heading(ui, tr("Connections"));
    let base = cx.client.base().to_owned();
    let secure = base.starts_with("https://");
    let hint = if secure {
        tr_with(
            "{base}\nEncrypted. Windows checks the server's certificate, and there is no way around that.",
            &[("base", &base)],
        )
    } else {
        tr_with(
            "{base}\nNot encrypted. Fine inside your home network, but use HTTPS over the internet.",
            &[("base", &base)],
        )
    };
    row(ui, tr("Your Jellyfin server"), &hint, |ui| {
        let (glyph, color) = if secure {
            (icon::LOCK_SIMPLE, theme::green())
        } else {
            (icon::LOCK_SIMPLE_OPEN, theme::amber())
        };
        symbol::alone(ui, glyph, regular(24.0), color);
    });
    if !cfg!(target_os = "android") {
        switch(
            ui,
            tr("GitHub, for updates"),
            tr("One request per start for the latest version number."),
            &mut cx.cfg.check_updates,
        );
    }
    others(ui, cx);
    switch(
        ui,
        tr("Tor mode"),
        tr("Takes all of these through the Tor network. None of them learns your address."),
        &mut cx.cfg.tor.enabled,
    );

    switch(
        ui,
        tr("The pet's assistant"),
        tr("Sends your questions to the model chosen under Pet. Nothing goes there while off."),
        &mut cx.cfg.ai.enabled,
    );
    row(
        ui,
        tr("Report a problem"),
        tr(
            "GStream sends nothing by itself. It opens GitHub, Telegram, Signal or your mail program when you ask.",
        ),
        |ui| {
            if pill(ui, icon::BUG, tr("Report"), false).clicked() {
                cx.act(Action::Dialog(Dialog::ReportProblem));
            }
        },
    );

    heading(ui, tr("What others can see"));
    // Neither Discord nor a card of what plays is there on Android.
    if !cfg!(target_os = "android") {
        switch(
            ui,
            tr("Discord status"),
            tr(
                "Hands what is playing to the Discord app on this PC, which shows it on your profile.",
            ),
            &mut cx.cfg.discord.enabled,
        );
        switch(
            ui,
            tr("Show titles in Windows"),
            tr(
                "Media keys work either way. Off hides what is playing from the lock screen and the volume overlay.",
            ),
            &mut cx.cfg.show_titles,
        );
    }
    switch(
        ui,
        tr("Tell the server this PC's name"),
        tr("Your server lists devices by name. Off shows “Windows PC” from the next start on."),
        &mut cx.cfg.share_device_name,
    );
    row(
        ui,
        tr("Own device name"),
        tr("What your server lists instead, from the next start on. Empty uses the choice above."),
        |ui| {
            let name = &mut cx.cfg.device_name;
            let plain = if cfg!(target_os = "android") {
                "Android"
            } else {
                "Windows PC"
            };
            w::input(ui, "device-name", name, plain, false, 220.0);
            if name.chars().count() > crate::config::DEVICE_NAME_LEN {
                *name = name.chars().take(crate::config::DEVICE_NAME_LEN).collect();
            }
        },
    );
}

/// Where else GStream connects, besides the server, with what is on right now.
fn others(ui: &mut Ui, cx: &mut Cx) {
    let state = |ui: &mut Ui, on: bool| {
        let (text, color) = if on {
            (tr("On"), theme::text())
        } else {
            (tr("Off"), theme::muted())
        };
        ui.label(RichText::new(text).font(semibold(13.5)).color(color));
    };
    let seerr = !cx.cfg.requests.address(&cx.me.id).is_empty();
    row(
        ui,
        "Seerr",
        tr(
            "Requests and who asked for what. GStream looks for it beside your server and connects it with your Jellyfin account, unless you disconnected it.",
        ),
        |ui| state(ui, seerr),
    );
    let catalogue = cx.cfg.requests.popular || cx.cfg.discovery.search_outside;
    row(
        ui,
        tr("Stremio's public catalogue"),
        tr(
            "Popular titles while there is no Seerr, and searches if you allow that. It sees your IP address, nothing about you.",
        ),
        |ui| {
            if pill(ui, icon::SLIDERS_HORIZONTAL, tr("Choose"), false).clicked() {
                cx.act(Action::Go(crate::cx::Route::Discovery));
            }
            state(ui, catalogue);
        },
    );
    row(
        ui,
        tr("Posters of titles you don't have"),
        tr(
            "Loaded from image.tmdb.org or Stremio when such titles are on screen. Nothing of yours is sent along.",
        ),
        |ui| {
            symbol::alone(ui, icon::IMAGE, regular(22.0), theme::muted());
        },
    );
}

impl Data {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, decoder: Option<&str>) {
        if self.usage.is_idle() {
            self.usage = off_thread(cx, local::usage);
        }
        self.usage.poll();
        let used = self.usage.ready().copied();
        let size = |f: fn(Usage) -> u64| used.map_or("…".into(), |u| bytes(f(u)));

        heading(ui, tr("Stored on this PC"));
        let limits = [
            (tr("Off"), 0),
            ("100 MB", 100),
            ("200 MB", 200),
            ("400 MB", 400),
            ("1 GB", 1024),
        ];
        let before = cx.cfg.artwork_mb;
        row(
            ui,
            &tr_with("Artwork  ·  {size}", &[("size", &(size(|u| u.artwork)))]),
            tr(
                "Posters and backdrops, so pages open instantly. Videos and music are never stored.",
            ),
            |ui| {
                if pill(ui, icon::TRASH, tr("Clear"), false).clicked() {
                    cx.images.clear_disk();
                    self.usage = Load::Idle;
                    cx.act(Action::Toast(tr("Artwork cleared").into()));
                }
            },
        );
        select(ui, tr("Artwork limit"), "", &mut cx.cfg.artwork_mb, &limits);
        if cx.cfg.artwork_mb != before {
            cx.images.set_limit(cx.cfg.artwork_mb);
            self.usage = Load::Idle;
        }
        row(
            ui,
            &tr_with("Log  ·  {size}", &[("size", &(size(|u| u.log)))]),
            tr(
                "Errors of the current session. Starts empty every time, without addresses or tokens.",
            ),
            |ui| {
                if pill(ui, icon::TRASH, tr("Clear"), false).clicked() {
                    local::clear_log();
                    self.usage = Load::Idle;
                    cx.act(Action::Toast(tr("Log cleared").into()));
                }
            },
        );
        if used.is_some_and(|u| u.tor > 0) {
            row(
                ui,
                &tr_with("Tor  ·  {size}", &[("size", &(size(|u| u.tor)))]),
                tr("Its list of relays, so it starts faster. Nothing about you or your server."),
                |ui| {
                    // In use otherwise.
                    let off = crate::tor::status() == gstream_tor::Status::Off;
                    if off && pill(ui, icon::TRASH, tr("Clear"), false).clicked() {
                        let _ = std::fs::remove_dir_all(crate::config::tor_dir());
                        self.usage = Load::Idle;
                    }
                },
            );
        }
        row(
            ui,
            &tr_with("Settings  ·  {size}", &[("size", &(size(|u| u.settings)))]),
            tr("Your choices in this app and the list of accounts. A reset keeps the accounts."),
            |ui| {
                if pill(ui, icon::ARROW_COUNTER_CLOCKWISE, tr("Reset"), false).clicked() {
                    cx.cfg.reset_choices();
                    cx.images.set_limit(cx.cfg.artwork_mb);
                    self.usage = Load::Idle;
                    cx.act(Action::Toast(
                        tr("Settings are back to their defaults").into(),
                    ));
                }
            },
        );
        let n = cx.cfg.accounts.len();
        row(
            ui,
            &tr_count("Sign-ins  ·  {n} account", "Sign-ins  ·  {n} accounts", n),
            tr(
                "Encrypted by the Windows Credential Manager. Passwords are never stored. Sign out in Account to remove one.",
            ),
            |_| {},
        );

        row(
            ui,
            tr("Export settings"),
            tr("A file in Downloads with your choices. No accounts, keys or tokens."),
            |ui| {
                if pill(ui, icon::DOWNLOAD_SIMPLE, tr("Export"), false).clicked() {
                    cx.act(Action::Toast(match local::save_settings(cx.cfg) {
                        Ok(_) => tr("Settings saved to Downloads").into(),
                        Err(e) => tr_with("Could not save the file: {e}", &[("e", &e)]),
                    }));
                }
            },
        );

        heading(ui, tr("Help with problems"));
        let busy = self.report.is_pending();
        row(
            ui,
            tr("Diagnostic report"),
            tr(
                "Version, hardware, settings and the log, with names, addresses and ids removed. You see it before you share it.",
            ),
            |ui| {
                let label = if busy {
                    tr("Creating…")
                } else {
                    tr("Create")
                };
                if busy_pill(ui, icon::FILE_TEXT, label, false, busy).clicked() && !busy {
                    let (cfg, d) = (cx.cfg.clone(), decoder.map(str::to_owned));
                    self.report = off_thread(cx, move || local::report(&cfg, d.as_deref()));
                }
            },
        );
        if let Some(Ok(text)) = self.report.take() {
            cx.act(Action::Dialog(Dialog::Report(text)));
        }

        heading(ui, tr("Remove"));
        let copy = Copy::detect();
        for (kind, hint) in [
            (
                Erase::Data,
                tr("GStream stays installed and starts like new. Your server keeps everything."),
            ),
            (
                Erase::App,
                tr("Settings and sign-ins stay for the next installation."),
            ),
            (
                Erase::Everything,
                tr("GStream and everything it has stored on this PC."),
            ),
        ] {
            // Android removes apps itself.
            if cfg!(target_os = "android") && kind != Erase::Data {
                continue;
            }
            row(ui, title(kind), hint, |ui| {
                let possible = kind == Erase::Data || copy != Copy::Unknown;
                ui.add_enabled_ui(possible, |ui| {
                    let r = pill(ui, icon::TRASH, verb(kind), false);
                    if r.clicked() {
                        cx.act(Action::Dialog(Dialog::Erase(kind)));
                    }
                    r.on_disabled_hover_text(tr("This is a development build."));
                });
            });
        }
    }
}

pub fn title(kind: Erase) -> &'static str {
    match kind {
        Erase::Data => tr("Clear app data only"),
        Erase::App => tr("Remove app only"),
        Erase::Everything => tr("Complete uninstall"),
    }
}

fn verb(kind: Erase) -> &'static str {
    match kind {
        Erase::Data => tr("Clear data"),
        Erase::App => tr("Remove app"),
        Erase::Everything => tr("Uninstall"),
    }
}

/// Says exactly what goes and what stays before anything happens. `sure` is the checkbox.
/// Returns true once confirmed.
pub fn confirm(ui: &mut Ui, cx: &mut Cx, kind: Erase, sure: &mut bool) -> bool {
    let n = cx.cfg.accounts.len();
    let signs = tr_count("{n} saved sign-in", "{n} saved sign-ins", n);
    let app = tr("The app, its shortcuts and its entry in Windows");
    let portable = matches!(Copy::detect(), Copy::Portable(_));
    let app = if portable {
        tr("The app's files in its folder")
    } else {
        app
    };
    let (gone, kept): (Vec<&str>, Vec<&str>) = match kind {
        Erase::Data => (
            vec![&signs, tr("All settings"), tr("Artwork cache and log")],
            vec![tr("The app"), tr("Everything on your server")],
        ),
        Erase::App => (
            vec![app],
            vec![
                &signs,
                tr("Settings and cache"),
                tr("Everything on your server"),
            ],
        ),
        Erase::Everything => (
            vec![app, &signs, tr("All settings"), tr("Artwork cache and log")],
            vec![tr("Everything on your server")],
        ),
    };
    ui.spacing_mut().item_spacing.y = 6.0;
    for (name, list, glyph, color) in [
        (tr("Will be deleted"), gone, icon::TRASH, theme::red()),
        (tr("Stays"), kept, icon::CHECK, theme::green()),
    ] {
        ui.label(
            RichText::new(name)
                .font(semibold(13.0))
                .color(theme::muted()),
        );
        for text in list {
            ui.horizontal(|ui| {
                symbol::label(ui, glyph, regular(15.0), color, regular(14.0));
                w::wrapped(ui, text, regular(14.0), theme::text());
            });
        }
        ui.add_space(6.0);
    }
    if kind != Erase::Data {
        let text = tr("GStream closes and Windows finishes the removal.");
        w::wrapped(ui, text, regular(12.5), theme::muted());
    }
    let needs_check = kind != Erase::App;
    if needs_check {
        ui.horizontal(|ui| {
            let label = tr("I understand that this can't be undone");
            toggle(ui, sure, label);
            ui.label(RichText::new(label).size(13.5));
        });
    }
    ui.add_space(4.0);
    let ready = *sure || !needs_check;
    ui.add_enabled_ui(ready, |ui| w::danger(ui, icon::TRASH, verb(kind)).clicked())
        .inner
}

/// The finished report, to read before sharing it.
pub fn report(ui: &mut Ui, cx: &mut Cx, text: &str) {
    let height = (ui.ctx().content_rect().height() - 260.0).clamp(140.0, 460.0);
    egui::Frame::NONE
        .fill(theme::raised())
        .corner_radius(14.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    ui.set_min_size(vec2(ui.available_width(), 0.0));
                    w::wrapped(ui, text, regular(12.0), theme::text());
                });
        });
    ui.horizontal(|ui| {
        if pill(ui, icon::DOWNLOAD_SIMPLE, tr("Save to Downloads"), true).clicked() {
            cx.act(Action::Toast(match local::save_report(text) {
                Ok(_) => tr("Report saved").into(),
                Err(e) => tr_with("Could not save the report: {e}", &[("e", &e)]),
            }));
        }
        if pill(ui, icon::COPY, tr("Copy"), false).clicked() {
            ui.ctx().copy_text(text.to_owned());
            cx.act(Action::Toast(tr("Report copied").into()));
        }
    });
}
