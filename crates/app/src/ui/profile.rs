//! The own Jellyfin profile: picture, password and preferences that follow the account.

use eframe::egui::{Sense, Ui, vec2};
use egui_phosphor::regular as icon;
use gstream_api::Error;
use gstream_api::models::User;

use super::settings::{row, switch};
use super::widgets::{pill, spin};
use crate::cx::{Action, Cx, Dialog};
use crate::task::Load;
use crate::theme::TEXT;

/// Longest side of an uploaded picture.
const SIDE: u32 = 800;

#[derive(Default)]
pub struct Profile {
    /// `None` when the dialog was cancelled.
    picture: Load<Option<User>>,
}

/// Name in the profile, title and explanation.
const SWITCHES: [(&str, &str, &str); 4] = [
    (
        "HidePlayedInLatest",
        "Hide watched titles in “Latest”",
        "Saved in your Jellyfin profile, like the next three.",
    ),
    (
        "RememberAudioSelections",
        "Remember the audio track of a series",
        "",
    ),
    (
        "RememberSubtitleSelections",
        "Remember the subtitles of a series",
        "",
    ),
    (
        "DisplayMissingEpisodes",
        "Show missing episodes",
        "Episodes that exist but aren't on the server.",
    ),
];

impl Profile {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        match self.picture.take() {
            Some(Ok(Some(me))) => {
                cx.act(Action::Me(Box::new(me)));
                cx.act(Action::Toast("Profile picture changed".into()));
            }
            Some(Err(e)) => cx.act(Action::Toast(e.to_string())),
            _ => {}
        }
        let may = cx.me.policy.is_administrator || cx.me.policy.enable_user_preference_access;
        if may {
            let hint = "Everybody on the server sees it.";
            row(ui, "Profile picture", hint, |ui| {
                if self.picture.is_pending() {
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    spin(ui.painter(), r.center(), 9.0, TEXT);
                    return;
                }
                if pill(ui, icon::IMAGE, "Choose…", false).clicked() {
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
                    && pill(ui, icon::TRASH, "Remove", false).clicked()
                {
                    let c = cx.client.clone();
                    self.picture = cx.rt.load(async move {
                        c.remove_picture().await?;
                        Ok(Some(c.me().await?))
                    });
                }
            });
            row(ui, "Password", "", |ui| {
                if pill(ui, icon::KEY, "Change…", false).clicked() {
                    cx.act(Action::Dialog(Dialog::Password));
                }
            });
        }
        for (key, title, hint) in SWITCHES {
            let before = cx.me.configuration.get(key).and_then(|v| v.as_bool());
            let Some(before) = before else { continue };
            let mut on = before;
            switch(ui, title, hint, &mut on);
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
    let bad = || Error::Playback("This picture can't be read.".into());
    let bytes = std::fs::read(path).map_err(|_| bad())?;
    let image = crate::images::decode(&bytes).ok_or_else(bad)?;
    let [w, h] = image.resolution().map(|s| s as u32);
    let rgb: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    let image = image::RgbImage::from_raw(w, h, rgb).ok_or_else(bad)?;
    let side = w.min(h);
    let square =
        image::imageops::crop_imm(&image, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let small = if side > SIDE {
        image::imageops::resize(&square, SIDE, SIDE, image::imageops::FilterType::Lanczos3)
    } else {
        square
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
