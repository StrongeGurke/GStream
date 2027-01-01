use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gstream_player::{HwDecoder, Quality, Upscaler};

use super::analyzer::Analyzer;
use super::equalizer;
use super::finder::{Finder, mark_place};
use super::hardware::Optimizer;
use super::motion;
use super::privacy::{self, Data};
use super::video::qualities;
use super::widgets::{self as w, chip, page_title, pill, toggle};
use crate::config::{Config, SkipMode};
use crate::cx::{Action, Cx, Dialog};
use crate::i18n::{self, Language, mark, tr, tr_with};
use crate::source::Sharpest;
use crate::task::Load;
use crate::theme::Theme;
use crate::theme::{self, regular, semibold};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Playback,
    Server,
    Video,
    Audio,
    Subtitles,
    Interface,
    Desktop,
    Companion,
    Discovery,
    Requests,
    Account,
    Privacy,
    Security,
    Tor,
    Discord,
    Trakt,
    Data,
    Updates,
    About,
}

impl Section {
    pub const ALL: [Self; 19] = [
        Self::Playback,
        Self::Server,
        Self::Video,
        Self::Audio,
        Self::Subtitles,
        Self::Interface,
        Self::Desktop,
        Self::Companion,
        Self::Discovery,
        Self::Requests,
        Self::Account,
        Self::Privacy,
        Self::Security,
        Self::Tor,
        Self::Discord,
        Self::Trakt,
        Self::Data,
        Self::Updates,
        Self::About,
    ];

    /// In English.
    pub fn label(self) -> &'static str {
        match self {
            Self::Playback => mark("Playback"),
            Self::Server => mark("Server"),
            Self::Video => mark("Video & GPU"),
            Self::Audio => mark("Audio"),
            Self::Subtitles => mark("Subtitles"),
            Self::Interface => mark("Interface"),
            Self::Desktop => "Windows",
            Self::Companion => mark("Pet Studio"),
            Self::Discovery => mark("Discovery"),
            Self::Requests => mark("Requests"),
            Self::Account => mark("Account"),
            Self::Privacy => mark("Privacy"),
            Self::Security => mark("Security"),
            Self::Tor => "Tor",
            Self::Discord => "Discord",
            Self::Trakt => "Trakt",
            Self::Data => mark("Data"),
            Self::Updates => mark("Updates"),
            Self::About => mark("About"),
        }
    }

    pub fn name(self) -> &'static str {
        tr(self.label())
    }

    /// Android has no taskbar, controllers are keys there, Discord takes no status from other apps
    /// and the store that installed GStream updates it.
    pub fn available(self) -> bool {
        !(cfg!(target_os = "android")
            && matches!(self, Self::Desktop | Self::Discord | Self::Updates))
    }
}

#[derive(Default)]
pub struct Settings {
    section: Section,
    pub finder: Finder,
    companion: super::studio::Page,
    taste: super::taste::Page,
    requests: super::requests::Page,
    security: super::security::Page,
    optimizer: Optimizer,
    analyzer: Analyzer,
    data: Data,
    /// Name and description of the sound outputs.
    outputs: Load<Vec<(String, String)>>,
    profile: super::profile::Profile,
    trakt: super::trakt::Trakt,
}

/// What `Quality: Automatic` means on this machine.
pub fn auto_quality(cx_gpus: &[crate::cx::Gpu]) -> Quality {
    match cx_gpus.iter().find(|g| g.active).or(cx_gpus.first()) {
        Some(_) => Quality::Balanced,
        None => Quality::Fast,
    }
}

impl Settings {
    /// Opens at the server section and starts the check.
    pub fn analyzer() -> Self {
        Self {
            section: Section::Server,
            analyzer: Analyzer::starting(),
            ..Self::default()
        }
    }

    pub fn tor() -> Self {
        Self {
            section: Section::Tor,
            ..Self::default()
        }
    }

    pub fn discord() -> Self {
        Self {
            section: Section::Discord,
            ..Self::default()
        }
    }

    pub fn companion() -> Self {
        Self {
            section: Section::Companion,
            ..Self::default()
        }
    }

    pub fn discovery() -> Self {
        Self {
            section: Section::Discovery,
            ..Self::default()
        }
    }

    pub fn requests() -> Self {
        Self {
            section: Section::Requests,
            ..Self::default()
        }
    }

    pub fn updates() -> Self {
        Self {
            section: Section::Updates,
            ..Self::default()
        }
    }

    /// The title and the search, side by side where there is room.
    fn head(&mut self, ui: &mut Ui) {
        const FIELD: f32 = 320.0;
        let width = ui.available_width();
        if width < 2.0 * FIELD {
            page_title(ui, tr("Settings"));
            self.finder.field(ui, width);
            ui.add_space(4.0);
            return;
        }
        ui.horizontal(|ui| {
            page_title(ui, tr("Settings"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.finder.field(ui, FIELD);
            });
        });
    }

