//! What happens while something plays, as a panel over the video and as a text to pass on. Only
//! what the engine or GStream measured is shown, and what isn't known says so instead of zero.

use eframe::egui::{self, Color32, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use egui_phosphor::regular as icon;
use gstream_api::PlayMethod;
use gstream_player::State;

use super::widgets::{line, pill};
use crate::cx::{Action, Cx, Dialog};
use crate::i18n::{in_language, mark, tr};
use crate::playback::Playback;
use crate::theme::{self, MARGIN, alpha, regular, semibold};

/// Labels that come from the player and the API.
const _: [&str; 8] = [
    mark("Direct play"),
    mark("Direct stream"),
    mark("Transcoding"),
    mark("File on the server"),
    mark("Remote file through the server"),
    mark("Plugin relay through the server"),
    mark("Mono"),
    mark("Stereo"),
];

/// `None` is shown as unknown.
type Row = (&'static str, Option<String>);

pub struct Section {
    title: &'static str,
    rows: Vec<Row>,
}

/// Reads the engine's answers. Numbers that aren't numbers are no answers.
struct Stats<'a>(&'a State);

impl Stats<'_> {
    fn text(&self, name: &str) -> Option<String> {
        let found = self.0.stats.iter().find(|(n, _)| *n == name)?;
        (!found.1.is_empty()).then(|| found.1.clone())
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.text(name)?
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
    }

    fn count(&self, name: &str) -> Option<String> {
        self.number(name).map(|n| format!("{n:.0}"))
    }

    fn size(&self, w: &str, h: &str) -> Option<String> {
        let (w, h) = (self.number(w)?, self.number(h)?);
        Some(format!("{w:.0}×{h:.0}"))
    }
}

fn megabits(bits: f64) -> String {
    format!("{:.1} Mbit/s", bits / 1e6)
}

/// "HDR10 (PQ)" and the like, from the curve and the colors of the picture.
fn range(gamma: Option<String>) -> Option<String> {
    Some(match gamma?.as_str() {
        "pq" => "HDR (PQ)".into(),
        "hlg" => "HDR (HLG)".into(),
        other => format!("SDR ({other})"),
    })
}

