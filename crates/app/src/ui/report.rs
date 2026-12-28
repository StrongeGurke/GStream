//! “Report a problem”: writes the message, shows all of it, and only then hands it to the way the
//! person picks. GStream sends nothing itself, it opens a page or a mail program.

use eframe::egui::{self, RichText, Ui, vec2};
use egui_phosphor::regular as icon;

use super::widgets::{self as w, pill};
use crate::cx::{Action, Cx};
use crate::i18n::{tr, tr_with};
use crate::local;
use crate::task::Load;
use crate::theme::{self, regular, semibold};

pub const GITHUB: &str = "https://github.com/StrongeGurke/GStream/issues/new";
pub const TELEGRAM: &str = "https://t.me/anotrust";
pub const SIGNAL: &str =
    "https://signal.me/#eu/wTbg9kuG8LaIPXOIchxauLNjj72vNDCUGQ3-7no9_ZQh3BrgK_NOuq6ieJ-ZVrrc";
pub const MAIL: &str = "contact@strongegurke.de";

/// Longer addresses get cut off or refused.
const LONGEST_WEB: usize = 7000;
const LONGEST_MAIL: usize = 1900;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    Streaming,
    Buttons,
    Crash,
    Updates,
    #[default]
    Other,
}

impl Category {
    const ALL: [Self; 5] = [
        Self::Streaming,
        Self::Buttons,
        Self::Crash,
        Self::Updates,
        Self::Other,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Streaming => tr("Playback or streaming"),
            Self::Buttons => tr("Button or screen"),
            Self::Crash => tr("Crash"),
            Self::Updates => tr("Updates"),
            Self::Other => tr("Something else"),
        }
    }

    /// As the issue form on GitHub calls it. Stays English.
    pub fn name(self) -> &'static str {
        match self {
            Self::Streaming => "Playback or streaming",
            Self::Buttons => "Button or screen",
            Self::Crash => "Crash",
            Self::Updates => "Updates",
            Self::Other => "Something else",
        }
    }
}