    /// `decoder` describes what the last video used.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, decoder: Option<&str>) {
        let before = cx.cfg.clone();
        w::page(ui, "settings", |ui| {
            self.head(ui);
            let before = self.section;
            let tabs: Vec<_> = Section::ALL
                .into_iter()
                .filter(|s| s.available())
                .map(|s| (s, s.name()))
                .collect();
            motion::tabs(ui, "settings", &mut self.section, &tabs);
            ui.set_max_width(ui.available_width().min(860.0));
            if self.section != before {
                self.finder = Finder::default();
            }
            if self.finder.is_open() {
                ui.add_space(8.0);
                match self.finder.results(ui) {
                    Some(section) => self.section = section,
                    None => return,
                }
            }
            // New content comes from the side its tab is on.
            let side = if self.section as u8 >= before as u8 {
                1.0
            } else {
                -1.0
            };
            let shift: f32 = ui.data_mut(|d| {
                let shift = d.get_temp_mut_or(egui::Id::unique("settings-side"), side);
                if self.section != before {
                    *shift = side;
                }
                *shift
            });
            ui.add_space(14.0);
            motion::fresh(
                ui,
                "settings",
                self.section as u8,
                egui::vec2(shift * 26.0, 0.0),
                |ui| match self.section {
                    Section::Playback => playback(ui, cx),
                    Section::Server => self.analyzer.show(ui, cx),
                    Section::Video => {
                        self.optimizer.show(ui, cx.rt, cx.cfg);
                        video(ui, cx, decoder);
                    }
                    Section::Audio => audio(ui, cx, &mut self.outputs),
                    Section::Subtitles => subtitles(ui, cx),
                    Section::Interface => interface(ui, cx),
                    Section::Desktop => super::desktop::settings(ui, cx),
                    Section::Companion => self.companion.show(ui, cx),
                    Section::Discovery => self.taste.show(ui, cx),
                    Section::Requests => self.requests.show(ui, cx),
                    Section::Account => {
                        self.profile.show(ui, cx);
                        account(ui, cx);
                    }
                    Section::Privacy => privacy::privacy(ui, cx),
                    Section::Security => self.security.show(ui, cx),
                    Section::Tor => super::tor::settings(ui, cx),
                    Section::Discord => super::discord::settings(ui, cx),
                    Section::Trakt => self.trakt.show(ui, cx),
                    Section::Data => self.data.show(ui, cx, decoder),
                    Section::Updates => super::update::settings(ui, cx),
                    Section::About => about(ui, cx),
                },
            );
        });
        if *cx.cfg != before {
            cx.act(Action::ApplyPlayer);
        }
    }
}

/// Narrower than this only happens on phones.
const NARROW: f32 = 440.0;

/// A labelled row with its control on the right.
pub fn row(ui: &mut Ui, title: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::NONE
        .fill(theme::surface())
        .corner_radius(18.0)
        .inner_margin(egui::Margin::symmetric(20, 10))
        .show(ui, |ui| {
            // Measured first, so that text of any length is centered next to its control.
            let width = ui.available_width();
            // On a phone, text takes what the control left last time, and a wide control goes
            // below the text.
            let id = ui.scope_id().with(("row", title));
            let narrow = super::phone(width, NARROW);
            let taken = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(60.0);
            let below = narrow && width - taken - 12.0 < NARROW / 2.5;
            let text_width = match (narrow, below) {
                (false, _) => width * 0.62,
                (true, false) => width - taken - 12.0,
                (true, true) => width,
            };
            let measure = |text: &str, font| {
                w::layout(
                    ui.painter(),
                    text,
                    font,
                    theme::text(),
                    text_width,
                    usize::MAX,
                )
                .size()
                .y
            };
            let gap = 3.0;
            let mut text = measure(title, semibold(14.5));
            if !hint.is_empty() {
                text += gap;
                match crate::stupid::explain(hint) {
                    Some(silly) => {
                        text += measure(&silly.text, regular(12.5));
                        if w::plain_shown(ui.ctx(), hint, &silly) {
                            text += gap + measure(hint, regular(12.5));
                        }
                    }
                    None => text += measure(hint, regular(12.5)),
                }
            }
            let size = egui::vec2(width, text.max(42.0));
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let second = below.then(|| {
                ui.allocate_exact_size(egui::vec2(width, 42.0), egui::Sense::hover())
                    .0
            });
            let at = egui::pos2(rect.left(), rect.center().y - text / 2.0);
            let left = egui::Rect::from_min_size(at, egui::vec2(text_width, text));
            let mut labels = ui.new_child(egui::UiBuilder::new().max_rect(left));
            labels.spacing_mut().item_spacing.y = gap;
            w::wrapped(&mut labels, title, semibold(14.5), theme::text());
            if !hint.is_empty() {
                w::wrapped(&mut labels, hint, regular(12.5), theme::muted());
            }
            let right = second.unwrap_or_else(|| rect.with_min_x(left.right()));
            let center = egui::Layout::right_to_left(egui::Align::Center);
            let mut side = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(center));
            control(&mut side);
            if narrow {
                let used = side.min_rect().width();
                if (used - taken).abs() > 0.5 {
                    ui.data_mut(|d| d.insert_temp(id, used));
                    ui.ctx().request_repaint();
                }
            }
        });
    mark_place(ui, title, frame.response.rect);
}

