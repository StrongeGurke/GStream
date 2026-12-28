//! The own Jellyfin profile: picture, password and preferences that follow the account.

use crate::i18n::{mark, tr};
use eframe::egui::{Sense, Ui, vec2};
use egui_phosphor::regular as icon;
use gstream_api::Error;
use gstream_api::models::User;

use super::settings::{row, switch};
use super::widgets::{pill, spin};
use crate::cx::{Action, Cx, Dialog};
use crate::task::Load;
use crate::theme;

/// Longest side of an uploaded picture.
const SIDE: u32 = 800;

#[derive(Default)]
pub struct Profile {
    /// `None` when the dialog was cancelled.
    picture: Load<Option<User>>,
}

/// Name in the profile, title and explanation.
const SWITCHES: [(&str, &str, &str); 3] = [
    (
        "HidePlayedInLatest",
        mark("Hide watched titles in “Latest”"),
        mark("Saved in your Jellyfin profile, like the next two."),
    ),
    (
        "RememberAudioSelections",
        mark("Remember the audio track of a series"),
        "",
    ),
    (
        "RememberSubtitleSelections",
        mark("Remember the subtitles of a series"),
        "",
    ),
];

impl Profile {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        match self.picture.take() {
            Some(Ok(Some(me))) => {
                cx.act(Action::Me(Box::new(me)));
                cx.act(Action::Toast(tr("Profile picture changed").into()));
            }
            Some(Err(e)) => cx.act(Action::Toast(crate::i18n::error(&e))),
            _ => {}
        }
        let may = cx.me.policy.is_administrator || cx.me.policy.enable_user_preference_access;
        if may {
            let hint = tr("Everybody on the server sees it.");
            row(ui, tr("Profile picture"), hint, |ui| {
                if self.picture.is_pending() {
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    spin(ui.painter(), r.center(), 9.0, theme::text());
                    return;
                }
                if pill(ui, icon::IMAGE, tr("Choose…"), false).clicked() {
                    let c = cx.client.clone();
                    self.picture = cx.rt.load(async move {
                        let picked = tokio::task::spawn_blocking(|| {
                            crate::system::pick_picture().map(|p| prepare(&p))
                        });
                        let Some(jpeg) = picked.await.ok().flatten() else {
                            return Ok(None);
                        };
                        c.set_picture(&jpeg?, "image/jpeg").await?;
                        Ok(Some(c.me().await?))
                    });
                }
                if cx.me.primary_image_tag.is_some()
                    && pill(ui, icon::TRASH, tr("Remove"), false).clicked()
                {
                    let c = cx.client.clone();
                    self.picture = cx.rt.load(async move {
                        c.remove_picture().await?;
                        Ok(Some(c.me().await?))
                    });
                }
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                super::dashboard::face(&ui.painter().clone(), cx, r);
            });
            row(ui, tr("Password"), "", |ui| {
                if pill(ui, icon::KEY, tr("Change…"), false).clicked() {
                    cx.act(Action::Dialog(Dialog::Password));
                }
            });
        }
        for (key, title, hint) in SWITCHES {
            let before = cx.me.configuration.get(key).and_then(|v| v.as_bool());
            let Some(before) = before else { continue };
            let mut on = before;
            switch(ui, tr(title), tr(hint), &mut on);
            if on != before {
                let mut all = cx.me.configuration.clone();
                all.insert(key.into(), on.into());
                cx.act(Action::Configure(all));
            }
        }
    }
}

/// Makes a small square JPEG, whatever the user picked.
fn prepare(path: &std::path::Path) -> Result<Vec<u8>, Error> {
    shrink(path, 1.0, SIDE)
}

/// The same with the shape of a movie poster.
pub fn poster(path: &std::path::Path) -> Result<Vec<u8>, Error> {
    shrink(path, 2.0 / 3.0, 800)
}

/// Cuts the middle out in the shape `width / height`, at most `wide` pixels wide.
fn shrink(path: &std::path::Path, shape: f32, wide: u32) -> Result<Vec<u8>, Error> {
    let bad = || Error::Playback(tr("This picture can't be read.").into());
    let bytes = std::fs::read(path).map_err(|_| bad())?;
    let image = crate::images::decode(&bytes).ok_or_else(bad)?;
    let [w, h] = image.resolution().map(|s| s as u32);
    let rgb: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    let image = image::RgbImage::from_raw(w, h, rgb).ok_or_else(bad)?;
    let cut_w = w.min((h as f32 * shape).round() as u32).max(1);
    let cut_h = h.min((w as f32 / shape).round() as u32).max(1);
    let (x, y) = ((w - cut_w) / 2, (h - cut_h) / 2);
    let cut = image::imageops::crop_imm(&image, x, y, cut_w, cut_h).to_image();
    let small = if cut_w > wide {
        let high = (wide as f32 / shape).round() as u32;
        image::imageops::resize(&cut, wide, high, image::imageops::FilterType::Lanczos3)
    } else {
        cut
    };
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&small)
        .map_err(|_| bad())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    #[test]
    fn pictures_become_small_squares() {
        let file = std::env::temp_dir().join(format!("gstream-test-{}.png", std::process::id()));
        image::RgbImage::from_pixel(1800, 900, image::Rgb([200, 30, 30]))
            .save(&file)
            .unwrap();
        let jpeg = super::prepare(&file).unwrap();
        std::fs::write(&file, b"no picture").unwrap();
        let bad = super::prepare(&file);
        let _ = std::fs::remove_file(&file);
        let small = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((small.width(), small.height()), (800, 800));
        assert!(bad.is_err());
    }
}