#[derive(Default)]
pub struct Form {
    category: Category,
    text: String,
    attach: bool,
    diagnostics: Load<String>,
    report: Option<String>,
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn title(category: Category) -> String {
    format!("[{}] ", category.name())
}

/// Everything that leaves this PC, as one text.
fn message(category: Category, text: &str, diagnostics: Option<&str>) -> String {
    let mut out = format!(
        "GStream {}\nCategory: {}\n\n{}\n",
        env!("CARGO_PKG_VERSION"),
        category.name(),
        text.trim()
    );
    if let Some(d) = diagnostics {
        out = format!("{out}\n--- Diagnostics ---\n{d}");
    }
    out
}

/// The new issue with the fields filled in. Without the diagnostics if they make it too long.
fn issue(category: Category, text: &str, diagnostics: Option<&str>) -> (String, bool) {
    let base = format!(
        "{GITHUB}?template=problem.yml&title={}&category={}&version={}&what={}",
        encode(&title(category)),
        encode(category.name()),
        encode(env!("CARGO_PKG_VERSION")),
        encode(text.trim()),
    );
    let Some(d) = diagnostics else {
        return (base, true);
    };
    let full = format!("{base}&diagnostics={}", encode(d));
    if full.len() <= LONGEST_WEB {
        (full, true)
    } else {
        (base, false)
    }
}

fn mail(category: Category, message: &str) -> (String, bool) {
    let to = |body: &str| {
        format!(
            "mailto:{MAIL}?subject={}&body={}",
            encode(&format!("GStream: {}", category.name())),
            encode(body)
        )
    };
    let full = to(message);
    if full.len() <= LONGEST_MAIL {
        (full, true)
    } else {
        (to("Paste the report here (Ctrl+V)."), false)
    }
}

impl Form {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some(answer) = self.diagnostics.take() {
            self.report = answer.ok();
        }
        ui.horizontal_wrapped(|ui| {
            for c in Category::ALL {
                if w::chip(ui, c.label(), self.category == c).clicked() {
                    self.category = c;
                }
            }
        });
        ui.add_space(4.0);
        ui.label(RichText::new(tr("What happened?")).font(semibold(14.0)));
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .desired_width(f32::INFINITY)
                .desired_rows(4)
                .char_limit(3000)
                .hint_text(tr("What did you do, and what did you expect?")),
        );
        ui.horizontal(|ui| {
            let label = tr("Attach diagnostic information");
            w::toggle(ui, &mut self.attach, label);
            ui.label(label);
        });
        if self.attach && self.report.is_none() && self.diagnostics.is_idle() {
            let cfg = cx.cfg.clone();
            self.diagnostics = cx.rt.load(async move {
                tokio::task::spawn_blocking(move || local::report(&cfg, None))
                    .await
                    .map_err(|_| gstream_api::Error::Playback(tr("That didn't work.").into()))
            });
        }
        let waiting = self.attach && self.report.is_none();
        let diagnostics = self.report.clone().filter(|_| self.attach);
        let message = message(self.category, &self.text, diagnostics.as_deref());
        w::wrapped(
            ui,
            tr("This is everything that would be shared. Read it first."),
            regular(12.5),
            theme::muted(),
        );
        egui::Frame::NONE
            .fill(theme::raised())
            .corner_radius(14.0)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(170.0)
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(ui.available_width(), 0.0));
                        w::wrapped_plain(ui, &message, regular(12.0), theme::text());
                    });
            });
        let ready = !self.text.trim().is_empty() && !waiting;
        ui.add_enabled_ui(ready, |ui| {
            ui.horizontal_wrapped(|ui| {
                if pill(ui, icon::GITHUB_LOGO, tr("Open a GitHub issue"), true).clicked() {
                    let (url, all) = issue(self.category, &self.text, diagnostics.as_deref());
                    if !all {
                        ui.ctx().copy_text(diagnostics.clone().unwrap_or_default());
                        cx.act(Action::Toast(
                            tr("The diagnostics are copied. Paste them into the issue.").into(),
                        ));
                    }
                    cx.act(Action::OpenUrl(url));
                }
                for (glyph, name, url) in [
                    (icon::TELEGRAM_LOGO, "Telegram", TELEGRAM),
                    (icon::CHAT_CIRCLE, "Signal", SIGNAL),
                ] {
                    if pill(ui, glyph, name, false).clicked() {
                        ui.ctx().copy_text(message.clone());
                        cx.act(Action::Toast(tr_with(
                            "Report copied. Paste it into {app}.",
                            &[("app", &name)],
                        )));
                        cx.act(Action::OpenUrl(url.into()));
                    }
                }
                if pill(ui, icon::ENVELOPE, tr("Email"), false).clicked() {
                    let (url, all) = mail(self.category, &message);
                    if !all {
                        ui.ctx().copy_text(message.clone());
                        cx.act(Action::Toast(
                            tr("Report copied. Paste it into the mail.").into(),
                        ));
                    }
                    cx.act(Action::OpenUrl(url));
                }
                if pill(ui, icon::COPY, tr("Copy"), false).clicked() {
                    ui.ctx().copy_text(message.clone());
                    cx.act(Action::Toast(tr("Report copied").into()));
                }
            });
        });
        w::wrapped(
            ui,
            tr(
                "GitHub issues are public. For a security problem, use the private way in SECURITY.md.",
            ),
            regular(12.0),
            theme::faint(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_reports_are_not_squeezed_into_addresses() {
        let long = "x".repeat(20_000);
        let (url, all) = issue(Category::Crash, "it broke & more", Some(&long));
        assert!(!all && url.len() < LONGEST_WEB);
        assert!(url.starts_with(GITHUB) && url.contains("it%20broke%20%26%20more"));
        let (url, all) = mail(Category::Crash, &long);
        assert!(!all && url.len() < LONGEST_MAIL);
        assert!(url.starts_with("mailto:contact@strongegurke.de?"));
    }

    #[test]
    fn diagnostics_are_only_there_if_attached() {
        assert!(!message(Category::Other, "t", None).contains("Diagnostics"));
        assert!(!issue(Category::Other, "t", None).0.contains("diagnostics="));
        assert!(message(Category::Other, "t", Some("D")).ends_with("D"));
    }
}