/// Above the settings of one kind.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    let r = ui.label(RichText::new(text).font(semibold(16.0)));
    mark_place(ui, text, r.rect.expand2(egui::vec2(10.0, 4.0)));
}

pub fn switch(ui: &mut Ui, title: &str, hint: &str, value: &mut bool) {
    row(ui, title, hint, |ui| {
        toggle(ui, value, title);
    });
}

pub fn select<T: PartialEq + Copy>(
    ui: &mut Ui,
    title: &str,
    hint: &str,
    value: &mut T,
    options: &[(&str, T)],
) {
    row(ui, title, hint, |ui| {
        let current = options
            .iter()
            .find(|(_, v)| v == value)
            .map_or(tr("Custom"), |(n, _)| tr(n));
        let r = w::chip_with(ui, "", current, icon::CARET_DOWN, false);
        let long = options.len() > w::LONG_LIST;
        if r.clicked() {
            w::new_search(ui.ctx(), title);
        }
        let mut menu = super::motion::menu(&r);
        if long {
            menu = menu.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        }
        menu.show(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut entries = |ui: &mut Ui, typed: &str| {
                for (name, v) in options {
                    // Found by the name shown, and by the English one.
                    let hit = w::matches(tr(name), typed) || w::matches(name, typed);
                    if hit && w::choice(ui, "", tr(name), v == value) {
                        *value = *v;
                    }
                }
            };
            if long {
                w::search_list(ui, title, entries);
            } else {
                entries(ui, "");
            }
        });
    });
}

fn playback(ui: &mut Ui, cx: &mut Cx) {
    let converts = cx.me.policy.enable_video_playback_transcoding;
    let cfg = &mut *cx.cfg;
    if converts || cfg.max_bitrate.is_some() {
        select(
            ui,
            tr("Streaming quality"),
            tr(
                "“Original” plays files untouched and decodes them on this PC. Lower limits ask the server to convert.",
            ),
            &mut cfg.max_bitrate,
            qualities(),
        );
    } else {
        row(
            ui,
            tr("Streaming quality"),
            tr(
                "This server doesn't convert video for your account, so everything plays untouched and is decoded on this PC.",
            ),
            |ui| {
                ui.label(egui::RichText::new(tr("Original")).color(theme::muted()));
            },
        );
    }
    let choosing = &mut cfg.choosing;
    switch(
        ui,
        tr("Choose the best version"),
        tr(
            "When a title has several files, GStream compares them with your screen, graphics card, languages and connection. The menu of the player says why, and you can always pick another one.",
        ),
        &mut choosing.automatic,
    );
    if choosing.automatic {
        select(
            ui,
            tr("Sharpest picture"),
            "",
            &mut choosing.sharpest,
            &[
                (tr("Like the screen"), Sharpest::Screen),
                (tr("As sharp as possible"), Sharpest::Any),
                ("4K", Sharpest::Uhd),
                ("1080p", Sharpest::FullHd),
                ("720p", Sharpest::Hd),
            ],
        );
        switch(
            ui,
            tr("Prefer small files"),
            tr("Among versions that suit equally well. For slow or metered connections."),
            &mut choosing.small,
        );
    }
    if converts {
        switch(
            ui,
            tr("Allow HEVC when converting"),
            tr("Better picture at the same bitrate, if the server can encode it."),
            &mut cfg.allow_hevc,
        );
    }
    switch(
        ui,
        tr("Play next episode automatically"),
        "",
        &mut cfg.autoplay_next,
    );
    if cfg.autoplay_next {
        switch(
            ui,
            tr("Ask whether you are still watching"),
            tr("After three episodes without any input, the next one starts paused."),
            &mut cfg.ask_still_watching,
        );
    }
    let modes = SKIP_MODES;
    select(
        ui,
        tr("Intros, recaps and ads"),
        tr("Needs media segments on the server."),
        &mut cfg.skip_intro,
        &modes,
    );
    select(
        ui,
        tr("Credits and previews"),
        "",
        &mut cfg.skip_outro,
        &modes,
    );
    let steps = [
        ("5 s", 5),
        ("10 s", 10),
        ("15 s", 15),
        ("30 s", 30),
        ("60 s", 60),
    ];
    select(ui, tr("Skip back"), "", &mut cfg.skip_back, &steps);
    select(ui, tr("Skip forward"), "", &mut cfg.skip_forward, &steps);
    let sizes = [
        ("64 MB", 64),
        ("128 MB", 128),
        ("256 MB", 256),
        ("512 MB", 512),
        ("1 GB", 1024),
    ];
    select(
        ui,
        tr("Stream buffer"),
        tr("Kept in memory only. More helps on unstable connections."),
        &mut cfg.player.cache_mb,
        &sizes,
    );
    switch(
        ui,
        tr("Start videos in full screen"),
        "",
        &mut cfg.start_fullscreen,
    );
}

