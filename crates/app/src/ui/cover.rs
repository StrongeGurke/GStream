//! The cover of a title on its way: from the card that was clicked to its place on the title page,
//! and back when that page closes. Cards and pages say where their picture is, only this moves it,
//! on a spring, so that going back half way turns it around where it is.

use std::sync::Arc;

use eframe::egui::{Context, CornerRadius, Id, LayerId, Order, Rect, lerp};
use gstream_api::Client;

use super::motion;
use crate::images::{Images, Picture, cover as crop, textured};
use crate::theme;

/// From here on the way there, the cover fades into the page.
const FADE_FROM: f32 = 0.9;

#[derive(Clone)]
pub struct Place {
    pub rect: Rect,
    pub radius: f32,
    pub picture: Picture,
}

#[derive(Clone)]
struct Flight {
    card: Place,
    /// Known once the title page laid out.
    page: Option<Place>,
    /// Frames in which the page and the card last spoke.
    page_frame: u64,
    card_frame: u64,
    /// When it took off.
    since: f64,
    /// How far it is, 0 at the card, 1 on the page.
    at: f32,
    landed: bool,
}

fn key() -> Id {
    Id::unique("cover-flight")
}

/// Shared, as every card asks in every frame: reading copies nothing.
fn read(ctx: &Context) -> Option<Arc<Flight>> {
    ctx.data(|d| d.get_temp(key()))
}

fn write(ctx: &Context, flight: Option<Flight>) {
    ctx.data_mut(|d| match flight {
        Some(f) => {
            d.insert_temp(key(), Arc::new(f));
        }
        None => {
            d.remove::<Arc<Flight>>(key());
        }
    });
}

/// A card was clicked that leads to a title page.
pub fn take_off(ctx: &Context, card: Place) {
    if motion::still() {
        return;
    }
    let frame = ctx.cumulative_frame_nr();
    write(
        ctx,
        Some(Flight {
            card,
            page: None,
            page_frame: 0,
            card_frame: frame,
            since: ctx.input(|i| i.time),
            at: 0.0,
            landed: false,
        }),
    );
}

/// Whether a cover is on its way or waits to go back.
pub fn in_flight(ctx: &Context) -> bool {
    read(ctx).is_some()
}

/// The title page says where its picture belongs. While it is still on its way, how far it is:
/// the page leaves the place empty then.
pub fn page(ctx: &Context, place: Place) -> Option<f32> {
    let mut f = Flight::clone(&*read(ctx)?);
    f.page = Some(place);
    f.page_frame = ctx.cumulative_frame_nr();
    let on_the_way = (!f.landed).then_some(f.at);
    write(ctx, Some(f));
    on_the_way
}

fn peek_key() -> Id {
    Id::unique("cover-peek")
}

/// While the page that back leads to is shown under the open one, its cards keep their pictures.
pub fn peeking(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(peek_key(), on));
}

/// A card asks whether its picture is on the way back to it, and leaves it out then.
pub fn card(ctx: &Context, rect: Rect, picture: &Picture) -> bool {
    if ctx.data(|d| d.get_temp(peek_key())) == Some(true) {
        return false;
    }
    let Some(f) = read(ctx) else {
        return false;
    };
    let frame = ctx.cumulative_frame_nr();
    // While the title page is drawn, cards are its own. The page slides in, so the card may have
    // moved a little.
    if f.page.is_none()
        || f.page_frame == frame
        || f.card.picture != *picture
        || f.card.rect.center().distance(rect.center()) > 80.0
    {
        return false;
    }
    let mut f = Flight::clone(&f);
    f.card.rect = rect;
    f.card_frame = frame;
    write(ctx, Some(f));
    true
}

/// Draws the cover on its way, above the page and below the navigation. Once per frame, after the
/// page.
pub fn draw(ctx: &Context, images: &mut Images, client: &Client) {
    let Some(mut f) = read(ctx).map(|f| Flight::clone(&f)) else {
        return;
    };
    let frame = ctx.cumulative_frame_nr();
    let spring = Id::unique(("cover", f.since.to_bits()));
    let Some(to) = f.page.clone() else {
        // Some pages only learn about their picture once they are loaded: it waits a moment.
        if ctx.input(|i| i.time) - f.since > 1.0 {
            return write(ctx, None);
        }
        motion::spring_from(ctx, spring, 0.0, 0.0);
        paint(ctx, images, client, &f.card, None, 0.0, 1.0);
        ctx.request_repaint();
        return;
    };
    let there = f.page_frame == frame;
    // Gone somewhere else than back to the card, or the picture had left the screen.
    if !there && (f.card_frame != frame || !ctx.content_rect().intersects(to.rect)) {
        return write(ctx, None);
    }
    f.at = motion::spring_from(ctx, spring, 0.0, if there { 100.0 } else { 0.0 }) / 100.0;
    f.landed = there && (f.at - 1.0).abs() < 0.002;
    if !there && f.at < 0.004 {
        ctx.request_repaint();
        return write(ctx, None);
    }
    if !f.landed {
        // Over the last stretch it gives way to the page below, which has the same picture in the
        // same place with its shading and title: nothing changes all at once on arriving.
        let opacity = if there { arriving(f.at) } else { 1.0 };
        paint(ctx, images, client, &f.card, Some(&to), f.at, opacity);
    }
    write(ctx, Some(f));
}

fn paint(
    ctx: &Context,
    images: &mut Images,
    client: &Client,
    from: &Place,
    to: Option<&Place>,
    at: f32,
    fade: f32,
) {
    let painter = ctx.layer_painter(LayerId::new(Order::Middle, key()));
    let goal = to.unwrap_or(from);
    let mix = |a: f32, b: f32| lerp(a..=b, at);
    let rect = Rect::from_min_max(
        from.rect.min + (goal.rect.min - from.rect.min) * at,
        from.rect.max + (goal.rect.max - from.rect.max) * at,
    );
    let radius = CornerRadius::same(mix(from.radius, goal.radius).clamp(0.0, 127.0) as u8);
    let scale = ctx.pixels_per_point();
    let mut shown = false;
    // The picture of the card first, the one of the page fades in over it if it is another.
    let other = to.filter(|t| t.picture != from.picture);
    for (place, opacity) in [(Some(from), 1.0), (other, at.clamp(0.0, 1.0))] {
        let Some(place) = place else {
            continue;
        };
        let width = place.rect.width() * scale;
        if let Some(texture) = images.picture(client, &place.picture, width) {
            let uv = crop(texture.resolution(), rect);
            painter.add(textured(rect, radius, &texture, uv, opacity * fade));
            shown = true;
        }
    }
    if !shown {
        painter.rect_filled(rect, radius, theme::raised().gamma_multiply(fade));
    }
}

/// How solid the cover is on its way to the page: all the way until close to the end.
fn arriving(at: f32) -> f32 {
    (1.0 - (at - FADE_FROM) / (1.0 - FADE_FROM)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_is_gone_when_it_arrives() {
        assert_eq!(
            (arriving(0.0), arriving(FADE_FROM), arriving(1.0)),
            (1.0, 1.0, 0.0)
        );
        assert!(arriving(1.02) == 0.0 && arriving(0.95) > 0.0 && arriving(0.95) < 1.0);
    }
}