/// `say` turns our own words into the language wanted.
pub fn sections(pb: &Playback, say: fn(&'static str) -> &'static str) -> Vec<Section> {
    let Some(c) = &pb.current else {
        return Vec::new();
    };
    let s = Stats(&pb.state);
    let mut out = Vec::new();

    let mut rows: Vec<Row> = vec![
        (mark("Method"), Some(say(c.stream.method.label()).into())),
        (
            mark("Delivery"),
            Some(say(c.stream.delivery.label()).into()),
        ),
        (
            mark("Container"),
            Some(c.stream.source.container.clone())
                .filter(|c| !c.is_empty())
                .or_else(|| s.text("file-format")),
        ),
    ];
    if c.stream.method != PlayMethod::DirectPlay {
        rows.push((
            mark("Reason"),
            Some(c.stream.reasons.join(", ")).filter(|r| !r.is_empty()),
        ));
    }
    if c.verdict.ranked.len() > 1 {
        let how = if c.picked {
            mark("Picked by you")
        } else {
            mark("Picked by GStream")
        };
        let of = c.verdict.ranked.len();
        rows.push((mark("Version"), Some(format!("{} (1/{of})", say(how)))));
    }
    out.push(Section {
        title: mark("Source"),
        rows,
    });

    if !c.is_audio() {
        let fps = match (s.number("container-fps"), s.number("estimated-vf-fps")) {
            (Some(file), Some(real)) => Some(format!("{file:.3} ({real:.2})")),
            (Some(one), None) | (None, Some(one)) => Some(format!("{one:.3}")),
            _ => None,
        };
        let decoder = s.text("hwdec-current").map(|d| match d.as_str() {
            "no" => say(mark("Software")).to_owned(),
            api => format!("{api} (GPU)"),
        });
        out.push(Section {
            title: mark("Picture"),
            rows: vec![
                (
                    mark("Codec"),
                    s.text("video-codec-desc")
                        .or_else(|| s.text("video-format")),
                ),
                (mark("Resolution"), s.size("width", "height")),
                (mark("Frame rate"), fps),
                (mark("Color range"), range(s.text("video-params/gamma"))),
                (mark("Output"), range(s.text("video-target-params/gamma"))),
                (
                    mark("Pixel format"),
                    s.text("video-params/hw-pixelformat")
                        .or_else(|| s.text("video-params/pixelformat")),
                ),
                (mark("Decoder"), decoder),
                (
                    mark("Renderer"),
                    s.text("current-vo")
                        .map(|vo| match s.text("current-gpu-context") {
                            Some(gpu) => format!("{vo} · {gpu}"),
                            None => vo,
                        }),
                ),
                (
                    mark("Video bitrate"),
                    s.number("video-bitrate").map(megabits),
                ),
                (mark("Dropped by the screen"), s.count("frame-drop-count")),
                (
                    mark("Dropped by the decoder"),
                    s.count("decoder-frame-drop-count"),
                ),
                (mark("Shown late"), s.count("vo-delayed-frame-count")),
            ],
        });
    }

    let channels = |n: Option<f64>| {
        n.map(|n| match n as i64 {
            1 => say(mark("Mono")).to_owned(),
            2 => say(mark("Stereo")).to_owned(),
            n => n.to_string(),
        })
    };
    let hertz = |n: Option<f64>| n.map(|n| format!("{:.1} kHz", n / 1000.0));
    let both = |a: Option<String>, b: Option<String>| match (a, b) {
        (Some(a), Some(b)) if a != b => Some(format!("{a} → {b}")),
        (a, b) => a.or(b),
    };
    let went_in = channels(s.number("audio-params/channel-count"));
    let came_out = channels(s.number("audio-out-params/channel-count"));
    out.push(Section {
        title: mark("Sound"),
        rows: vec![
            (mark("Codec"), s.text("audio-codec-name")),
            (
                mark("Bitrate"),
                s.number("audio-bitrate")
                    .map(|b| format!("{:.0} kbit/s", b / 1000.0)),
            ),
            (mark("Channels"), both(went_in, came_out)),
            (
                mark("Sample rate"),
                both(
                    hertz(s.number("audio-params/samplerate")),
                    hertz(s.number("audio-out-params/samplerate")),
                ),
            ),
            (
                mark("Output"),
                both(s.text("current-ao"), s.text("audio-out-params/format"))
                    .map(|t| t.replace(" → ", " · ")),
            ),
        ],
    });

    let state = &pb.state;
    let ahead = s.number("demuxer-cache-duration").map(|d| {
        let size = s.number("demuxer-cache-state/fw-bytes");
        let size = size.map_or(String::new(), |b| format!(" · {:.0} MB", b / 1e6));
        format!("{d:.0} s{size}")
    });
    let speed = s.number("cache-speed").map(|b| megabits(b * 8.0));
    out.push(Section {
        title: mark("Connection"),
        rows: vec![
            (mark("Buffered"), ahead),
            (
                mark("Buffer"),
                state.loaded.then(|| {
                    say(if state.buffering {
                        mark("waiting for data")
                    } else if state.filling {
                        mark("filling")
                    } else {
                        mark("full")
                    })
                    .to_owned()
                }),
            ),
            (
                mark("Interruptions"),
                state.loaded.then(|| state.stalls.to_string()),
            ),
            (mark("Arriving now"), speed),
            (mark("Fastest so far"), pb.measured().map(megabits)),
        ],
    });
    out
}

/// The panel over the video.
pub fn show(ui: &mut Ui, cx: &mut Cx, pb: &Playback, rect: Rect) {
    const LINE: f32 = 19.0;
    const WIDTH: f32 = 340.0;
    let sections = sections(pb, tr);
    let reasons = why(pb);
    // Two columns, so that it also fits into small windows.
    let height = |s: &Section| s.rows.len() as f32 * LINE + 34.0;
    let columns: [f32; 2] = [0, 1].map(|c| sections.iter().skip(c).step_by(2).map(height).sum());
    let below = if reasons.is_empty() {
        0.0
    } else {
        28.0 + reasons.len() as f32 * LINE
    };
    let size = vec2(
        WIDTH * 2.0 + 44.0,
        columns[0].max(columns[1]) + below + 62.0,
    );
    let size = size.min(rect.size() - vec2(2.0 * MARGIN, 110.0));
    let r = Rect::from_min_size(rect.min + vec2(MARGIN, 90.0), size);
    // It takes clicks, so that reading it doesn't pause the video.
    let id = ui.scope_id().with("diagnostics");
    ui.interact(r, id, egui::Sense::click());
    ui.painter()
        .rect_filled(r, 18.0, Color32::from_black_alpha(222));
    let p = ui.painter().with_clip_rect(r);
    let draw = |x: f32, y: f32, label: &str, value: &str, color: Color32| {
        line(&p, pos2(x, y), label, regular(12.0), theme::muted(), 150.0);
        line(
            &p,
            pos2(x + 130.0, y),
            value,
            semibold(12.0),
            color,
            WIDTH - 134.0,
        );
    };
    let mut tops = [r.top() + 14.0; 2];
    for (n, s) in sections.iter().enumerate() {
        let column = n % 2;
        let (x, y) = (
            r.left() + 18.0 + column as f32 * (WIDTH + 8.0),
            &mut tops[column],
        );
        line(
            &p,
            pos2(x, *y),
            tr(s.title),
            semibold(13.5),
            theme::text(),
            WIDTH,
        );
        *y += 22.0;
        for (label, value) in &s.rows {
            let (text, color) = match value {
                Some(v) => (v.as_str(), alpha(theme::text(), 0.95)),
                None => (tr("unknown"), theme::faint()),
            };
            draw(x, *y, tr(label), text, color);
            *y += LINE;
        }
        *y += 12.0;
    }
    let mut y = tops[0].max(tops[1]);
    if !reasons.is_empty() {
        let x = r.left() + 18.0;
        line(
            &p,
            pos2(x, y),
            tr("Why this version"),
            semibold(13.5),
            theme::text(),
            WIDTH,
        );
        y += 22.0;
        for text in &reasons {
            line(
                &p,
                pos2(x, y),
                text,
                regular(12.0),
                theme::muted(),
                WIDTH * 2.0,
            );
            y += LINE;
        }
    }
    let row = Rect::from_min_max(pos2(r.left() + 14.0, r.bottom() - 46.0), r.max);
    let mut row = ui.new_child(UiBuilder::new().id_salt("diagnostics-row").max_rect(row));
    row.horizontal(|ui| {
        if pill(ui, icon::EXPORT, tr("Report…"), false).clicked() {
            cx.act(Action::Dialog(Dialog::Report(report(pb))));
        }
        let hint = RichText::new(tr("You see everything before it is saved."));
        ui.label(hint.size(12.0).color(theme::muted()));
    });
}

/// What spoke for and against the version that plays, the weightiest first.
fn why(pb: &Playback) -> Vec<String> {
    let judged = pb
        .current
        .as_ref()
        .filter(|c| c.verdict.ranked.len() > 1)
        .and_then(|c| c.verdict.of(&c.stream.source.id));
    judged.map_or_else(Vec::new, |j| {
        let sign = |points: i32| if points < 0 { "−" } else { "+" };
        j.reasons
            .iter()
            .filter(|r| r.points != 0)
            .take(5)
            .map(|r| format!("{} {}", sign(r.points), r.text))
            .collect()
    })
}

/// The same as a text in English. No titles, files, addresses, names or ids: only what the panel
/// shows, and that has none.
pub fn report(pb: &Playback) -> String {
    let mut out = format!(
        "GStream {} playback report\nWindows: {}\n",
        env!("CARGO_PKG_VERSION"),
        crate::system::windows_version()
    );
    for s in sections(pb, |t| in_language(0, t)) {
        out += &format!("\n{}\n", s.title);
        for (label, value) in s.rows {
            out += &format!("  {label}: {}\n", value.as_deref().unwrap_or("unknown"));
        }
    }
    let fixes = pb.current.as_ref().map_or(0, |_| pb.fixes().len());
    out += &format!("\nAttempts of the recovery assistant: {fixes}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::Current;
    use crate::task::Rt;

    fn playing(stats: &[(&'static str, &str)]) -> Playback {
        let rt = Rt::new(egui::Context::default()).unwrap();
        let mut pb = Playback::new(rt, std::ptr::null_mut());
        let mut c = Current::default();
        c.item.name = "Private Film".into();
        c.item.id = "0123456789abcdef".into();
        c.stream.url = "https://media.example.org/stream?api_key=secret".into();
        c.stream.source.name = "Private.Film.2160p".into();
        c.stream.source.path = r"\\nas\films\Private Film.mkv".into();
        pb.current = Some(c);
        pb.state.loaded = true;
        pb.state.stats = stats.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        pb
    }

    fn value(pb: &Playback, section: &str, label: &str) -> Option<String> {
        let all = sections(pb, |t| t);
        let s = all.iter().find(|s| s.title == section).unwrap();
        s.rows.iter().find(|(l, _)| *l == label).unwrap().1.clone()
    }

    #[test]
    fn unknown_isnt_zero() {
        let pb = playing(&[("frame-drop-count", "0"), ("video-bitrate", "")]);
        assert_eq!(
            value(&pb, "Picture", "Dropped by the screen").as_deref(),
            Some("0")
        );
        assert_eq!(value(&pb, "Picture", "Dropped by the decoder"), None);
        assert_eq!(value(&pb, "Picture", "Video bitrate"), None);
        assert_eq!(
            value(&pb, "Connection", "Interruptions").as_deref(),
            Some("0")
        );
        assert_eq!(value(&pb, "Connection", "Fastest so far"), None);
        assert!(report(&pb).contains("Dropped by the decoder: unknown"));
    }

    #[test]
    fn values_are_readable() {
        let pb = playing(&[
            ("video-params/gamma", "pq"),
            ("video-target-params/gamma", "srgb"),
            ("hwdec-current", "no"),
            ("audio-params/channel-count", "6"),
            ("audio-out-params/channel-count", "2"),
            ("cache-speed", "1250000"),
        ]);
        assert_eq!(
            value(&pb, "Picture", "Color range").as_deref(),
            Some("HDR (PQ)")
        );
        assert_eq!(
            value(&pb, "Picture", "Output").as_deref(),
            Some("SDR (srgb)")
        );
        assert_eq!(
            value(&pb, "Picture", "Decoder").as_deref(),
            Some("Software")
        );
        assert_eq!(
            value(&pb, "Sound", "Channels").as_deref(),
            Some("6 → Stereo")
        );
        assert_eq!(
            value(&pb, "Connection", "Arriving now").as_deref(),
            Some("10.0 Mbit/s")
        );
    }

    #[test]
    fn the_report_names_nothing_private() {
        let text = report(&playing(&[("video-format", "hevc")]));
        for private in ["Private", "example", "secret", "nas", "0123456789", "://"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
        assert!(text.contains("hevc"));
    }
}