/// PCI vendor numbers.
const NVIDIA: u32 = 0x10DE;
const INTEL: u32 = 0x8086;

fn video(ui: &mut Ui, cx: &mut Cx, decoder: Option<&str>) {
    let auto = auto_quality(cx.gpus);
    let gpus = cx.gpus;
    let cfg = &mut *cx.cfg;
    let mut decoders = vec![
        (tr("Automatic"), HwDecoder::Auto),
        ("D3D11VA", HwDecoder::D3d11va),
        ("NVDEC (NVIDIA)", HwDecoder::Nvdec),
        ("Vulkan Video", HwDecoder::Vulkan),
        (tr("Compatible (copy)"), HwDecoder::Copy),
        (tr("Software (CPU)"), HwDecoder::Software),
    ];
    let nvidia = gpus.iter().any(|g| g.vendor == NVIDIA);
    // Offered elsewhere only to those who already have it set, e.g. after changing the card.
    decoders.retain(|(_, d)| nvidia || *d != HwDecoder::Nvdec || cfg.player.decoder == *d);
    if cfg!(target_os = "android") {
        // MediaCodec is the only way there, with or without a copy.
        decoders
            .retain(|(_, d)| matches!(d, HwDecoder::Auto | HwDecoder::Copy | HwDecoder::Software));
    }
    let automatic = if cfg!(target_os = "android") {
        tr(
            "Automatic uses the device's decoder through MediaCodec and falls back to the CPU for formats it can't decode.",
        )
    } else {
        tr(
            "Automatic uses D3D11VA, which is zero-copy on NVIDIA, AMD and Intel, and falls back to the CPU for formats the GPU can't decode.",
        )
    };
    select(
        ui,
        tr("Hardware decoding"),
        automatic,
        &mut cfg.player.decoder,
        &decoders,
    );
    let used = decoder.unwrap_or(tr("Play a video to see which decoder it really uses."));
    row(ui, tr("Last used decoder"), used, |_| {});
    let auto_name = match auto {
        Quality::High => tr("Automatic (High)"),
        Quality::Balanced => tr("Automatic (Balanced)"),
        Quality::Fast => tr("Automatic (Fast)"),
    };
    select(
        ui,
        tr("Rendering quality"),
        tr("Scaling, debanding and tone mapping. Automatic picks what suits your GPU."),
        &mut cfg.quality,
        &[
            (auto_name, None),
            (tr("Fast"), Some(Quality::Fast)),
            (tr("Balanced"), Some(Quality::Balanced)),
            (tr("High"), Some(Quality::High)),
        ],
    );
    let mut options = vec![(tr("Off"), Upscaler::Off)];
    if nvidia {
        options.push(("NVIDIA RTX Video", Upscaler::Nvidia));
    }
    if gpus.iter().any(|g| g.vendor == INTEL) {
        options.push(("Intel Super Resolution", Upscaler::Intel));
    }
    if options.len() > 1 {
        select(
            ui,
            tr("AI upscaling"),
            tr(
                "Sharpens low-resolution video in the graphics driver. Also has to be enabled in the driver's own settings.",
            ),
            &mut cfg.player.upscaler,
            &options,
        );
    }
    if gpus.len() > 1 {
        row(
            ui,
            tr("Graphics card"),
            tr("Decodes and renders video. Applies to the next video."),
            |ui| {
                let current = if cfg.player.adapter.is_empty() {
                    tr("System default")
                } else {
                    &cfg.player.adapter
                };
                let r = w::chip_with(ui, "", current, icon::CARET_DOWN, false);
                super::motion::menu(&r).show(|ui| {
                    if w::choice(ui, "", tr("System default"), cfg.player.adapter.is_empty()) {
                        cfg.player.adapter.clear();
                    }
                    for g in gpus {
                        if w::choice(ui, "", &g.name, cfg.player.adapter == g.name) {
                            cfg.player.adapter.clone_from(&g.name);
                        }
                    }
                });
            },
        );
    }
    // mpv's render API, which draws the video on Android, can do neither of the two.
    if cfg!(target_os = "android") {
        return;
    }
    switch(
        ui,
        tr("HDR output"),
        tr(
            "Uses HDR on displays that have it switched on in Windows. Otherwise HDR is tone mapped.",
        ),
        &mut cfg.player.hdr,
    );
    switch(
        ui,
        tr("Smooth motion"),
        tr("Matches video to the display's refresh rate. Costs some GPU power."),
        &mut cfg.player.smooth_motion,
    );
}

pub const LANGUAGES: [(&str, &str); 25] = [
    (mark("Any"), ""),
    (mark("Arabic"), "ara"),
    (mark("Chinese"), "chi"),
    (mark("Czech"), "cze"),
    (mark("Danish"), "dan"),
    (mark("Dutch"), "dut"),
    (mark("English"), "eng"),
    (mark("Finnish"), "fin"),
    (mark("French"), "fre"),
    (mark("German"), "ger"),
    (mark("Greek"), "gre"),
    (mark("Hindi"), "hin"),
    (mark("Hungarian"), "hun"),
    (mark("Italian"), "ita"),
    (mark("Japanese"), "jpn"),
    (mark("Korean"), "kor"),
    (mark("Norwegian"), "nor"),
    (mark("Polish"), "pol"),
    (mark("Portuguese"), "por"),
    (mark("Romanian"), "rum"),
    (mark("Russian"), "rus"),
    (mark("Spanish"), "spa"),
    (mark("Swedish"), "swe"),
    (mark("Turkish"), "tur"),
    (mark("Ukrainian"), "ukr"),
];

/// The name of a language by any of its codes.
pub fn language_name(code: &str) -> Option<&'static str> {
    LANGUAGES[1..]
        .iter()
        .find(|(_, c)| crate::source::same_language(c, code))
        .map(|(name, _)| tr(name))
}

/// A preference that lives in the user's Jellyfin profile. Returns the profile after a change.
pub fn preference(
    ui: &mut Ui,
    all: &serde_json::Map<String, serde_json::Value>,
    title: &str,
    hint: &str,
    key: &str,
    options: &[(&str, &'static str)],
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let text = all.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    // Values we don't offer show up as "Custom" and stay until something else is picked.
    let known = options.iter().map(|(_, v)| *v).find(|v| *v == text);
    let before = known.unwrap_or("?");
    let mut value = before;
    select(ui, title, hint, &mut value, options);
    (value != before).then(|| {
        let mut all = all.clone();
        all.insert(key.into(), value.into());
        all
    })
}

/// The language of subtitles, with "None" for no subtitles at all, which the server calls a mode.
pub fn subtitle_language(
    ui: &mut Ui,
    all: &serde_json::Map<String, serde_json::Value>,
    title: &str,
    hint: &str,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let get = |key| all.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    let never = get("SubtitleMode") == "None";
    let language = get("SubtitleLanguagePreference");
    let options: Vec<(&str, &str)> = std::iter::once((mark("None"), NO_SUBTITLES))
        .chain(LANGUAGES)
        .collect();
    let known = LANGUAGES.iter().map(|(_, v)| *v).find(|v| *v == language);
    let before = if never {
        NO_SUBTITLES
    } else {
        known.unwrap_or("?")
    };
    let mut value = before;
    select(ui, title, hint, &mut value, &options);
    (value != before).then(|| choose_subtitles(all.clone(), value))
}

const NO_SUBTITLES: &str = "none";

fn choose_subtitles(
    mut all: serde_json::Map<String, serde_json::Value>,
    value: &str,
) -> serde_json::Map<String, serde_json::Value> {
    if value == NO_SUBTITLES {
        all.insert("SubtitleMode".into(), "None".into());
    } else {
        all.insert("SubtitleLanguagePreference".into(), value.into());
        // Picking a language brings subtitles back.
        if all.get("SubtitleMode").and_then(|v| v.as_str()) == Some("None") {
            all.insert("SubtitleMode".into(), "Default".into());
        }
    }
    all
}

pub const SUBTITLE_MODES: [(&str, &str); 5] = [
    (mark("Default and forced tracks"), "Default"),
    (mark("When the audio is foreign"), "Smart"),
    (mark("Always"), "Always"),
    (mark("Only forced"), "OnlyForced"),
    (mark("Never"), "None"),
];

pub const SKIP_MODES: [(&str, SkipMode); 3] = [
    (mark("Off"), SkipMode::Off),
    (mark("Show button"), SkipMode::Button),
    (mark("Skip automatically"), SkipMode::Auto),
];

const PROFILE_HINT: &str =
    mark("Saved in your Jellyfin profile, so it also applies to your other devices.");

fn audio(ui: &mut Ui, cx: &mut Cx, outputs: &mut Load<Vec<(String, String)>>) {
    if outputs.is_idle() {
        *outputs = cx.rt.fetch(async {
            // Asks the engine every time, because headphones come and go.
            tokio::task::spawn_blocking(|| {
                gstream_player::Support::detect().map_or_else(Vec::new, |s| s.audio_devices)
            })
            .await
            .map_err(|_| gstream_api::Error::Timeout)
        });
    }
    outputs.poll();
    let p = &mut cx.cfg.player;
    let list = outputs.ready().map_or(&[][..], |l| l);
    let hint = tr("Applies at once. If the device is unplugged, choose another one here.");
    let default = if cfg!(target_os = "android") {
        tr("System default")
    } else {
        tr("Windows default")
    };
    row(ui, tr("Output"), hint, |ui| {
        let name = match list.iter().find(|(id, _)| *id == p.audio_device) {
            _ if p.audio_device == "auto" => default,
            Some((_, name)) => name,
            None if outputs.is_pending() => "…",
            None => tr("Not connected"),
        };
        let r = w::chip_with(ui, "", name, icon::CARET_DOWN, false);
        motion::menu(&r).width(340.0).show(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if w::choice(ui, "", default, p.audio_device == "auto") {
                p.audio_device = "auto".into();
            }
            for (id, name) in list.iter().filter(|(id, _)| id.starts_with("wasapi/")) {
                if w::choice(ui, "", name, p.audio_device == *id) {
                    p.audio_device.clone_from(id);
                }
            }
        });
    });
    if !cfg!(target_os = "android") {
        switch(
            ui,
            tr("Exclusive mode"),
            tr(
                "Bypasses the Windows mixer for bit-perfect sound. Other apps are silent meanwhile.",
            ),
            &mut p.exclusive,
        );
    }
    if let Some(c) = preference(
        ui,
        &cx.me.configuration,
        tr("Preferred language"),
        tr(PROFILE_HINT),
        "AudioLanguagePreference",
        &LANGUAGES,
    ) {
        cx.act(Action::Configure(c));
    }
    let cfg = &mut *cx.cfg;
    switch(
        ui,
        tr("Bitstream passthrough"),
        tr(
            "Sends Dolby and DTS untouched to a receiver, including Atmos and DTS:X. Leave off for speakers and headphones.",
        ),
        &mut cfg.player.passthrough,
    );
    switch(ui, tr("Downmix to stereo"), "", &mut cfg.player.stereo);
    switch(
        ui,
        tr("Even out loudness"),
        tr("Raises quiet dialogue and tames explosions. Not available with passthrough."),
        &mut cfg.player.normalize,
    );
    switch(
        ui,
        tr("Songs without a gap"),
        tr(
            "The next song is opened early and follows directly, as on albums that were made for it.",
        ),
        &mut cfg.gapless,
    );
    if crate::playback::can_fade(cfg) {
        row(
            ui,
            tr("Fade songs into each other"),
            tr("Two songs sound at once for this long. Only music, never films or audiobooks."),
            |ui| {
                let mut seconds = cfg.crossfade as f32;
                let most = crate::playback::LONGEST_FADE as f32;
                let name = tr("Fade songs into each other");
                w::slider(ui, name, &mut seconds, 0.0..=most, 1.0, |v| {
                    if v < 0.5 {
                        tr("Off").into()
                    } else {
                        tr_with("{n} s", &[("n", &format_args!("{v:.0}"))])
                    }
                });
                cfg.crossfade = seconds.round() as u32;
            },
        );
    } else {
        row(
            ui,
            tr("Fade songs into each other"),
            tr(
                "Not with passthrough or exclusive mode: both need the output for one untouched stream.",
            ),
            |_| {},
        );
    }
    let summary = equalizer::summary(&cfg.player.equalizer, &cfg.presets);
    let mut open = false;
    row(
        ui,
        tr("Equalizer"),
        tr("Ten bands, preamp and presets. Not available with passthrough."),
        |ui| {
            let r = w::chip_with(ui, "", &summary, icon::CARET_RIGHT, false);
            open = r.clicked();
        },
    );
    if open {
        cx.act(Action::Dialog(Dialog::Equalizer));
    }
    let cfg = &mut *cx.cfg;
    switch(
        ui,
        tr("Keep playing similar music"),
        tr("Your server picks matching songs when the queue ends."),
        &mut cfg.keep_playing,
    );
}

fn subtitles(ui: &mut Ui, cx: &mut Cx) {
    let profile = &cx.me.configuration;
    let mode = preference(
        ui,
        profile,
        tr("Show subtitles"),
        tr(PROFILE_HINT),
        "SubtitleMode",
        &SUBTITLE_MODES,
    );
    let language = subtitle_language(ui, profile, tr("Preferred language"), "");
    if let Some(c) = mode.or(language) {
        cx.act(Action::Configure(c));
    }
    let p = &mut cx.cfg.player;
    row(ui, tr("Size"), "", |ui| {
        w::slider(ui, tr("Size"), &mut p.sub_scale, 0.4..=3.0, 0.1, |v| {
            format!("{:.0}%", v * 100.0)
        });
    });
    row(
        ui,
        tr("Position"),
        tr("Lower values move subtitles up, e.g. out of black bars."),
        |ui| {
            let mut at = p.sub_pos as f32;
            w::slider(ui, tr("Position"), &mut at, 50.0..=100.0, 1.0, |v| {
                format!("{v:.0}%")
            });
            p.sub_pos = at as u32;
        },
    );
    row(ui, tr("Color"), "", |ui| {
        for (name, hex) in [
            (tr("Cyan"), "#7DE3FF"),
            (tr("Green"), "#9CFF9C"),
            (tr("Yellow"), "#FFE55C"),
            (tr("White"), "#FFFFFF"),
        ] {
            if chip(ui, name, p.sub_color == hex).clicked() {
                p.sub_color = hex.into();
            }
        }
    });
    let fonts = [
        "Arial",
        "Calibri",
        "Consolas",
        "Georgia",
        "Segoe UI",
        "Tahoma",
        "Trebuchet MS",
        "Verdana",
    ];
    row(ui, tr("Font"), "", |ui| {
        let name = if p.sub_font.is_empty() {
            tr("Default")
        } else {
            &p.sub_font
        };
        let r = w::chip_with(ui, "", name, icon::CARET_DOWN, false);
        motion::menu(&r).show(|ui| {
            if w::choice(ui, "", tr("Default"), p.sub_font.is_empty()) {
                p.sub_font.clear();
            }
            for f in fonts {
                if w::choice(ui, "", f, p.sub_font == f) {
                    p.sub_font = f.into();
                }
            }
        });
    });
    switch(ui, tr("Bold"), "", &mut p.sub_bold);
    row(ui, tr("Outline"), "", |ui| {
        w::slider(
            ui,
            tr("Outline"),
            &mut p.sub_outline,
            0.0..=5.0,
            0.25,
            |v| format!("{v:.2}"),
        );
    });
    switch(ui, tr("Dark background"), "", &mut p.sub_background);
    switch(
        ui,
        tr("Override styled subtitles"),
        tr("Forces this look on ASS subtitles, which can break signs and karaoke."),
        &mut p.sub_override,
    );
}

pub fn language(ui: &mut Ui, cfg: &mut Config) {
    select(
        ui,
        tr("Language"),
        tr("Of this app. Titles and descriptions come from your server in its language."),
        &mut cfg.language,
        &Language::ALL.map(|l| (l.name(), l)),
    );
    i18n::set(cfg.language);
}

pub fn scale(ui: &mut Ui, cfg: &mut Config) {
    select(
        ui,
        tr("Interface size"),
        "",
        &mut cfg.ui_scale,
        &[
            ("80%", 0.8),
            ("90%", 0.9),
            ("100%", 1.0),
            ("110%", 1.1),
            ("125%", 1.25),
            ("150%", 1.5),
            ("175%", 1.75),
        ],
    );
}

/// The switch, also offered in the setup.
pub fn stupid_mode(ui: &mut Ui, cfg: &mut Config) {
    let hint = tr(
        "Explains settings, errors and technical words in absurdly simple language. The facts stay the same, and the plain text is a click away.",
    );
    switch(ui, tr("Stupid Mode"), hint, &mut cfg.stupid);
    crate::stupid::set(cfg.stupid);
}

fn interface(ui: &mut Ui, cx: &mut Cx) {
    select(
        ui,
        tr("Theme"),
        tr(
            "AMOLED is true black. Nekora is pink and a little bit cat, Biscuit is brown and a little bit dog.",
        ),
        &mut cx.cfg.theme,
        &[
            ("AMOLED", Theme::Amoled),
            ("Nekora", Theme::Nekora),
            ("Biscuit", Theme::Biscuit),
        ],
    );
    if cx.cfg.theme != Theme::Amoled {
        switch(
            ui,
            tr("Theme effects"),
            tr("Paws and ears. Paws fly up when you click, unless motion is reduced."),
            &mut cx.cfg.cat_effects,
        );
    }
    language(ui, cx.cfg);
    stupid_mode(ui, cx.cfg);
    row(ui, tr("Stupid Mode examples"), "", |ui| {
        if pill(ui, icon::SMILEY, tr("Show"), false).clicked() {
            cx.act(Action::Dialog(Dialog::Stupid));
        }
    });
    scale(ui, cx.cfg);
    select(
        ui,
        tr("Poster size"),
        "",
        &mut cx.cfg.card_size,
        &[
            (tr("Small"), 80),
            (tr("Normal"), 100),
            (tr("Large"), 125),
            (tr("Huge"), 155),
        ],
    );
    select(
        ui,
        tr("Scroll speed"),
        tr("How far the mouse wheel and the touchpad go, and how long a swipe keeps rolling."),
        &mut cx.cfg.scroll_speed,
        &[
            (tr("Slow"), 100),
            (tr("Normal"), 150),
            (tr("Fast"), 225),
            (tr("Very fast"), 300),
        ],
    );
    switch(
        ui,
        tr("Reduce motion"),
        tr("Turns off page transitions, springs and the rotating spotlight."),
        &mut cx.cfg.reduce_motion,
    );
    row(
        ui,
        tr("Setup"),
        tr("Goes through the first steps again. Accounts and settings stay as they are."),
        |ui| {
            if pill(ui, icon::MAGIC_WAND, tr("Open"), false).clicked() {
                cx.act(Action::Setup);
            }
        },
    );
    row(
        ui,
        tr("Report a problem"),
        tr("You see everything before it is shared."),
        |ui| {
            if pill(ui, icon::BUG, tr("Report"), false).clicked() {
                cx.act(Action::Dialog(Dialog::ReportProblem));
            }
        },
    );
    row(ui, tr("Keyboard shortcuts"), "", |ui| {
        if pill(ui, icon::KEYBOARD, tr("Show"), false).clicked() {
            cx.act(Action::Dialog(Dialog::Shortcuts));
        }
    });
}

fn account(ui: &mut Ui, cx: &mut Cx) {
    let active = cx.cfg.active;
    for (i, a) in cx.cfg.accounts.clone().iter().enumerate() {
        row(
            ui,
            &a.user_name,
            &format!("{}  ·  {}", a.server_name, a.server),
            |ui| {
                if Some(i) == active {
                    if pill(ui, icon::SIGN_OUT, tr("Sign out"), false).clicked() {
                        cx.act(Action::SignOut);
                    }
                } else if pill(ui, icon::ARROWS_LEFT_RIGHT, tr("Switch"), false).clicked() {
                    cx.act(Action::SwitchAccount(i));
                }
            },
        );
    }
    row(
        ui,
        tr("Add another account"),
        tr("Other servers or other people on this one."),
        |ui| {
            if pill(ui, icon::PLUS, tr("Add"), false).clicked() {
                cx.act(Action::AddAccount);
            }
        },
    );
    row(
        ui,
        tr("Quick Connect"),
        tr("Sign in another device by entering its code here."),
        |ui| {
            if pill(ui, icon::LIGHTNING, tr("Enter code"), false).clicked() {
                cx.act(Action::Dialog(Dialog::QuickConnect));
            }
        },
    );
    let admin = if cx.me.policy.is_administrator {
        "dashboard"
    } else {
        "mypreferencesmenu"
    };
    row(
        ui,
        tr("Server settings"),
        tr("What only the web interface can change opens in your browser."),
        |ui| {
            if pill(ui, icon::ARROW_SQUARE_OUT, tr("Open"), false).clicked() {
                cx.act(Action::OpenUrl(format!(
                    "{}/web/#/{admin}",
                    cx.client.base()
                )));
            }
        },
    );
}

fn about(ui: &mut Ui, cx: &mut Cx) {
    row(
        ui,
        &format!("GStream {}", crate::update::VERSION),
        tr("A native Jellyfin client by StrongeGurke. MIT licensed."),
        |ui| {
            if pill(ui, icon::GITHUB_LOGO, "GitHub", false).clicked() {
                cx.act(Action::OpenUrl(env!("CARGO_PKG_REPOSITORY").into()));
            }
        },
    );
    let gpus = cx
        .gpus
        .iter()
        .map(|g| g.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    row(ui, tr("Graphics"), &gpus, |_| {});
    row(
        ui,
        tr("Open source"),
        tr("Playback by mpv and FFmpeg (LGPL). UI by egui and wgpu. Font: Inter. Icons: Phosphor."),
        |_| {},
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_turns_subtitles_off_and_a_language_brings_them_back() {
        let off = choose_subtitles(Default::default(), NO_SUBTITLES);
        assert_eq!(off["SubtitleMode"], "None");
        let on = choose_subtitles(off, "ger");
        assert_eq!(on["SubtitleMode"], "Default");
        assert_eq!(on["SubtitleLanguagePreference"], "ger");
    }
}
